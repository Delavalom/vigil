//! `vigil-helper`: the privileged helper daemon.
//!
//! As a LaunchDaemon (root):  vigil-helper --allow-uid <uid>
//! For tests (any user):      vigil-helper --foreground --socket <path> --allow-uid <uid>
//!
//! Logs go to stderr; the LaunchDaemon plist sends stderr to
//! /var/log/com.delavalom.vigil.helper.log.

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, bail};
use log::{LevelFilter, Log, Metadata, Record};
use vigil_helper::server::{self, Config};

struct StderrLog {
    level: LevelFilter,
}

impl Log for StderrLog {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= self.level
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut err = std::io::stderr().lock();
        let _ = writeln!(err, "{} {} {}", timestamp(secs as libc::time_t), r.level(), r.args());
    }

    fn flush(&self) {}
}

fn timestamp(t: libc::time_t) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes into tm.
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return t.to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

struct Args {
    foreground: bool,
    socket: PathBuf,
    allow_uid: u32,
    verbose: bool,
}

fn parse_args() -> anyhow::Result<Option<Args>> {
    let mut foreground = false;
    let mut verbose = false;
    let mut socket: Option<PathBuf> = None;
    let mut allow_uid: Option<u32> = None;
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--foreground") => foreground = true,
            Some("--verbose") => verbose = true,
            Some("--socket") => socket = Some(it.next().context("--socket needs a path")?.into()),
            Some("--allow-uid") => {
                let v = it.next().context("--allow-uid needs a number")?;
                let v = v.to_str().context("--allow-uid: not UTF-8")?;
                allow_uid = Some(v.parse().with_context(|| format!("--allow-uid: bad uid {v:?}"))?);
            }
            Some("--version") => {
                println!("vigil-helper {}", vigil_helper::VERSION);
                return Ok(None);
            }
            _ => bail!(
                "unknown argument {a:?}\nusage: vigil-helper [--foreground] [--socket <path>] --allow-uid <uid> [--verbose]"
            ),
        }
    }
    let allow_uid = allow_uid.context("--allow-uid <uid> is required")?;
    if !foreground && socket.is_some() {
        bail!("--socket is only allowed with --foreground");
    }
    Ok(Some(Args {
        foreground,
        socket: socket.unwrap_or_else(|| vigil_helper::SOCKET_PATH.into()),
        allow_uid,
        verbose,
    }))
}

fn main() {
    let args = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => return,
        Err(e) => {
            eprintln!("vigil-helper: {e:#}");
            std::process::exit(64);
        }
    };
    let level = if args.verbose { LevelFilter::Debug } else { LevelFilter::Info };
    let _ = log::set_logger(Box::leak(Box::new(StderrLog { level })));
    log::set_max_level(level);

    if !args.foreground && unsafe { libc::geteuid() } != 0 {
        log::error!("must run as root (or pass --foreground --socket <path> for testing)");
        std::process::exit(77);
    }
    if let Err(e) = server::run(Config { socket: args.socket, allow_uid: args.allow_uid }) {
        log::error!("{e:#}");
        std::process::exit(1);
    }
}
