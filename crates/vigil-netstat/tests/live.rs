//! Live tests against this Mac's real network stack. They need outbound network access.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

use vigil_netstat::{Backend, NetCounters, NetMonitor};

/// Plain HTTP GET so the response bytes are real payload received by this process.
fn http_get() -> TcpStream {
    let mut s = TcpStream::connect_timeout(&"1.1.1.1:80".parse().unwrap(), Duration::from_secs(5))
        .expect("connect 1.1.1.1:80");
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(b"GET / HTTP/1.1\r\nHost: one.one.one.one\r\nConnection: keep-alive\r\n\r\n")
        .unwrap();
    let mut buf = [0u8; 4096];
    let n = s.read(&mut buf).expect("read response");
    assert!(n > 0, "empty HTTP response");
    s
}

fn monitors() -> Vec<(&'static str, NetMonitor)> {
    let mut pure = NetMonitor::with_backend(Backend::NetworkStatistics).expect("NetworkStatistics");
    pure.set_nettop_supplement(false);
    let merged = NetMonitor::with_backend(Backend::NetworkStatistics).expect("NetworkStatistics");
    let nettop = NetMonitor::with_backend(Backend::Nettop).expect("nettop");
    assert_eq!(pure.backend(), Backend::NetworkStatistics);
    assert_eq!(nettop.backend(), Backend::Nettop);
    vec![
        ("nstat-only", pure),
        ("nstat+nettop", merged),
        ("nettop", nettop),
    ]
}

fn assert_monotonic(label: &str, a: &HashMap<i32, NetCounters>, b: &HashMap<i32, NetCounters>) {
    for (pid, old) in a {
        if let Some(new) = b.get(pid) {
            assert!(
                new.rx_bytes >= old.rx_bytes
                    && new.tx_bytes >= old.tx_bytes
                    && new.rx_packets >= old.rx_packets
                    && new.tx_packets >= old.tx_packets,
                "{label}: pid {pid} went down: {old:?} -> {new:?}"
            );
        }
    }
}

#[test]
fn own_traffic_is_counted_and_never_decreases() {
    let me = std::process::id() as i32;
    for (label, mut mon) in monitors() {
        let _ = mon.sample();
        let stream = http_get();
        let s1 = mon.sample();
        let c1 = s1.get(&me).copied().unwrap_or_default();
        assert!(c1.rx_bytes > 0, "{label}: no rx bytes for own pid: {c1:?}");
        assert!(
            c1.tx_bytes > 0 && c1.rx_packets > 0 && c1.tx_packets > 0,
            "{label}: {c1:?}"
        );

        // Close the socket: the closed connection must stay in the total.
        drop(stream);
        std::thread::sleep(Duration::from_millis(300));
        let s2 = mon.sample();
        assert_monotonic(label, &s1, &s2);
        let c2 = s2.get(&me).copied().unwrap_or_default();
        assert!(
            c2.rx_bytes >= c1.rx_bytes,
            "{label}: own total dropped {c1:?} -> {c2:?}"
        );

        // More traffic later adds on top.
        let stream = http_get();
        let s3 = mon.sample();
        assert_monotonic(label, &s2, &s3);
        let c3 = s3.get(&me).copied().unwrap_or_default();
        assert!(
            c3.rx_bytes > c2.rx_bytes,
            "{label}: second request not added {c2:?} -> {c3:?}"
        );
        drop(stream);
        eprintln!("{label}: {c1:?} / {c2:?} / {c3:?}");
    }
}

#[test]
fn child_process_traffic_is_attributed_to_its_pid() {
    for (label, mut mon) in monitors() {
        let _ = mon.sample();
        // Slow download so the child is still alive when we sample.
        let mut child = Command::new("/usr/bin/curl")
            .args([
                "-s",
                "-o",
                "/dev/null",
                "--limit-rate",
                "300k",
                "--max-time",
                "5",
            ])
            .arg("https://speed.cloudflare.com/__down?bytes=50000000")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn curl");
        let pid = child.id() as i32;
        std::thread::sleep(Duration::from_millis(2000));
        let s1 = mon.sample();
        std::thread::sleep(Duration::from_millis(1000));
        let s2 = mon.sample();
        let _ = child.kill();
        let _ = child.wait();
        assert_monotonic(label, &s1, &s2);
        let c1 = s1.get(&pid).copied().unwrap_or_default();
        let c2 = s2.get(&pid).copied().unwrap_or_default();
        eprintln!("{label}: curl pid {pid}: {c1:?} -> {c2:?}");
        assert!(c1.rx_bytes > 10_000, "{label}: curl rx too small: {c1:?}");
        assert!(
            c2.rx_bytes > c1.rx_bytes,
            "{label}: curl rx did not grow: {c1:?} -> {c2:?}"
        );
    }
}

#[test]
fn new_prefers_network_statistics_and_samples_are_cheap() {
    let mut mon = NetMonitor::new().unwrap();
    assert_eq!(mon.backend(), Backend::NetworkStatistics);
    let t = std::time::Instant::now();
    for _ in 0..5 {
        let m = mon.sample();
        assert!(!m.is_empty());
    }
    let per = t.elapsed() / 5;
    eprintln!("sample() cost: {per:?}");
    assert!(per < Duration::from_millis(500), "sample too slow: {per:?}");
}

#[test]
fn monitors_can_be_created_and_dropped_repeatedly() {
    for _ in 0..20 {
        let mut m = NetMonitor::with_backend(Backend::NetworkStatistics).unwrap();
        m.set_nettop_supplement(false);
        let _ = m.sample();
    }
}
