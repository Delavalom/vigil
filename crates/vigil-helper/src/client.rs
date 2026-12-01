//! The app's side of the helper socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use vigil_core::rusage::Usage;

use crate::SOCKET_PATH;
use crate::protocol::{HelloInfo, Request, Response};

/// How long `connect` waits for the socket.
pub const CONNECT_TIMEOUT: Duration = Duration::from_millis(200);
/// How long one request may take end to end.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// Largest response line the client reads (UsageAll is a few hundred KiB).
const MAX_RESPONSE_LINE: u64 = 64 * 1024 * 1024;

pub struct HelperClient {
    reader: BufReader<UnixStream>,
}

impl HelperClient {
    /// Connects to the installed helper. `None` when it is not installed, not
    /// running, or the socket is not served by root.
    pub fn connect() -> Option<Self> {
        let client = Self::connect_at(SOCKET_PATH)?;
        // /var/run is root-only, but check anyway that root answers.
        match crate::server::peer_uid(client.reader.get_ref()) {
            Ok(0) => Some(client),
            _ => None,
        }
    }

    /// Connects to a helper at any socket path (tests, foreground mode).
    pub fn connect_at(path: impl AsRef<Path>) -> Option<Self> {
        let path: PathBuf = path.as_ref().to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("vigil-helper-connect".into())
            .spawn(move || {
                let _ = tx.send(UnixStream::connect(path));
            })
            .ok()?;
        let stream = rx.recv_timeout(CONNECT_TIMEOUT).ok()?.ok()?;
        stream.set_read_timeout(Some(REQUEST_TIMEOUT)).ok()?;
        stream.set_write_timeout(Some(REQUEST_TIMEOUT)).ok()?;
        Some(HelperClient { reader: BufReader::new(stream) })
    }

    /// Sends one request and reads its reply. `ok: false` becomes an error.
    pub fn request(&mut self, req: &Request) -> anyhow::Result<Response> {
        let mut line = serde_json::to_vec(req)?;
        line.push(b'\n');
        self.reader.get_mut().write_all(&line).context("writing to helper")?;
        let resp = self.read_response()?;
        if !resp.ok {
            bail!("helper: {}", resp.error.as_deref().unwrap_or("unknown error"));
        }
        Ok(resp)
    }

    fn read_response(&mut self) -> anyhow::Result<Response> {
        let mut buf = Vec::new();
        let n = self.reader.by_ref().take(MAX_RESPONSE_LINE).read_until(b'\n', &mut buf).context("reading from helper")?;
        if n == 0 {
            bail!("helper closed the connection");
        }
        serde_json::from_slice(&buf).context("decoding helper reply")
    }

    pub fn hello(&mut self) -> anyhow::Result<HelloInfo> {
        let r = self.request(&Request::Hello)?;
        Ok(HelloInfo {
            version: r.version.ok_or_else(|| anyhow!("hello: no version"))?,
            euid: r.euid.ok_or_else(|| anyhow!("hello: no euid"))?,
            pid: r.pid.unwrap_or(0),
        })
    }

    pub fn usage_all(&mut self) -> anyhow::Result<Vec<Usage>> {
        Ok(self.request(&Request::UsageAll)?.usage.unwrap_or_default())
    }

    pub fn usage(&mut self, pids: &[i32]) -> anyhow::Result<Vec<Usage>> {
        Ok(self.request(&Request::Usage { pids: pids.to_vec() })?.usage.unwrap_or_default())
    }

    pub fn signal(&mut self, pid: i32, signal: i32) -> anyhow::Result<()> {
        self.request(&Request::Signal { pid, signal }).map(|_| ())
    }

    pub fn open_files(&mut self, pid: i32) -> anyhow::Result<Vec<String>> {
        Ok(self.request(&Request::OpenFiles { pid })?.files.unwrap_or_default())
    }

    /// Writes raw bytes (tests only need this to probe limits).
    #[doc(hidden)]
    pub fn send_raw(&mut self, bytes: &[u8]) -> anyhow::Result<Response> {
        self.reader.get_mut().write_all(bytes)?;
        self.read_response()
    }
}
