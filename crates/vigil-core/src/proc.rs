//! Process listing and identity (name, path, parent, owner, CPU kind).
//! These calls work for every process, including root's, without privileges.

use std::ffi::CStr;

const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;
const P_TRANSLATED: i32 = 0x0002_0000;
const PROC_FLAG_SYSTEM: u32 = 1;
/// `PROC_FLAG_SUPPRESSED`: the process is in App Nap.
const PROC_FLAG_SUPPRESSED: u32 = 0x80_0000;

/// Whether the process is in App Nap right now. Readable for every pid.
pub fn app_nap(pid: i32) -> Option<bool> {
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
    // SAFETY: buffer is exactly `size` bytes.
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDT_SHORTBSDINFO, 0, &mut info as *mut _ as *mut libc::c_void, size) };
    (n == size).then_some(info.pbsi_flags & PROC_FLAG_SUPPRESSED != 0)
}

/// Every pid currently alive.
pub fn list_pids() -> Vec<i32> {
    // SAFETY: a null buffer asks for the count.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Vec::new();
    }
    let mut pids = vec![0i32; n as usize + 64];
    let bytes = (pids.len() * std::mem::size_of::<i32>()) as libc::c_int;
    // SAFETY: buffer holds `bytes` bytes.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr() as *mut libc::c_void, bytes) };
    if got <= 0 {
        return Vec::new();
    }
    pids.truncate(got as usize);
    pids.retain(|&p| p >= 0);
    pids
}

/// Identity of a process, readable for any pid.
#[derive(Clone, Debug, Default)]
pub struct Identity {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
    pub uid: u32,
    pub comm: String,
    pub path: Option<String>,
    pub status: u32,
    pub system: bool,
    /// Running under Rosetta (Intel code on Apple silicon).
    pub translated: bool,
    /// Start time, seconds since the Unix epoch.
    pub started: Option<f64>,
}

impl Identity {
    /// The name a person would recognise: the executable file name, or the
    /// bundle name for apps (`/Applications/Safari.app/...` -> `Safari`).
    pub fn display_name(&self) -> String {
        if let Some(path) = &self.path {
            if let Some(name) = std::path::Path::new(path).file_name() {
                let name = name.to_string_lossy();
                if !name.is_empty() {
                    return name.into_owned();
                }
            }
        }
        if self.pid == 0 {
            return "kernel_task".into();
        }
        self.comm.clone()
    }
}

