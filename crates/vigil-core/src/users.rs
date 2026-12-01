//! uid -> user name, cached.

use std::collections::HashMap;
use std::ffi::CStr;
use std::sync::Mutex;

static CACHE: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

pub fn user_name(uid: u32) -> String {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some(n) = map.get(&uid) {
        return n.clone();
    }
    let name = lookup(uid).unwrap_or_else(|| uid.to_string());
    map.insert(uid, name.clone());
    name
}

fn lookup(uid: u32) -> Option<String> {
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: buffers are valid for the call; result points into pwd/buf.
    let rc = unsafe { libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut result) };
    if rc != 0 || result.is_null() || pwd.pw_name.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(pwd.pw_name) }.to_string_lossy().into_owned())
}

/// The uid of the user running this process.
pub fn current_uid() -> u32 {
    unsafe { libc::getuid() }
}
