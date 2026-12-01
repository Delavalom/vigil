//! Whole-machine numbers: CPU per core, memory, swap, pressure, disk, network.
#![allow(deprecated)] // libc marks the mach_* host calls deprecated in favour of the mach2 crate.

use crate::iokit::{self, DiskTotals};
use crate::types::SystemSnapshot;

const CPU_STATE_USER: usize = 0;
const CPU_STATE_SYSTEM: usize = 1;
const CPU_STATE_IDLE: usize = 2;
const CPU_STATE_NICE: usize = 3;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct NetTotals {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
}

pub struct SystemSampler {
    prev_ticks: Option<Vec<[u64; 4]>>,
    prev_disk: Option<DiskTotals>,
    prev_net: Option<NetTotals>,
    prev_at: Option<std::time::Instant>,
    page_size: u64,
    mem_total: u64,
    perf_cores: u32,
    efficiency_cores: u32,
}

impl Default for SystemSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemSampler {
    pub fn new() -> Self {
        Self {
            prev_ticks: None,
            prev_disk: None,
            prev_net: None,
            prev_at: None,
            page_size: sysctl_u64("hw.pagesize").unwrap_or(16384),
            mem_total: sysctl_u64("hw.memsize").unwrap_or(0),
            perf_cores: sysctl_u64("hw.perflevel0.logicalcpu").unwrap_or(0) as u32,
            efficiency_cores: sysctl_u64("hw.perflevel1.logicalcpu").unwrap_or(0) as u32,
        }
    }

    /// Takes a snapshot. Rates and CPU percentages are measured since the previous call;
    /// the first call reports zero rates and CPU since boot.
    pub fn sample(&mut self) -> SystemSnapshot {
        let now = std::time::Instant::now();
        let interval_s = self.prev_at.map(|p| now.duration_since(p).as_secs_f64()).unwrap_or(0.0);
        self.prev_at = Some(now);
        let mut s = SystemSnapshot {
            at: crate::time::now_unix(),
            interval_s,
            perf_cores: self.perf_cores,
            efficiency_cores: self.efficiency_cores,
            mem_total: self.mem_total,
            ..Default::default()
        };

        // CPU
        if let Some(ticks) = cpu_ticks() {
            let base = self.prev_ticks.clone().unwrap_or_else(|| vec![[0; 4]; ticks.len()]);
            let (mut u, mut sy, mut id) = (0u64, 0u64, 0u64);
            for (i, t) in ticks.iter().enumerate() {
                let p = base.get(i).copied().unwrap_or([0; 4]);
                let du = t[CPU_STATE_USER].saturating_sub(p[CPU_STATE_USER]) + t[CPU_STATE_NICE].saturating_sub(p[CPU_STATE_NICE]);
                let ds = t[CPU_STATE_SYSTEM].saturating_sub(p[CPU_STATE_SYSTEM]);
                let di = t[CPU_STATE_IDLE].saturating_sub(p[CPU_STATE_IDLE]);
                let total = (du + ds + di).max(1);
                s.cores.push(100.0 * (du + ds) as f64 / total as f64);
                u += du;
                sy += ds;
                id += di;
            }
            let total = (u + sy + id).max(1) as f64;
            s.cpu_user = 100.0 * u as f64 / total;
            s.cpu_system = 100.0 * sy as f64 / total;
            s.cpu_idle = 100.0 * id as f64 / total;
            self.prev_ticks = Some(ticks);
        }
        let mut la = [0f64; 3];
        // SAFETY: writes 3 doubles.
        if unsafe { libc::getloadavg(la.as_mut_ptr(), 3) } == 3 {
            s.load_avg = la;
        }
        s.uptime_s = boot_time().map(|b| s.at - b).unwrap_or(0.0);

        // Memory
        if let Some(vm) = vm_stats() {
            let pg = self.page_size;
            let internal = vm.internal_page_count as u64;
            let purgeable = vm.purgeable_count as u64;
            let external = vm.external_page_count as u64;
            s.mem_app = internal.saturating_sub(purgeable) * pg;
            s.mem_wired = vm.wire_count as u64 * pg;
            s.mem_compressed = vm.compressor_page_count as u64 * pg;
            s.mem_cached = (external + purgeable) * pg;
            s.mem_used = s.mem_app + s.mem_wired + s.mem_compressed;
        }
        if let Some(sw) = swap() {
            s.swap_used = sw.xsu_used;
            s.swap_total = sw.xsu_total;
        }
        s.pressure_level = sysctl_u64("kern.memorystatus_vm_pressure_level").unwrap_or(1) as u32;
        // kern.memorystatus_level is the percentage of memory still available.
        s.pressure_pct = sysctl_u64("kern.memorystatus_level")
            .map(|free| (100.0 - free as f64).clamp(0.0, 100.0))
            .unwrap_or(0.0);

        // Disk
        let disk = iokit::disk_totals();
        s.disk_read_bytes = disk.read_bytes;
        s.disk_write_bytes = disk.write_bytes;
        s.disk_read_ops = disk.read_ops;
        s.disk_write_ops = disk.write_ops;
        if let (Some(p), true) = (self.prev_disk, interval_s > 0.0) {
            s.disk_read_rate = disk.read_bytes.saturating_sub(p.read_bytes) as f64 / interval_s;
            s.disk_write_rate = disk.write_bytes.saturating_sub(p.write_bytes) as f64 / interval_s;
            s.disk_read_ops_rate = disk.read_ops.saturating_sub(p.read_ops) as f64 / interval_s;
            s.disk_write_ops_rate = disk.write_ops.saturating_sub(p.write_ops) as f64 / interval_s;
        }
        self.prev_disk = Some(disk);
        if let Some((free, total)) = volume_space("/") {
            s.disk_free = free;
            s.disk_total = total;
        }

        // Network
        let net = net_totals();
        s.net_rx_bytes = net.rx_bytes;
        s.net_tx_bytes = net.tx_bytes;
        s.net_rx_packets = net.rx_packets;
        s.net_tx_packets = net.tx_packets;
        if let (Some(p), true) = (self.prev_net, interval_s > 0.0) {
            s.net_rx_rate = net.rx_bytes.saturating_sub(p.rx_bytes) as f64 / interval_s;
            s.net_tx_rate = net.tx_bytes.saturating_sub(p.tx_bytes) as f64 / interval_s;
            s.net_rx_packets_rate = net.rx_packets.saturating_sub(p.rx_packets) as f64 / interval_s;
            s.net_tx_packets_rate = net.tx_packets.saturating_sub(p.tx_packets) as f64 / interval_s;
        }
        self.prev_net = Some(net);

        s.battery = iokit::battery();
        s
    }
}