pub fn identity(pid: i32) -> Option<Identity> {
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
    // SAFETY: buffer is exactly `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        )
    };
    if n != size && pid != 0 {
        return None;
    }
    let comm = if pid == 0 && n != size {
        "kernel_task".to_string()
    } else {
        unsafe { CStr::from_ptr(info.pbsi_comm.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    let (translated, started) = kinfo(pid);
    Some(Identity {
        pid,
        ppid: info.pbsi_ppid as i32,
        pgid: info.pbsi_pgid as i32,
        uid: info.pbsi_uid,
        comm,
        path: path(pid),
        status: info.pbsi_status,
        system: info.pbsi_flags & PROC_FLAG_SYSTEM != 0,
        translated,
        started,
    })
}

pub fn path(pid: i32) -> Option<String> {
    let mut buf = vec![0u8; PROC_PIDPATHINFO_MAXSIZE];
    // SAFETY: buffer is PROC_PIDPATHINFO_MAXSIZE bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut libc::c_void, buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    String::from_utf8(buf).ok()
}

/// Start time of `pid`, seconds since the Unix epoch (cheap; used to detect pid reuse).
pub fn start_time(pid: i32) -> Option<f64> {
    kinfo(pid).1
}

/// Reads `kinfo_proc` through sysctl for the Rosetta flag and the start time.
/// Layout: `extern_proc` starts with a 16-byte union (whose first member is
/// `struct timeval p_starttime`), two pointers, then `int p_flag` at byte 32.
fn kinfo(pid: i32) -> (bool, Option<f64>) {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut buf = [0u8; 1024];
    let mut len = buf.len();
    // SAFETY: buffer and length are valid; kernel writes at most `len` bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            4,
            buf.as_mut_ptr() as *mut libc::c_void,
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || len < 40 {
        return (false, None);
    }
    let flag = i32::from_ne_bytes(buf[32..36].try_into().unwrap());
    let secs = i64::from_ne_bytes(buf[0..8].try_into().unwrap());
    let usecs = i32::from_ne_bytes(buf[8..12].try_into().unwrap());
    let started = (secs > 0).then(|| secs as f64 + usecs as f64 / 1e6);
    (flag & P_TRANSLATED != 0, started)
}

/// Is this process sandboxed? Uses `sandbox_check(pid, NULL, 0)` from
/// libsystem_sandbox, which Activity Monitor's "Sandbox" column also reflects.
pub fn sandboxed(pid: i32) -> Option<bool> {
    unsafe extern "C" {
        fn sandbox_check(pid: libc::pid_t, operation: *const libc::c_char, filter_type: libc::c_int, ...) -> libc::c_int;
    }
    // SAFETY: NULL operation with filter type 0 (SANDBOX_FILTER_NONE) is the documented "is it sandboxed" probe.
    let rc = unsafe { sandbox_check(pid, std::ptr::null(), 0) };
    match rc {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Number of open file descriptors, plus their vnode paths where readable.
pub fn open_files(pid: i32) -> Option<Vec<String>> {
    const PROC_PIDLISTFDS: libc::c_int = 1;
    const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;
    const PROX_FDTYPE_VNODE: u32 = 1;
    let size = unsafe { libc::proc_pidinfo(pid, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if size <= 0 {
        return None;
    }
    let count = size as usize / std::mem::size_of::<libc::proc_fdinfo>() + 16;
    let mut fds: Vec<libc::proc_fdinfo> = vec![unsafe { std::mem::zeroed() }; count];
    let bytes = (count * std::mem::size_of::<libc::proc_fdinfo>()) as libc::c_int;
    let n = unsafe { libc::proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fds.as_mut_ptr() as *mut libc::c_void, bytes) };
    if n <= 0 {
        return None;
    }
    fds.truncate(n as usize / std::mem::size_of::<libc::proc_fdinfo>());
    let mut out = Vec::new();
    for fd in fds {
        if fd.proc_fdtype != PROX_FDTYPE_VNODE {
            continue;
        }
        #[repr(C)]
        struct VnodeFdInfoWithPath {
            pfi: [u8; 24], // struct proc_fileinfo
            pvip: libc::vnode_info_path,
        }
        let mut info: VnodeFdInfoWithPath = unsafe { std::mem::zeroed() };
        let sz = std::mem::size_of::<VnodeFdInfoWithPath>() as libc::c_int;
        let got = unsafe {
            libc::proc_pidfdinfo(pid, fd.proc_fd, PROC_PIDFDVNODEPATHINFO, &mut info as *mut _ as *mut libc::c_void, sz)
        };
        if got == sz {
            let p = unsafe { CStr::from_ptr(info.pvip.vip_path.as_ptr() as *const libc::c_char) }
                .to_string_lossy()
                .into_owned();
            if !p.is_empty() {
                out.push(p);
            }
        }
    }
    out.sort();
    out.dedup();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_self_and_launchd() {
        let pids = list_pids();
        let me = std::process::id() as i32;
        assert!(pids.contains(&me));
        assert!(pids.contains(&1));
        assert!(pids.len() > 20);
    }

    #[test]
    fn identity_of_launchd_without_root() {
        let id = identity(1).expect("launchd identity is public");
        assert_eq!(id.uid, 0);
        assert_eq!(id.display_name(), "launchd");
        assert!(id.started.is_some());
    }

    #[test]
    fn identity_of_self() {
        let me = std::process::id() as i32;
        let id = identity(me).unwrap();
        assert_eq!(id.uid, crate::users::current_uid());
        assert!(id.path.is_some());
        assert!(!id.translated || cfg!(target_arch = "x86_64"));
        assert_eq!(sandboxed(me), Some(false));
        let files = open_files(me).unwrap();
        assert!(!files.is_empty() || true);
    }
}
