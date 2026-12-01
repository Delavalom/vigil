//! Fallback backend: one-shot `/usr/bin/nettop -P -L 1` per sample, parsed from CSV.
//!
//! nettop's per-process numbers only cover the sockets alive at that instant, so they can drop
//! when a connection closes. Per pid we keep a `base` that absorbs any drop, which makes the
//! reported totals cumulative (traffic of a socket that opened and closed between two samples
//! is not seen).

use std::collections::HashMap;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::NetCounters;

const NETTOP: &str = "/usr/bin/nettop";

#[derive(Default)]
struct PidAcc {
    base: NetCounters,
    last_raw: NetCounters,
}

pub(crate) struct Nettop {
    acc: HashMap<i32, PidAcc>,
}

impl Nettop {
    pub(crate) fn new() -> Result<Self> {
        let mut me = Self {
            acc: HashMap::new(),
        };
        let rows = run().context("running nettop")?;
        me.absorb(rows);
        Ok(me)
    }

    pub(crate) fn sample(&mut self) -> HashMap<i32, NetCounters> {
        match run() {
            Ok(rows) => self.absorb(rows),
            Err(e) => log::warn!("nettop sample failed: {e:#}"),
        }
        self.acc
            .iter()
            .map(|(pid, a)| (*pid, crate::add(a.base, a.last_raw)))
            .collect()
    }

    fn absorb(&mut self, rows: HashMap<i32, NetCounters>) {
        for (pid, raw) in &rows {
            let a = self.acc.entry(*pid).or_default();
            // A field going down means sockets closed: keep what they had counted.
            let fold = |base: &mut u64, last: u64, now: u64| {
                if now < last {
                    *base += last - now;
                }
            };
            fold(&mut a.base.rx_bytes, a.last_raw.rx_bytes, raw.rx_bytes);
            fold(&mut a.base.tx_bytes, a.last_raw.tx_bytes, raw.tx_bytes);
            fold(
                &mut a.base.rx_packets,
                a.last_raw.rx_packets,
                raw.rx_packets,
            );
            fold(
                &mut a.base.tx_packets,
                a.last_raw.tx_packets,
                raw.tx_packets,
            );
            a.last_raw = *raw;
        }
        self.acc.retain(|pid, a| {
            if rows.contains_key(pid) {
                return true;
            }
            // No sockets right now: everything seen so far is history.
            a.base = crate::add(a.base, a.last_raw);
            a.last_raw = NetCounters::default();
            crate::pid_alive(*pid)
        });
    }
}

fn run() -> Result<HashMap<i32, NetCounters>> {
    let out = Command::new(NETTOP)
        .args([
            "-P",
            "-L",
            "1",
            "-n",
            "-x",
            "-J",
            "bytes_in,bytes_out,packets_in,packets_out",
        ])
        .output()?;
    if !out.status.success() {
        bail!("nettop exited with {}", out.status);
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// Parses `nettop -P -L 1 -J ...` CSV. The header names the numeric columns (their order is
/// nettop's, not ours); the first column is `name.pid`, and the name may contain commas or dots.
pub(crate) fn parse(csv: &str) -> Result<HashMap<i32, NetCounters>> {
    let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().context("nettop: empty output")?;
    let cols: Vec<&str> = header.trim_end_matches(',').split(',').skip(1).collect();
    let idx = |name: &str| cols.iter().position(|c| c.trim() == name);
    let (Some(ib), Some(ob), Some(ip), Some(op)) = (
        idx("bytes_in"),
        idx("bytes_out"),
        idx("packets_in"),
        idx("packets_out"),
    ) else {
        bail!("nettop: unexpected header {header:?}");
    };
    let n = cols.len();
    let mut map: HashMap<i32, NetCounters> = HashMap::new();
    for line in lines {
        let fields: Vec<&str> = line.trim_end_matches(',').split(',').collect();
        if fields.len() < n + 1 {
            continue;
        }
        let (name_parts, nums) = fields.split_at(fields.len() - n);
        let name = name_parts.join(",");
        let Some(pid) = name
            .rsplit_once('.')
            .and_then(|(_, p)| p.trim().parse::<i32>().ok())
        else {
            continue;
        };
        let num = |i: usize| nums[i].trim().parse::<u64>().unwrap_or(0);
        let c = NetCounters {
            rx_bytes: num(ib),
            tx_bytes: num(ob),
            rx_packets: num(ip),
            tx_packets: num(op),
        };
        // The same pid can appear twice if nettop prints duplicate rows; sum them.
        let e = map.entry(pid).or_default();
        *e = crate::add(*e, c);
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_header_order_and_odd_names() {
        let csv = ",packets_in,bytes_in,packets_out,bytes_out,\n\
                   configd.349,0,0,308,16016,\n\
                   Google Chrome H.853,315602,77735282,7063,1418896,\n\
                   weird,name.v2.42,1,2,3,4,\n\
                   nopid,1,2,3,4,\n";
        let m = parse(csv).unwrap();
        assert_eq!(
            m[&349],
            NetCounters {
                rx_bytes: 0,
                tx_bytes: 16016,
                rx_packets: 0,
                tx_packets: 308
            }
        );
        assert_eq!(m[&853].rx_bytes, 77735282);
        assert_eq!(m[&853].rx_packets, 315602);
        assert_eq!(
            m[&42],
            NetCounters {
                rx_bytes: 2,
                tx_bytes: 4,
                rx_packets: 1,
                tx_packets: 3
            }
        );
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn totals_survive_closed_sockets() {
        let pid = std::process::id() as i32;
        let mut n = Nettop {
            acc: HashMap::new(),
        };
        let c = |b| NetCounters {
            rx_bytes: b,
            tx_bytes: b,
            rx_packets: 1,
            tx_packets: 1,
        };
        n.absorb(HashMap::from([(pid, c(100))]));
        let total = |n: &Nettop| n.acc[&pid].base.rx_bytes + n.acc[&pid].last_raw.rx_bytes;
        // A socket with 100 closed and a new one has 30: the drop is absorbed, so the total
        // stays at 100 (a lower bound; the true 130 is not visible to a snapshot tool).
        n.absorb(HashMap::from([(pid, c(30))]));
        assert_eq!(total(&n), 100);
        n.absorb(HashMap::from([(pid, c(50))]));
        assert_eq!(total(&n), 120);
        n.absorb(HashMap::new()); // all sockets closed
        assert_eq!(n.acc[&pid].base.rx_bytes, 120);
        n.absorb(HashMap::from([(pid, c(5))]));
        assert_eq!(total(&n), 125);
    }
}