pub fn sysctl_u64(name: &str) -> Option<u64> {
    let cname = std::ffi::CString::new(name).ok()?;
    let mut buf = [0u8; 8];
    let mut len = buf.len();
    // SAFETY: the kernel writes at most `len` bytes.
    let rc = unsafe { libc::sysctlbyname(cname.as_ptr(), buf.as_mut_ptr() as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) };
    if rc != 0 {
        return None;
    }
    Some(match len {
        4 => u32::from_ne_bytes(buf[..4].try_into().unwrap()) as u64,
        8 => u64::from_ne_bytes(buf),
        _ => return None,
    })
}

fn boot_time() -> Option<f64> {
    let mut tv: libc::timeval = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::timeval>();
    let name = c"kern.boottime";
    // SAFETY: writes a timeval.
    let rc = unsafe { libc::sysctlbyname(name.as_ptr(), &mut tv as *mut _ as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) };
    (rc == 0).then(|| tv.tv_sec as f64 + tv.tv_usec as f64 / 1e6)
}

/// Per-CPU [user, system, idle, nice] ticks since boot.
fn cpu_ticks() -> Option<Vec<[u64; 4]>> {
    let mut count: libc::natural_t = 0;
    let mut info: libc::processor_info_array_t = std::ptr::null_mut();
    let mut info_count: libc::mach_msg_type_number_t = 0;
    // SAFETY: on success the kernel allocates `info` which we deallocate below.
    unsafe {
        let rc = libc::host_processor_info(
            libc::mach_host_self(),
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut count,
            &mut info,
            &mut info_count,
        );
        if rc != 0 || info.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(info, info_count as usize);
        let out = (0..count as usize)
            .map(|i| {
                let b = i * 4;
                [slice[b] as u32 as u64, slice[b + 1] as u32 as u64, slice[b + 2] as u32 as u64, slice[b + 3] as u32 as u64]
            })
            .collect();
        libc::vm_deallocate(
            libc::mach_task_self(),
            info as libc::vm_address_t,
            (info_count as usize * std::mem::size_of::<libc::integer_t>()) as libc::vm_size_t,
        );
        Some(out)
    }
}

