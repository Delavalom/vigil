//! Installing, removing and checking the LaunchDaemon.
//!
//! Install and uninstall build one `/bin/sh` script and run it through
//! `osascript ... with administrator privileges`, so the person sees a single
//! password prompt. The script is passed to AppleScript as an argv item, not
//! spliced into AppleScript source, so only shell quoting matters. The only
//! caller-supplied value in the script is the source binary path, which is
//! single-quoted by [`shell_quote`]; the uid is a number and everything else
//! is a constant.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, bail};

use crate::{BINARY_PATH, LABEL, LOG_PATH, PLIST_PATH, SOCKET_PATH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperStatus {
    /// Installed and answering on the socket.
    Installed { version: String },
    /// The plist or binary is in place but nothing answers on the socket.
    InstalledNotRunning,
    NotInstalled,
}

pub fn status() -> HelperStatus {
    if let Some(mut c) = crate::HelperClient::connect()
        && let Ok(h) = c.hello()
    {
        return HelperStatus::Installed { version: h.version };
    }
    if Path::new(PLIST_PATH).exists() || Path::new(BINARY_PATH).exists() {
        HelperStatus::InstalledNotRunning
    } else {
        HelperStatus::NotInstalled
    }
}

/// POSIX single-quoting: `'` becomes `'\''`. Safe for any byte string
/// except NUL, which cannot appear in a path anyway.
pub fn shell_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// The LaunchDaemon property list. Only `uid` varies, and it is a number.
pub fn plist_xml(uid: u32) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{BINARY_PATH}</string>
		<string>--allow-uid</string>
		<string>{uid}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ThrottleInterval</key>
	<integer>10</integer>
	<key>StandardOutPath</key>
	<string>{LOG_PATH}</string>
	<key>StandardErrorPath</key>
	<string>{LOG_PATH}</string>
</dict>
</plist>
"#
    )
}

const PLIST_DELIM: &str = "VIGIL_HELPER_PLIST_EOF";

pub fn install_script(helper_binary: &Path, uid: u32) -> String {
    let src = shell_quote(&helper_binary.to_string_lossy());
    let plist = plist_xml(uid);
    format!(
        "set -e
/bin/launchctl bootout system/{LABEL} 2>/dev/null && /bin/sleep 1 || true
/bin/mkdir -p /Library/PrivilegedHelperTools
/bin/rm -f {BINARY_PATH}
/usr/bin/install -o root -g wheel -m 0755 {src} {BINARY_PATH}
/usr/bin/xattr -c {BINARY_PATH} 2>/dev/null || true
/bin/rm -f {PLIST_PATH}
/bin/cat > {PLIST_PATH} <<'{PLIST_DELIM}'
{plist}{PLIST_DELIM}
/usr/sbin/chown root:wheel {PLIST_PATH}
/bin/chmod 0644 {PLIST_PATH}
/usr/bin/plutil -lint -s {PLIST_PATH}
/bin/launchctl bootstrap system {PLIST_PATH}
"
    )
}

pub fn uninstall_script() -> String {
    format!(
        "/bin/launchctl bootout system/{LABEL} 2>/dev/null || true
/bin/rm -f {PLIST_PATH} {BINARY_PATH} {SOCKET_PATH}
"
    )
}

/// Runs `script` as root behind one macOS admin password prompt.
fn run_as_admin(script: &str) -> anyhow::Result<()> {
    let out = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg("on run argv")
        .arg("-e")
        .arg("do shell script (item 1 of argv) with administrator privileges")
        .arg("-e")
        .arg("end run")
        .arg("--")
        .arg(script)
        .output()
        .context("running osascript")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("-128") {
            bail!("cancelled");
        }
        bail!("admin script failed: {}", err.trim());
    }
    Ok(())
}

/// Copies `helper_binary` into place, writes the LaunchDaemon plist allowing
/// the current user, and bootstraps it. One admin prompt.
pub fn install(helper_binary: &Path) -> anyhow::Result<()> {
    if !helper_binary.is_absolute() {
        bail!("helper path must be absolute: {}", helper_binary.display());
    }
    let meta = std::fs::metadata(helper_binary)
        .with_context(|| format!("helper binary {}", helper_binary.display()))?;
    if !meta.is_file() {
        bail!("{} is not a file", helper_binary.display());
    }
    if helper_binary.to_str().is_none() {
        bail!("helper path is not UTF-8");
    }
    let uid = unsafe { libc::getuid() };
    run_as_admin(&install_script(helper_binary, uid))
}

/// Boots the daemon out and removes its binary, plist and socket. One admin prompt.
pub fn uninstall() -> anyhow::Result<()> {
    run_as_admin(&uninstall_script())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn sh_echo(quoted: &str) -> String {
        let out = Command::new("/bin/sh").arg("-c").arg(format!("printf %s {quoted}")).output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn quoting_round_trips_hostile_paths() {
        for p in [
            "/Users/me/vigil helper",
            "/tmp/it's",
            "/tmp/$(touch /tmp/pwned)",
            "/tmp/`id`",
            "/tmp/a\"b\\c",
            "/tmp/new\nline; rm -rf /",
            "/tmp/'; echo hi; '",
        ] {
            assert_eq!(sh_echo(&shell_quote(p)), p, "path {p:?}");
        }
    }

    #[test]
    fn install_script_is_valid_sh_and_quotes_the_path() {
        let p = Path::new("/tmp/x'; touch /tmp/pwned; '/vigil-helper");
        let s = install_script(p, 501);
        assert!(s.contains(&shell_quote(&p.to_string_lossy())));
        assert!(s.contains("<string>--allow-uid</string>\n\t\t<string>501</string>"));
        assert!(s.contains("/bin/launchctl bootstrap system /Library/LaunchDaemons/com.delavalom.vigil.helper.plist"));
        // Heredoc delimiter appears exactly twice (open + close) and the plist
        // body never contains it.
        assert_eq!(s.matches(PLIST_DELIM).count(), 2);
        for script in [s, uninstall_script()] {
            let st = Command::new("/bin/sh").arg("-n").arg("-c").arg(&script).status().unwrap();
            assert!(st.success(), "sh -n rejected:\n{script}");
        }
    }

    #[test]
    fn plist_lints() {
        let dir = std::env::temp_dir().join(format!("vigil-helper-plist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.plist");
        std::fs::write(&f, plist_xml(501)).unwrap();
        let out = Command::new("/usr/bin/plutil").arg("-lint").arg(&f).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        let json = Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-"])
            .arg(&f)
            .output()
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(v["Label"], LABEL);
        assert_eq!(v["ProgramArguments"][0], BINARY_PATH);
        assert_eq!(v["ProgramArguments"][2], "501");
        assert_eq!(v["RunAtLoad"], true);
        assert_eq!(v["KeepAlive"], true);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn heredoc_writes_the_exact_plist() {
        // Run only the plist-writing part of the install script, redirected
        // to a temp file, to prove the heredoc reproduces plist_xml byte for byte.
        let dir = std::env::temp_dir().join(format!("vigil-helper-heredoc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("out.plist");
        let script = install_script(Path::new("/bin/true"), 777);
        let start = script.find("/bin/cat > ").unwrap();
        let end = script.find(&format!("\n{PLIST_DELIM}\n")).unwrap() + PLIST_DELIM.len() + 2;
        let part = script[start..end].replace(PLIST_PATH, &shell_quote(&target.to_string_lossy()));
        let st = Command::new("/bin/sh").arg("-c").arg(&part).status().unwrap();
        assert!(st.success());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), plist_xml(777));
        std::fs::remove_dir_all(&dir).ok();
    }
}
