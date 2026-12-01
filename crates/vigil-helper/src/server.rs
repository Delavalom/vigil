//! The helper's listening side. Runs as root under launchd in production and
//! as the current user in `--foreground` mode for tests.
//!
//! Security model:
//! - The socket file is owned by the allowed uid and has mode 0600, created
//!   under umask 077 so it is never wider than that, even briefly.
//! - Every accepted connection is checked with `getpeereid`; only the allowed
//!   uid is served, everybody else is closed without a reply.
//! - Requests are a closed enum (no shell, no paths). Lines are capped at
//!   [`MAX_REQUEST_LINE`], connections time out when idle, and the number of
//!   concurrent connections is capped.
//! - Signals: only [`ALLOWED_SIGNALS`], never to pid <= 1 (covers kernel_task,
//!   launchd and every process-group / broadcast form of `kill`), never to the
//!   helper itself, never to a process named `kernel_task`.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, bail};
use log::{debug, info, warn};

use crate::protocol::{ALLOWED_SIGNALS, MAX_PIDS_PER_REQUEST, MAX_REQUEST_LINE, Request, Response};

/// A connection that sends nothing for this long is closed.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Concurrent connections served at once; more are closed immediately.
pub const MAX_CONNECTIONS: usize = 16;

#[derive(Clone, Debug)]
pub struct Config {
    pub socket: PathBuf,
    pub allow_uid: u32,
}

/// Whether a connecting peer may use the helper. Only the one uid named in
/// the LaunchDaemon plist is served; root is not special-cased.
pub fn peer_allowed(peer_uid: u32, allow_uid: u32) -> bool {
    peer_uid == allow_uid
}

/// `getpeereid` on a connected Unix socket: the peer's effective uid.
pub fn peer_uid(stream: &UnixStream) -> std::io::Result<u32> {
    let mut uid: libc::uid_t = u32::MAX;
    let mut gid: libc::gid_t = u32::MAX;
    // SAFETY: valid fd, out-pointers to locals.
    let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(uid)
}

/// Why a signal request is refused, or `None` when it may be sent.
pub fn signal_refusal(pid: i32, signal: i32, own_pid: i32) -> Option<&'static str> {
    if !ALLOWED_SIGNALS.contains(&signal) {
        return Some("signal not allowed");
    }
    if pid <= 1 {
        return Some("refused: pid <= 1");
    }
    if pid == own_pid {
        return Some("refused: the helper itself");
    }
    if let Some(id) = vigil_core::proc::identity(pid)
        && id.comm == "kernel_task"
    {
        return Some("refused: kernel_task");
    }
    None
}

/// Binds the socket (replacing a stale socket file, never any other kind of
/// file), sets owner and mode, then serves until the process is killed.
pub fn run(cfg: Config) -> anyhow::Result<()> {
    let listener = bind(&cfg)?;
    info!(
        "listening on {} for uid {} (euid {}, pid {})",
        cfg.socket.display(),
        cfg.allow_uid,
        unsafe { libc::geteuid() },
        std::process::id()
    );
    serve(listener, cfg.allow_uid)
}

pub fn bind(cfg: &Config) -> anyhow::Result<UnixListener> {
    let path = &cfg.socket;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => {
            std::fs::remove_file(path).with_context(|| format!("removing stale {}", path.display()))?;
        }
        Ok(_) => bail!("{} exists and is not a socket; refusing to replace it", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("checking {}", path.display())),
    }

    // SAFETY: umask is process-wide; this runs before any thread is spawned.
    let old = unsafe { libc::umask(0o077) };
    let bound = UnixListener::bind(path);
    unsafe { libc::umask(old) };
    let listener = bound.with_context(|| format!("binding {}", path.display()))?;

    secure_socket_file(path, cfg.allow_uid)?;
    Ok(listener)
}

fn secure_socket_file(path: &Path, allow_uid: u32) -> anyhow::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.file_type().is_socket() {
        bail!("{} changed under us", path.display());
    }
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())?;
        // SAFETY: valid C string. lchown never follows a symlink.
        if unsafe { libc::lchown(c.as_ptr(), allow_uid, 0) } != 0 {
            return Err(std::io::Error::last_os_error()).context("chown socket");
        }
    } else if allow_uid != euid {
        // Unprivileged test mode: we cannot give the file away. The uid check
        // on accept still refuses everybody but `allow_uid`.
        warn!("not root: socket stays owned by uid {euid}, allow-uid is {allow_uid}");
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).context("chmod socket")?;
    Ok(())
}

pub fn serve(listener: UnixListener, allow_uid: u32) -> anyhow::Result<()> {
    let active = Arc::new(AtomicUsize::new(0));
    for conn in listener.incoming() {
        let stream = match conn {
            Ok(s) => s,
            Err(e) => {
                warn!("accept: {e}");
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        let uid = match peer_uid(&stream) {
            Ok(u) => u,
            Err(e) => {
                warn!("getpeereid: {e}");
                continue;
            }
        };
        if !peer_allowed(uid, allow_uid) {
            warn!("refused connection from uid {uid}");
            drop(stream);
            continue;
        }
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            active.fetch_sub(1, Ordering::SeqCst);
            warn!("too many connections; closing one");
            continue;
        }
        let active = Arc::clone(&active);
        let spawned = std::thread::Builder::new().name("vigil-helper-conn".into()).spawn(move || {
            debug!("client connected");
            if let Err(e) = handle(stream) {
                debug!("client closed: {e}");
            }
            active.fetch_sub(1, Ordering::SeqCst);
        });
        if let Err(e) = spawned {
            warn!("spawn: {e}");
        }
    }
    Ok(())
}

enum Line {
    Data(Vec<u8>),
    TooLong,
    Eof,
}

fn read_capped_line<R: BufRead>(reader: &mut R) -> std::io::Result<Line> {
    let mut buf = Vec::new();
    let n = reader.by_ref().take(MAX_REQUEST_LINE as u64).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(Line::Eof);
    }
    if buf.last() != Some(&b'\n') {
        // Either the cap was hit or the peer closed mid-line.
        return Ok(if n >= MAX_REQUEST_LINE { Line::TooLong } else { Line::Eof });
    }
    buf.pop();
    Ok(Line::Data(buf))
}

