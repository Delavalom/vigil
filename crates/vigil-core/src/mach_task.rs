//! Per-process numbers that only Mach task ports expose: compressed memory
//! (through a task *name* port, which macOS hands out for your own processes
//! and to root for all) and Mach port counts (through a full task port,
//! which macOS only grants to root, and not for hardened or Apple processes).

type KernReturn = i32;
type MachPort = u32;

const KERN_SUCCESS: KernReturn = 0;
const TASK_VM_INFO: i32 = 22;

/// `struct task_vm_info` from `<mach/task_info.h>` up to `phys_footprint`
/// (the kernel fills as many 32-bit words as we ask for).
#[repr(C)]
#[derive(Default)]
struct TaskVmInfo {
    virtual_size: u64,
    region_count: i32,
    page_size: i32,
    resident_size: u64,
    resident_size_peak: u64,
    device: u64,
    device_peak: u64,
    internal: u64,
    internal_peak: u64,
    external: u64,
    external_peak: u64,
    reusable: u64,
    reusable_peak: u64,
    purgeable_volatile_pmap: u64,
    purgeable_volatile_resident: u64,
    purgeable_volatile_virtual: u64,
    compressed: u64,
    compressed_peak: u64,
    compressed_lifetime: u64,
    phys_footprint: u64,
}

#[repr(C)]
#[derive(Default)]
struct IpcInfoSpaceBasic {
    genno_mask: u32,
    table_size: u32,
    table_next: u32,
    table_inuse: u32,
    reserved: [u32; 2],
}

unsafe extern "C" {
    static mach_task_self_: MachPort;
    fn task_name_for_pid(target: MachPort, pid: i32, out: *mut MachPort) -> KernReturn;
    fn task_for_pid(target: MachPort, pid: i32, out: *mut MachPort) -> KernReturn;
    fn task_inspect_for_pid(target: MachPort, pid: i32, out: *mut MachPort) -> KernReturn;
    fn task_info(task: MachPort, flavor: i32, info: *mut i32, count: *mut u32) -> KernReturn;
    fn mach_port_space_basic_info(task: MachPort, info: *mut IpcInfoSpaceBasic) -> KernReturn;
    fn mach_port_deallocate(task: MachPort, name: MachPort) -> KernReturn;
}

fn this_task() -> MachPort {
    // SAFETY: a process-wide constant set up by libSystem before main.
    unsafe { mach_task_self_ }
}

/// A send right we own, released on drop.
struct Port(MachPort);

impl Drop for Port {
    fn drop(&mut self) {
        if self.0 != 0 && self.0 != this_task() {
            // SAFETY: we own exactly one reference to this right.
            unsafe { mach_port_deallocate(this_task(), self.0) };
        }
    }
}

fn name_port(pid: i32) -> Option<Port> {
    if pid as u32 == std::process::id() {
        return Some(Port(this_task()));
    }
    let mut p: MachPort = 0;
    // SAFETY: out-pointer to a local.
    let kr = unsafe { task_name_for_pid(this_task(), pid, &mut p) };
    (kr == KERN_SUCCESS && p != 0).then_some(Port(p))
}

/// Bytes of this process's memory held in the compressor (Activity Monitor's
/// "Compressed Mem"). `None` when macOS won't give us the task's name port.
pub fn compressed(pid: i32) -> Option<u64> {
    let port = name_port(pid)?;
    let mut info = TaskVmInfo::default();
    let mut count = (std::mem::size_of::<TaskVmInfo>() / 4) as u32;
    // SAFETY: `info` is `count` 32-bit words long.
    let kr = unsafe { task_info(port.0, TASK_VM_INFO, &mut info as *mut TaskVmInfo as *mut i32, &mut count) };
    // Older kernels may fill fewer words; `compressed` ends at word 32.
    (kr == KERN_SUCCESS && count >= 32).then_some(info.compressed)
}

/// Number of Mach ports the process holds. Tries the inspect port first (root
/// gets it for most processes, platform binaries included), then the full task
/// port. As a normal user this only works for ourselves.
pub fn ports(pid: i32) -> Option<u32> {
    if pid as u32 == std::process::id() {
        return basic_info(&Port(this_task()));
    }
    type Getter = unsafe extern "C" fn(MachPort, i32, *mut MachPort) -> KernReturn;
    let getters: [Getter; 2] = [task_inspect_for_pid, task_for_pid];
    getters.into_iter().find_map(|get| {
        let mut p: MachPort = 0;
        // SAFETY: out-pointer to a local.
        let kr = unsafe { get(this_task(), pid, &mut p) };
        (kr == KERN_SUCCESS && p != 0).then(|| Port(p)).and_then(|port| basic_info(&port))
    })
}

fn basic_info(port: &Port) -> Option<u32> {
    let mut info = IpcInfoSpaceBasic::default();
    // SAFETY: out-pointer to a local struct of the right layout.
    let kr = unsafe { mach_port_space_basic_info(port.0, &mut info) };
    (kr == KERN_SUCCESS).then_some(info.table_inuse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_sdk() {
        // task_vm_info through phys_footprint: 18 u64 + 2 i32 = 152 bytes.
        assert_eq!(std::mem::size_of::<TaskVmInfo>(), 152);
        assert_eq!(std::mem::size_of::<IpcInfoSpaceBasic>(), 24);
    }

    #[test]
    fn reads_own_compressed_memory_and_ports() {
        let me = std::process::id() as i32;
        assert!(compressed(me).is_some());
        let n = ports(me).expect("own port count");
        assert!(n > 0);
    }

    #[test]
    fn reads_compressed_memory_of_a_child_we_own() {
        let mut child = std::process::Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let c = compressed(child.id() as i32);
        child.kill().ok();
        child.wait().ok();
        assert!(c.is_some(), "task name port for our own child");
    }

    #[test]
    fn many_lookups_do_not_leak_ports() {
        let me = std::process::id() as i32;
        let mut child = std::process::Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let before = ports(me).unwrap();
        for _ in 0..500 {
            compressed(child.id() as i32);
        }
        let after = ports(me).unwrap();
        child.kill().ok();
        child.wait().ok();
        assert!(after < before + 20, "port count grew from {before} to {after}");
    }
}