fn vm_stats() -> Option<libc::vm_statistics64> {
    let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = (std::mem::size_of::<libc::vm_statistics64>() / std::mem::size_of::<libc::integer_t>()) as libc::mach_msg_type_number_t;
    // SAFETY: count is the struct size in integer_t units.
    let rc = unsafe { libc::host_statistics64(libc::mach_host_self(), libc::HOST_VM_INFO64, &mut vm as *mut _ as libc::host_info64_t, &mut count) };
    (rc == 0).then_some(vm)
}

fn swap() -> Option<libc::xsw_usage> {
    let mut x: libc::xsw_usage = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::xsw_usage>();
    let name = c"vm.swapusage";
    // SAFETY: writes an xsw_usage.
    let rc = unsafe { libc::sysctlbyname(name.as_ptr(), &mut x as *mut _ as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) };
    (rc == 0).then_some(x)
}

fn volume_space(path: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: writes a statfs.
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let bs = st.f_bsize as u64;
    Some((st.f_bavail * bs, st.f_blocks * bs))
}

/// 64-bit interface counters via sysctl NET_RT_IFLIST2, skipping loopback.
pub fn net_totals() -> NetTotals {
    let mut mib = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
    let mut len: usize = 0;
    let mut t = NetTotals::default();
    // SAFETY: first call sizes the buffer, second fills it.
    unsafe {
        if libc::sysctl(mib.as_mut_ptr(), 6, std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) != 0 {
            return t;
        }
        let mut buf = vec![0u8; len + 2048];
        len = buf.len();
        if libc::sysctl(mib.as_mut_ptr(), 6, buf.as_mut_ptr() as *mut libc::c_void, &mut len, std::ptr::null_mut(), 0) != 0 {
            return t;
        }
        let mut off = 0usize;
        while off + std::mem::size_of::<libc::if_msghdr>() <= len {
            let hdr = &*(buf.as_ptr().add(off) as *const libc::if_msghdr);
            let msglen = hdr.ifm_msglen as usize;
            if msglen == 0 {
                break;
            }
            if hdr.ifm_type as i32 == libc::RTM_IFINFO2 && off + std::mem::size_of::<libc::if_msghdr2>() <= len {
                let h2 = &*(buf.as_ptr().add(off) as *const libc::if_msghdr2);
                const IFF_LOOPBACK: i32 = 0x8;
                if h2.ifm_flags & IFF_LOOPBACK == 0 {
                    let d = &h2.ifm_data;
                    t.rx_bytes += d.ifi_ibytes;
                    t.tx_bytes += d.ifi_obytes;
                    t.rx_packets += d.ifi_ipackets;
                    t.tx_packets += d.ifi_opackets;
                }
            }
            off += msglen;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_is_sane() {
        let mut s = SystemSampler::new();
        let a = s.sample();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let b = s.sample();
        assert!(!b.cores.is_empty());
        let sum = b.cpu_user + b.cpu_system + b.cpu_idle;
        assert!((sum - 100.0).abs() < 0.5, "{sum}");
        assert!(b.mem_total > 1 << 30);
        assert!(b.mem_used > 0 && b.mem_used <= b.mem_total);
        assert!(b.mem_wired > 0);
        assert!([1, 2, 4].contains(&b.pressure_level));
        assert!(b.net_rx_bytes >= a.net_rx_bytes);
        assert!(b.disk_total > b.disk_free);
        assert!(b.uptime_s > 0.0);
        assert!(b.interval_s > 0.25);
        assert_eq!(b.cores.len() as u32, (b.perf_cores + b.efficiency_cores).max(b.cores.len() as u32));
    }

    #[test]
    fn busy_thread_shows_up_in_cpu() {
        let mut s = SystemSampler::new();
        s.sample();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let st = stop.clone();
        let h = std::thread::spawn(move || {
            let mut x = 0u64;
            while !st.load(std::sync::atomic::Ordering::Relaxed) {
                x = x.wrapping_add(1);
            }
            x
        });
        std::thread::sleep(std::time::Duration::from_millis(500));
        let b = s.sample();
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        h.join().unwrap();
        let max_core = b.cores.iter().cloned().fold(0.0, f64::max);
        assert!(max_core > 50.0, "{:?}", b.cores);
    }
}