fn handle(stream: UnixStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(IDLE_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::with_capacity(8192, stream);
    let own_pid = std::process::id() as i32;
    loop {
        let line = match read_capped_line(&mut reader)? {
            Line::Eof => return Ok(()),
            Line::TooLong => {
                warn!("request line over {MAX_REQUEST_LINE} bytes; closing");
                write_response(&mut writer, &Response::err("request too long"))?;
                return Ok(());
            }
            Line::Data(d) => d,
        };
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let resp = match serde_json::from_slice::<Request>(&line) {
            Ok(req) => dispatch(req, own_pid),
            Err(_) => Response::err("bad request"),
        };
        write_response(&mut writer, &resp)?;
    }
}

fn write_response(w: &mut UnixStream, resp: &Response) -> std::io::Result<()> {
    let mut out = serde_json::to_vec(resp).map_err(std::io::Error::other)?;
    out.push(b'\n');
    w.write_all(&out)?;
    w.flush()
}

/// Executes one request. Public so tests can drive it without a socket.
pub fn dispatch(req: Request, own_pid: i32) -> Response {
    match req {
        Request::Hello => Response {
            ok: true,
            version: Some(crate::VERSION.to_string()),
            euid: Some(unsafe { libc::geteuid() }),
            pid: Some(own_pid),
            ..Default::default()
        },
        Request::UsageAll => {
            let mut usage: Vec<_> =
                vigil_core::proc::list_pids().into_iter().filter_map(vigil_core::rusage::read_usage).collect();
            crate::ports::fill(&mut usage);
            Response { ok: true, usage: Some(usage), ..Default::default() }
        }
        Request::Usage { pids } => {
            if pids.len() > MAX_PIDS_PER_REQUEST {
                return Response::err("too many pids");
            }
            let usage: Vec<_> = pids.into_iter().filter_map(vigil_core::rusage::read_usage).collect();
            Response { ok: true, usage: Some(usage), ..Default::default() }
        }
        Request::Signal { pid, signal } => {
            if let Some(why) = signal_refusal(pid, signal, own_pid) {
                warn!("signal {signal} to pid {pid}: {why}");
                return Response::err(why);
            }
            // SAFETY: plain syscall; pid > 1 so it never targets a group.
            let rc = unsafe { libc::kill(pid, signal) };
            if rc != 0 {
                let e = std::io::Error::last_os_error();
                info!("signal {signal} to pid {pid} failed: {e}");
                return Response::err(format!("kill failed: {e}"));
            }
            info!("sent signal {signal} to pid {pid}");
            Response::ok()
        }
        Request::OpenFiles { pid } => {
            if pid < 0 {
                return Response::err("bad pid");
            }
            match vigil_core::proc::open_files(pid) {
                Some(files) => Response { ok: true, files: Some(files), ..Default::default() },
                None => Response::err("cannot read open files"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn uid_check_is_exact() {
        assert!(peer_allowed(501, 501));
        assert!(!peer_allowed(502, 501));
        assert!(!peer_allowed(0, 501), "root is not let in implicitly");
        assert!(!peer_allowed(u32::MAX, 501));
    }

    #[test]
    fn signal_rules() {
        let me = std::process::id() as i32;
        assert!(signal_refusal(0, libc::SIGTERM, me).is_some());
        assert!(signal_refusal(1, libc::SIGKILL, me).is_some());
        assert!(signal_refusal(-1, libc::SIGKILL, me).is_some());
        assert!(signal_refusal(-500, libc::SIGKILL, me).is_some());
        assert!(signal_refusal(me, libc::SIGTERM, me).is_some());
        assert_eq!(signal_refusal(4242, libc::SIGUSR1, me), Some("signal not allowed"));
        assert_eq!(signal_refusal(4242, 0, me), Some("signal not allowed"));
        assert!(signal_refusal(999_999, libc::SIGTERM, me).is_none());
    }

    #[test]
    fn capped_reader() {
        let mut ok = Cursor::new(b"{\"op\":\"Hello\"}\nrest".to_vec());
        assert!(matches!(read_capped_line(&mut ok).unwrap(), Line::Data(d) if d == b"{\"op\":\"Hello\"}"));
        let big = vec![b'a'; MAX_REQUEST_LINE + 10];
        assert!(matches!(read_capped_line(&mut Cursor::new(big)).unwrap(), Line::TooLong));
        let mut exact = vec![b'a'; MAX_REQUEST_LINE - 1];
        exact.push(b'\n');
        assert!(matches!(read_capped_line(&mut Cursor::new(exact)).unwrap(), Line::Data(_)));
        assert!(matches!(read_capped_line(&mut Cursor::new(Vec::new())).unwrap(), Line::Eof));
    }

    #[test]
    fn dispatch_hello_and_usage() {
        let me = std::process::id() as i32;
        let r = dispatch(Request::Hello, me);
        assert!(r.ok);
        assert_eq!(r.pid, Some(me));
        let r = dispatch(Request::Usage { pids: vec![me, -5] }, me);
        let u = r.usage.unwrap();
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].pid, me);
        let r = dispatch(Request::Usage { pids: vec![0; MAX_PIDS_PER_REQUEST + 1] }, me);
        assert!(!r.ok);
    }
}
