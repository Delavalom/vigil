//! `proc_pid_rusage` (flavor 6) plus `PROC_PIDTASKINFO`, converted to plain
//! nanoseconds and bytes.
//!
//! Both calls fail with EPERM for processes owned by another user unless the
//! caller is root. The privileged helper calls [`read_usage`] for every pid and
//! ships the results back, so this struct is also the wire format.

use serde::{Deserialize, Serialize};

use crate::time::ticks_to_ns;

const RUSAGE_INFO_V6: libc::c_int = 6;
const PROC_PIDTASKINFO: libc::c_int = 4;

/// Mirror of `struct rusage_info_v6` from `<sys/resource.h>` (macOS 26 SDK).
#[repr(C)]
#[derive(Clone, Copy)]
struct RawRusageV6 {
    ri_uuid: [u8; 16],
    ri_user_time: u64,
    ri_system_time: u64,
    ri_pkg_idle_wkups: u64,
    ri_interrupt_wkups: u64,
    ri_pageins: u64,
    ri_wired_size: u64,
    ri_resident_size: u64,
    ri_phys_footprint: u64,
    ri_proc_start_abstime: u64,
    ri_proc_exit_abstime: u64,
    ri_child_user_time: u64,
    ri_child_system_time: u64,
    ri_child_pkg_idle_wkups: u64,
    ri_child_interrupt_wkups: u64,
    ri_child_pageins: u64,
    ri_child_elapsed_abstime: u64,
    ri_diskio_bytesread: u64,
    ri_diskio_byteswritten: u64,
    ri_cpu_time_qos_default: u64,
    ri_cpu_time_qos_maintenance: u64,
    ri_cpu_time_qos_background: u64,
    ri_cpu_time_qos_utility: u64,
    ri_cpu_time_qos_legacy: u64,
    ri_cpu_time_qos_user_initiated: u64,
    ri_cpu_time_qos_user_interactive: u64,
    ri_billed_system_time: u64,
    ri_serviced_system_time: u64,
    ri_logical_writes: u64,
    ri_lifetime_max_phys_footprint: u64,
    ri_instructions: u64,
    ri_cycles: u64,
    ri_billed_energy: u64,
    ri_serviced_energy: u64,
    ri_interval_max_phys_footprint: u64,
    ri_runnable_time: u64,
    ri_flags: u64,
    ri_user_ptime: u64,
    ri_system_ptime: u64,
    ri_pinstructions: u64,
    ri_pcycles: u64,
    ri_energy_nj: u64,
    ri_penergy_nj: u64,
    ri_secure_time_in_system: u64,
    ri_secure_ptime_in_system: u64,
    ri_neural_footprint: u64,
    ri_lifetime_max_neural_footprint: u64,
    ri_interval_max_neural_footprint: u64,
    ri_conclave_footprint: u64,
    ri_page_wait_time_mach: u64,
    ri_page_cache_hits: u64,
    ri_reserved: [u64; 6],
}

/// `struct proc_taskinfo` from `<sys/proc_info.h>`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawTaskInfo {
    pti_virtual_size: u64,
    pti_resident_size: u64,
    pti_total_user: u64,
    pti_total_system: u64,
    pti_threads_user: u64,
    pti_threads_system: u64,
    pti_policy: i32,
    pti_faults: i32,
    pti_pageins: i32,
    pti_cow_faults: i32,
    pti_messages_sent: i32,
    pti_messages_received: i32,
    pti_syscalls_mach: i32,
    pti_syscalls_unix: i32,
    pti_csw: i32,
    pti_threadnum: i32,
    pti_numrunning: i32,
    pti_priority: i32,
}

/// Cumulative usage counters for one process. All times in nanoseconds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub pid: i32,
    pub user_ns: u64,
    pub system_ns: u64,
    pub idle_wakeups: u64,
    pub interrupt_wakeups: u64,
    pub pageins: u64,
    pub resident: u64,
    pub footprint: u64,
    pub peak_footprint: u64,
    pub disk_read: u64,
    pub disk_written: u64,
    pub logical_writes: u64,
    /// CPU time per QoS class: default, maintenance, background, utility,
    /// legacy, user-initiated, user-interactive.
    pub qos_ns: [u64; 7],
    pub energy_nj: u64,
    pub billed_energy: u64,
    pub instructions: u64,
    pub cycles: u64,
    pub runnable_ns: u64,
    pub threads: Option<u32>,
    pub virtual_size: Option<u64>,
    pub faults: Option<u64>,
    pub syscalls: Option<u64>,
    pub context_switches: Option<u64>,
    pub messages_sent: Option<u64>,
    pub messages_received: Option<u64>,
    /// Bytes in the memory compressor (needs the task's name port).
    pub compressed: Option<u64>,
    /// Mach ports held (needs a full task port; filled by the helper).
    pub ports: Option<u32>,
}

impl Usage {
    pub fn cpu_ns(&self) -> u64 {
        self.user_ns + self.system_ns
    }
}

