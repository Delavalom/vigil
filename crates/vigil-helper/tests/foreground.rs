//! Runs the real `vigil-helper` binary unprivileged on a temp socket and talks
//! to it with `HelperClient`.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use vigil_helper::HelperClient;
use vigil_helper::protocol::MAX_REQUEST_LINE;

struct Helper {
    child: Child,
    socket: PathBuf,
}

impl Helper {
    fn start(tag: &str, allow_uid: u32) -> Helper {
        // Keep the path short: sun_path is 104 bytes on macOS.
        let socket = PathBuf::from(format!("/tmp/vh-{}-{tag}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let child = Command::new(env!("CARGO_BIN_EXE_vigil-helper"))
            .args(["--foreground", "--socket"])
            .arg(&socket)
            .args(["--allow-uid", &allow_uid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn helper");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !socket.exists() {
            assert!(Instant::now() < deadline, "helper never created its socket");
            std::thread::sleep(Duration::from_millis(20));
        }
        // Give it a moment past bind() to chmod and start accepting.
        std::thread::sleep(Duration::from_millis(50));
        Helper { child, socket }
    }

    fn client(&self) -> HelperClient {
        // connect_at gives up after 200 ms; under a loaded parallel test run
        // that can happen, so retry for a while.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(c) = HelperClient::connect_at(&self.socket) {
                return c;
            }
            assert!(Instant::now() < deadline, "could not connect to helper");
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.socket);
    }
}

fn my_uid() -> u32 {
    unsafe { libc::getuid() }
}

#[test]
fn end_to_end() {
    let h = Helper::start("e2e", my_uid());

    // Socket file is 0600 and ours.
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = std::fs::symlink_metadata(&h.socket).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), my_uid());

    let mut c = h.client();
    let hello = c.hello().unwrap();
    assert_eq!(hello.version, vigil_helper::VERSION);
    assert_eq!(hello.euid, unsafe { libc::geteuid() });
    assert_eq!(hello.pid, h.child.id() as i32);

    // UsageAll includes this test process.
    let me = std::process::id() as i32;
    let all = c.usage_all().unwrap();
    let mine = all.iter().find(|u| u.pid == me).expect("own pid in UsageAll");
    assert!(mine.cpu_ns() > 0);
    assert!(all.len() > 5);

    // Usage { pids } skips unreadable pids.
    let some = c.usage(&[me, 999_999]).unwrap();
    assert_eq!(some.len(), 1);

    // OpenFiles for ourselves works.
    let files = c.open_files(me).unwrap();
    assert!(files.iter().all(|f| f.starts_with('/')));

    // SIGTERM to a child we own.
    let mut sleeper = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    c.signal(sleeper.id() as i32, libc::SIGTERM).unwrap();
    let status = sleeper.wait().unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(libc::SIGTERM));

    // Refusals.
    let e = c.signal(1, libc::SIGTERM).unwrap_err().to_string();
    assert!(e.contains("refused"), "{e}");
    let e = c.signal(0, libc::SIGKILL).unwrap_err().to_string();
    assert!(e.contains("refused"), "{e}");
    let e = c.signal(-1, libc::SIGKILL).unwrap_err().to_string();
    assert!(e.contains("refused"), "{e}");
    let e = c.signal(hello.pid, libc::SIGKILL).unwrap_err().to_string();
    assert!(e.contains("helper itself"), "{e}");
    let e = c.signal(me, libc::SIGUSR1).unwrap_err().to_string();
    assert!(e.contains("not allowed"), "{e}");

    // Garbage is rejected but the connection stays usable.
    let r = c.send_raw(b"{\"op\":\"Exec\",\"cmd\":\"/bin/sh\"}\n").unwrap();
    assert!(!r.ok);
    let r = c.send_raw(b"not json\n").unwrap();
    assert_eq!(r.error.as_deref(), Some("bad request"));
    assert!(c.hello().is_ok());

    // A second, sequential client is served too.
    drop(c);
    let mut c2 = h.client();
    assert!(c2.hello().is_ok());
}

#[test]
fn oversize_line_is_rejected_and_closed() {
    let h = Helper::start("big", my_uid());
    let mut c = h.client();
    let big = vec![b'x'; MAX_REQUEST_LINE];
    let r = c.send_raw(&big).unwrap();
    assert!(!r.ok);
    assert_eq!(r.error.as_deref(), Some("request too long"));
    // The helper closed this connection.
    assert!(c.hello().is_err());
    // And keeps serving new ones.
    assert!(h.client().hello().is_ok());
}

#[test]
fn wrong_uid_is_refused() {
    // Allow some other uid: our own connection must be closed without a reply.
    let other = my_uid() + 7919;
    let h = Helper::start("uid", other);
    let mut c = h.client(); // connect() itself succeeds; the helper closes it
    let e = c.hello().unwrap_err().to_string();
    assert!(e.contains("closed") || e.contains("reading") || e.contains("writing"), "{e}");
}

#[test]
fn connect_to_missing_socket_is_none() {
    assert!(HelperClient::connect_at("/tmp/vh-does-not-exist.sock").is_none());
}

#[test]
fn daemon_mode_refuses_without_root() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let st = Command::new(env!("CARGO_BIN_EXE_vigil-helper"))
        .args(["--allow-uid", "501"])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(77));
    let st = Command::new(env!("CARGO_BIN_EXE_vigil-helper"))
        .args(["--socket", "/tmp/x.sock", "--allow-uid", "501"])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(64), "--socket without --foreground is rejected");
}
