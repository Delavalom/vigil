//! Vigil's privileged helper: a root LaunchDaemon that reads usage counters
//! and sends signals for processes the app (running as the user) cannot touch.
//!
//! - [`HelperClient`] is what the app uses.
//! - [`install`] / [`uninstall`] / [`status`] manage the LaunchDaemon.
//! - [`server`] is the daemon side, used by the `vigil-helper` binary.
//! - [`protocol`] is the newline-delimited JSON wire format.

pub mod client;
pub mod install;
pub mod ports;
pub mod protocol;
pub mod server;

pub use client::HelperClient;
pub use install::{HelperStatus, install, install_script, status, uninstall, uninstall_script};
pub use protocol::HelloInfo;

pub const LABEL: &str = "com.delavalom.vigil.helper";
pub const SOCKET_PATH: &str = "/var/run/com.delavalom.vigil.helper.sock";
pub const BINARY_PATH: &str = "/Library/PrivilegedHelperTools/com.delavalom.vigil.helper";
pub const PLIST_PATH: &str = "/Library/LaunchDaemons/com.delavalom.vigil.helper.plist";
pub const LOG_PATH: &str = "/var/log/com.delavalom.vigil.helper.log";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