/// Reads usage for `pid`. Returns `None` when the kernel refuses (EPERM for
/// other users' processes when not root, ESRCH when the process is gone).
pub fn read_usage(pid: i32) -> Option<Usage> {
    let mut raw: RawRusageV6 = unsafe { std::mem::zeroed() };
    // SAFETY: the kernel writes at most sizeof(rusage_info_v6) bytes into raw.
    let rc = unsafe {
        libc::proc_pid_rusage(
            pid,
            RUSAGE_INFO_V6,
            &mut raw as *mut RawRusageV6 as *mut libc::rusage_info_t,
        )
    };
    if rc != 0 {
        return None;
    }
    let t = ticks_to_ns;
    let mut usage = Usage {
        pid,
        user_ns: t(raw.ri_user_time),
        system_ns: t(raw.ri_system_time),
        // Apple Silicon has no package idle state, so the kernel leaves
        // ri_pkg_idle_wkups at 0; top and Activity Monitor show the
        // interrupt wakeups there instead.
        idle_wakeups: if raw.ri_pkg_idle_wkups == 0 { raw.ri_interrupt_wkups } else { raw.ri_pkg_idle_wkups },
        interrupt_wakeups: raw.ri_interrupt_wkups,
        pageins: raw.ri_pageins,
        resident: raw.ri_resident_size,
        footprint: raw.ri_phys_footprint,
        peak_footprint: raw.ri_lifetime_max_phys_footprint,
        disk_read: raw.ri_diskio_bytesread,
        disk_written: raw.ri_diskio_byteswritten,
        logical_writes: raw.ri_logical_writes,
        qos_ns: [
            t(raw.ri_cpu_time_qos_default),
            t(raw.ri_cpu_time_qos_maintenance),
            t(raw.ri_cpu_time_qos_background),
            t(raw.ri_cpu_time_qos_utility),
            t(raw.ri_cpu_time_qos_legacy),
            t(raw.ri_cpu_time_qos_user_initiated),
            t(raw.ri_cpu_time_qos_user_interactive),
        ],
        energy_nj: raw.ri_energy_nj,
        billed_energy: raw.ri_billed_energy,
        instructions: raw.ri_instructions,
        cycles: raw.ri_cycles,
        runnable_ns: t(raw.ri_runnable_time),
        ..Default::default()
    };
    if let Some(ti) = read_taskinfo(pid) {
        usage.threads = Some(ti.pti_threadnum.max(0) as u32);
        usage.virtual_size = Some(ti.pti_virtual_size);
        usage.faults = Some(ti.pti_faults.max(0) as u64);
        usage.syscalls =
            Some(ti.pti_syscalls_mach.max(0) as u64 + ti.pti_syscalls_unix.max(0) as u64);
        usage.context_switches = Some(ti.pti_csw.max(0) as u64);
        usage.messages_sent = Some(ti.pti_messages_sent.max(0) as u64);
        usage.messages_received = Some(ti.pti_messages_received.max(0) as u64);
    }
    usage.compressed = crate::mach_task::compressed(pid);
    Some(usage)
}

fn read_taskinfo(pid: i32) -> Option<RawTaskInfo> {
    let mut ti: RawTaskInfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<RawTaskInfo>() as libc::c_int;
    // SAFETY: buffer is exactly `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            PROC_PIDTASKINFO,
            0,
            &mut ti as *mut RawTaskInfo as *mut libc::c_void,
            size,
        )
    };
    (n == size).then_some(ti)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_sdk() {
        // 16 bytes uuid + 54 u64 fields + 6 reserved.
        assert_eq!(std::mem::size_of::<RawRusageV6>(), 16 + 8 * (50 + 6));
        assert_eq!(std::mem::size_of::<RawTaskInfo>(), 6 * 8 + 12 * 4);
    }

    #[test]
    fn reads_self() {
        let pid = std::process::id() as i32;
        // burn a little CPU so the counters move
        let mut x = 0u64;
        for i in 0..2_000_000u64 {
            x = x.wrapping_add(i * i);
        }
        assert!(x > 0);
        let u = read_usage(pid).expect("own process is readable");
        assert!(u.cpu_ns() > 0);
        assert!(u.footprint > 0);
        assert!(u.threads.unwrap_or(0) >= 1);
        // QoS buckets add up to roughly the total CPU time.
        let qos: u64 = u.qos_ns.iter().sum();
        assert!(qos <= u.cpu_ns() * 2 + 10_000_000);
    }

    #[test]
    fn launchd_is_refused_without_root() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        assert!(read_usage(1).is_none());
    }
}

#[cfg(test)]
mod idle_wakeup_tests {
    #[test]
    fn busy_processes_report_idle_wakeups() {
        // Timer sleeps wake an idle core to run us again.
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let u = super::read_usage(std::process::id() as i32).expect("own usage");
        assert!(u.idle_wakeups > 0, "idle wakeups stayed 0: {u:?}");
    }
}
