//! AppleSMC reader (no root needed for reads).
//!
//! Struct layout and selector follow the classic smcFanControl / macmon
//! (github.com/vladkens/macmon, MIT) `SMCKeyData_t`.

use std::collections::HashMap;
use std::mem::size_of;

use crate::iokit::{self, IOConnectCallStructMethod, IOServiceClose, IOServiceOpen};

const KERNEL_INDEX_SMC: u32 = 2;
const CMD_READ_BYTES: u8 = 5;
const CMD_READ_INDEX: u8 = 8;
const CMD_READ_KEYINFO: u8 = 9;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Vers {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct PLimit {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    mem: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub(crate) struct KeyInfo {
    data_size: u32,
    data_type: u32,
    attributes: u8,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct KeyData {
    key: u32,
    vers: Vers,
    p_limit: PLimit,
    key_info: KeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

const _: () = assert!(size_of::<KeyData>() == 80);

pub(crate) struct Smc {
    conn: u32,
    infos: HashMap<u32, KeyInfo>,
}

fn fourcc(key: &str) -> Option<u32> {
    let b = key.as_bytes();
    (b.len() == 4).then(|| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn fourcc_str(v: u32) -> String {
    String::from_utf8_lossy(&v.to_be_bytes()).into_owned()
}

impl Smc {
    pub fn open() -> Option<Self> {
        let svcs = iokit::services("AppleSMC");
        // Apple silicon exposes several AppleSMC services; the keys endpoint answers reads.
        let ordered = svcs
            .iter()
            .filter(|s| s.name() == "AppleSMCKeysEndpoint")
            .chain(svcs.iter().filter(|s| s.name() != "AppleSMCKeysEndpoint"));
        for svc in ordered {
            let mut conn = 0u32;
            #[allow(deprecated)]
            // SAFETY: valid service, current task port; conn receives a connection handle.
            let rc = unsafe { IOServiceOpen(svc.0, libc::mach_task_self(), 0, &mut conn) };
            if rc == 0 && conn != 0 {
                let mut smc = Self {
                    conn,
                    infos: HashMap::new(),
                };
                if smc.key_count().is_some() {
                    return Some(smc);
                }
            }
        }
        None
    }

    fn call(&self, input: &KeyData) -> Option<KeyData> {
        let mut out = KeyData::default();
        let mut out_len = size_of::<KeyData>();
        // SAFETY: both buffers are KeyData-sized, repr(C), matching the kernel struct.
        let rc = unsafe {
            IOConnectCallStructMethod(
                self.conn,
                KERNEL_INDEX_SMC,
                input as *const KeyData as _,
                size_of::<KeyData>(),
                &mut out as *mut KeyData as _,
                &mut out_len,
            )
        };
        (rc == 0 && out.result == 0).then_some(out)
    }

    fn info(&mut self, key: u32) -> Option<KeyInfo> {
        if let Some(i) = self.infos.get(&key) {
            return Some(*i);
        }
        let out = self.call(&KeyData {
            key,
            data8: CMD_READ_KEYINFO,
            ..Default::default()
        })?;
        self.infos.insert(key, out.key_info);
        Some(out.key_info)
    }

    /// Raw bytes and FourCC type of `key`.
    pub fn read(&mut self, key: &str) -> Option<(String, Vec<u8>)> {
        let k = fourcc(key)?;
        let info = self.info(k)?;
        let size = (info.data_size as usize).min(32);
        let out = self.call(&KeyData {
            key: k,
            key_info: info,
            data8: CMD_READ_BYTES,
            ..Default::default()
        })?;
        Some((fourcc_str(info.data_type), out.bytes[..size].to_vec()))
    }

    /// Numeric value of `key` decoded from its SMC type.
    pub fn read_f64(&mut self, key: &str) -> Option<f64> {
        let (ty, b) = self.read(key)?;
        decode(&ty, &b)
    }

    pub fn key_count(&mut self) -> Option<u32> {
        let (_, b) = self.read("#KEY")?;
        (b.len() >= 4).then(|| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn key_at(&self, index: u32) -> Option<String> {
        let out = self.call(&KeyData {
            data8: CMD_READ_INDEX,
            data32: index,
            ..Default::default()
        })?;
        Some(fourcc_str(out.key))
    }

    /// Name and type of every key `keep` accepts (slow: one call per key; do once).
    pub fn keys(&mut self, keep: impl Fn(&str) -> bool) -> Vec<(String, String)> {
        let n = self.key_count().unwrap_or(0);
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let Some(name) = self.key_at(i) else { continue };
            if !keep(&name) {
                continue;
            }
            let Some(k) = fourcc(&name) else { continue };
            let Some(info) = self.info(k) else { continue };
            out.push((name, fourcc_str(info.data_type)));
        }
        out
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        // SAFETY: we own this connection.
        unsafe { IOServiceClose(self.conn) };
    }
}

pub(crate) fn decode(ty: &str, b: &[u8]) -> Option<f64> {
    let v = match (ty, b.len()) {
        ("flt ", 4) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        ("fpe2", 2) => u16::from_be_bytes([b[0], b[1]]) as f64 / 4.0,
        ("sp78", 2) => i16::from_be_bytes([b[0], b[1]]) as f64 / 256.0,
        ("ui8 ", 1) => b[0] as f64,
        ("ui16", 2) => u16::from_be_bytes([b[0], b[1]]) as f64,
        ("ui32", 4) => u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64,
        _ => return None,
    };
    v.is_finite().then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_types() {
        assert_eq!(decode("flt ", &42.5f32.to_le_bytes()), Some(42.5));
        assert_eq!(decode("fpe2", &[0x17, 0x70]), Some(1500.0));
        assert_eq!(decode("sp78", &[0x2d, 0x80]), Some(45.5));
        assert_eq!(decode("ui8 ", &[2]), Some(2.0));
        assert_eq!(decode("flag", &[1]), None);
    }
}
