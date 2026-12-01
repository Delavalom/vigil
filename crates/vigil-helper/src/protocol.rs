//! Wire format between the app and the helper: one JSON object per line in
//! each direction. The client sends a [`Request`], the helper answers with
//! exactly one [`Response`] line.

use serde::{Deserialize, Serialize};
use vigil_core::rusage::Usage;

/// Longest request line the helper accepts, newline included.
pub const MAX_REQUEST_LINE: usize = 64 * 1024;

/// Most pids accepted in one `Usage { pids }` request.
pub const MAX_PIDS_PER_REQUEST: usize = 8192;

/// Signals the helper will send on the client's behalf.
pub const ALLOWED_SIGNALS: [i32; 7] = [
    libc::SIGTERM,
    libc::SIGKILL,
    libc::SIGHUP,
    libc::SIGSTOP,
    libc::SIGCONT,
    libc::SIGINT,
    libc::SIGQUIT,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Request {
    Hello,
    UsageAll,
    Usage { pids: Vec<i32> },
    Signal { pid: i32, signal: i32 },
    OpenFiles { pid: i32 },
}

/// One reply line. `ok` is always present; on failure only `error` is set,
/// on success the field matching the request is set.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub euid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Vec<Usage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
}

impl Response {
    pub fn ok() -> Self {
        Response { ok: true, ..Default::default() }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Response { ok: false, error: Some(msg.into()), ..Default::default() }
    }
}

/// Answer to `Hello`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelloInfo {
    pub version: String,
    /// Effective uid of the helper: 0 when installed as a LaunchDaemon.
    pub euid: u32,
    /// The helper's own pid.
    pub pid: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_wire_shape() {
        let s = serde_json::to_string(&Request::Signal { pid: 42, signal: 15 }).unwrap();
        assert_eq!(s, r#"{"op":"Signal","pid":42,"signal":15}"#);
        let r: Request = serde_json::from_str(r#"{"op":"Hello"}"#).unwrap();
        assert_eq!(r, Request::Hello);
        let r: Request = serde_json::from_str(r#"{"op":"Usage","pids":[1,2]}"#).unwrap();
        assert_eq!(r, Request::Usage { pids: vec![1, 2] });
        assert!(serde_json::from_str::<Request>(r#"{"op":"Exec","cmd":"sh"}"#).is_err());
        assert!(serde_json::from_str::<Request>(r#"{"op":"Signal","pid":2,"signal":15,"x":1}"#).is_err());
    }

    #[test]
    fn response_wire_shape() {
        let s = serde_json::to_string(&Response::err("nope")).unwrap();
        assert_eq!(s, r#"{"ok":false,"error":"nope"}"#);
        assert_eq!(serde_json::to_string(&Response::ok()).unwrap(), r#"{"ok":true}"#);
    }
}
