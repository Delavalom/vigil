//! Backend over the private `NetworkStatistics.framework` (the one `nettop` uses).
//!
//! Everything is resolved at runtime with `dlopen`/`dlsym`, so a missing framework or symbol
//! is an `Err` (and the caller falls back to `nettop`) rather than a link failure.
//!
//! The framework delivers everything through blocks on a serial dispatch queue that we own.
//! Every call into the manager is made on that queue (`dispatch_sync_f`), and query completion
//! is awaited on a `Condvar` with a timeout, so `sample` never blocks forever.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use block2::RcBlock;
use core_foundation_sys::base::{CFGetTypeID, CFTypeRef};
use core_foundation_sys::dictionary::{CFDictionaryGetValue, CFDictionaryRef};
use core_foundation_sys::number::{
    CFNumberGetTypeID, CFNumberGetValue, CFNumberRef, kCFNumberSInt64Type,
};
use core_foundation_sys::string::CFStringRef;

use crate::NetCounters;

const FRAMEWORK: &CStr =
    c"/System/Library/PrivateFrameworks/NetworkStatistics.framework/NetworkStatistics";
const QUERY_TIMEOUT: Duration = Duration::from_millis(1000);

type Mgr = *mut c_void;
type Src = *mut c_void;
type BlockPtr = *const c_void;

#[allow(non_camel_case_types)]
type dispatch_queue_t = *mut c_void;

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: *mut c_void) -> dispatch_queue_t;
    fn dispatch_sync_f(
        queue: dispatch_queue_t,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
    fn dispatch_release(object: *mut c_void);
}

/// Resolved framework entry points and dictionary keys.
#[derive(Clone, Copy)]
struct Syms {
    create: unsafe extern "C" fn(*const c_void, dispatch_queue_t, BlockPtr) -> Mgr,
    add_all_tcp: unsafe extern "C" fn(Mgr, u64, u64) -> i32,
    add_all_udp: unsafe extern "C" fn(Mgr, u64, u64) -> i32,
    set_description_block: unsafe extern "C" fn(Src, BlockPtr),
    set_counts_block: unsafe extern "C" fn(Src, BlockPtr),
    set_removed_block: unsafe extern "C" fn(Src, BlockPtr),
    query_all_sources: unsafe extern "C" fn(Mgr, BlockPtr),
    query_all_descriptions: unsafe extern "C" fn(Mgr, BlockPtr),
    destroy: unsafe extern "C" fn(Mgr),
    key_pid: CFStringRef,
    key_rx_bytes: CFStringRef,
    key_tx_bytes: CFStringRef,
    key_rx_packets: CFStringRef,
    key_tx_packets: CFStringRef,
}

unsafe fn sym(handle: *mut c_void, name: &CStr) -> Result<*mut c_void> {
    let p = unsafe { libc::dlsym(handle, name.as_ptr()) };
    if p.is_null() {
        bail!(
            "NetworkStatistics: missing symbol {}",
            name.to_string_lossy()
        );
    }
    Ok(p)
}

/// A function symbol as the fn-pointer type `F` (which must be a C fn pointer).
unsafe fn func<F: Copy>(handle: *mut c_void, name: &CStr) -> Result<F> {
    const { assert!(size_of::<F>() == size_of::<*mut c_void>()) };
    let p = unsafe { sym(handle, name)? };
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, F>(&p) })
}

/// Exported `CFStringRef` constants: dlsym gives the address of the variable.
unsafe fn key(handle: *mut c_void, name: &CStr) -> Result<CFStringRef> {
    let p = unsafe { sym(handle, name)? } as *const CFStringRef;
    let s = unsafe { *p };
    if s.is_null() {
        bail!("NetworkStatistics: null key {}", name.to_string_lossy());
    }
    Ok(s)
}

impl Syms {
    fn load() -> Result<Self> {
        // The handle is intentionally never closed: blocks may outlive any one monitor.
        let h = unsafe { libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if h.is_null() {
            bail!("cannot dlopen NetworkStatistics.framework");
        }
        // SAFETY: the field types match the framework's C ABI (same calls nettop makes).
        unsafe {
            Ok(Self {
                create: func(h, c"NStatManagerCreate")?,
                add_all_tcp: func(h, c"NStatManagerAddAllTCPWithFilter")?,
                add_all_udp: func(h, c"NStatManagerAddAllUDPWithFilter")?,
                set_description_block: func(h, c"NStatSourceSetDescriptionBlock")?,
                set_counts_block: func(h, c"NStatSourceSetCountsBlock")?,
                set_removed_block: func(h, c"NStatSourceSetRemovedBlock")?,
                query_all_sources: func(h, c"NStatManagerQueryAllSources")?,
                query_all_descriptions: func(h, c"NStatManagerQueryAllSourcesDescriptions")?,
                destroy: func(h, c"NStatManagerDestroy")?,
                key_pid: key(h, c"kNStatSrcKeyPID")?,
                key_rx_bytes: key(h, c"kNStatSrcKeyRxBytes")?,
                key_tx_bytes: key(h, c"kNStatSrcKeyTxBytes")?,
                key_rx_packets: key(h, c"kNStatSrcKeyRxPackets")?,
                key_tx_packets: key(h, c"kNStatSrcKeyTxPackets")?,
            })
        }
    }

    fn number(&self, dict: CFDictionaryRef, key: CFStringRef) -> Option<i64> {
        if dict.is_null() {
            return None;
        }
        unsafe {
            let v = CFDictionaryGetValue(dict, key as *const c_void) as CFTypeRef;
            if v.is_null() || CFGetTypeID(v) != CFNumberGetTypeID() {
                return None;
            }
            let mut out: i64 = 0;
            CFNumberGetValue(
                v as CFNumberRef,
                kCFNumberSInt64Type,
                &mut out as *mut i64 as *mut c_void,
            )
            .then_some(out)
        }
    }

    /// Counts present in `dict`, or `None` if it carries no byte counters.
    fn counts(&self, dict: CFDictionaryRef) -> Option<NetCounters> {
        let rx = self.number(dict, self.key_rx_bytes)?;
        let get = |k| self.number(dict, k).unwrap_or(0).max(0) as u64;
        Some(NetCounters {
            rx_bytes: rx.max(0) as u64,
            tx_bytes: get(self.key_tx_bytes),
            rx_packets: get(self.key_rx_packets),
            tx_packets: get(self.key_tx_packets),
        })
    }
}

#[derive(Default)]
struct SrcState {
    pid: Option<i32>,
    counts: NetCounters,
}

#[derive(Default)]
struct Shared {
    /// Live sources keyed by their `NStatSourceRef` address.
    sources: HashMap<usize, SrcState>,
    /// Final counts of sources that have been removed (closed sockets), per pid.
    closed: HashMap<i32, NetCounters>,
}

fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) struct NStat {
    syms: Syms,
    queue: dispatch_queue_t,
    mgr: Mgr,
    shared: Arc<Mutex<Shared>>,
}

// SAFETY: the manager and queue are only touched through `dispatch_sync_f` onto our serial
// queue; shared state is behind a Mutex.
unsafe impl Send for NStat {}

unsafe extern "C" fn trampoline<F: FnOnce()>(ctx: *mut c_void) {
    let slot = unsafe { &mut *(ctx as *mut Option<F>) };
    if let Some(f) = slot.take() {
        f();
    }
}

fn on_queue<F: FnOnce()>(queue: dispatch_queue_t, f: F) {
    let mut slot = Some(f);
    unsafe {
        dispatch_sync_f(
            queue,
            &mut slot as *mut Option<F> as *mut c_void,
            trampoline::<F>,
        )
    };
}

impl NStat {
    pub(crate) fn new() -> Result<Self> {
        let syms = Syms::load()?;
        let queue =
            unsafe { dispatch_queue_create(c"vigil.netstat".as_ptr(), std::ptr::null_mut()) };
        if queue.is_null() {
            bail!("dispatch_queue_create failed");
        }
        let shared = Arc::new(Mutex::new(Shared::default()));

        let sh = shared.clone();
        let on_source = RcBlock::new(move |src: *mut c_void, _unknown: *mut c_void| {
            if src.is_null() {
                return;
            }
            let id = src as usize;
            lock(&sh).sources.entry(id).or_default();

            let sh_d = sh.clone();
            let desc = RcBlock::new(move |dict: *const c_void| {
                let dict = dict as CFDictionaryRef;
                let pid = syms.number(dict, syms.key_pid);
                let counts = syms.counts(dict);
                let mut g = lock(&sh_d);
                if let Some(s) = g.sources.get_mut(&id) {
                    if let Some(pid) = pid {
                        s.pid = Some(pid as i32);
                    }
                    if let Some(c) = counts {
                        s.counts = c;
                    }
                }
            });
            let sh_c = sh.clone();
            let counts = RcBlock::new(move |dict: *const c_void| {
                let Some(c) = syms.counts(dict as CFDictionaryRef) else {
                    return;
                };
                let mut g = lock(&sh_c);
                if let Some(s) = g.sources.get_mut(&id) {
                    s.counts = c;
                }
            });
            let sh_r = sh.clone();
            let removed = RcBlock::new(move || {
                let mut g = lock(&sh_r);
                if let Some(s) = g.sources.remove(&id)
                    && let Some(pid) = s.pid
                {
                    let acc = g.closed.entry(pid).or_default();
                    *acc = crate::add(*acc, s.counts);
                }
            });
            // The framework Block_copy()s the blocks it keeps.
            unsafe {
                (syms.set_description_block)(src, &*desc as *const _ as BlockPtr);
                (syms.set_counts_block)(src, &*counts as *const _ as BlockPtr);
                (syms.set_removed_block)(src, &*removed as *const _ as BlockPtr);
            }
        });

        let mut mgr: Mgr = std::ptr::null_mut();
        on_queue(queue, || unsafe {
            mgr = (syms.create)(std::ptr::null(), queue, &*on_source as *const _ as BlockPtr);
            if !mgr.is_null() {
                (syms.add_all_tcp)(mgr, 0, 0);
                (syms.add_all_udp)(mgr, 0, 0);
            }
        });
        if mgr.is_null() {
            unsafe { dispatch_release(queue) };
            bail!("NStatManagerCreate returned NULL");
        }
        let mut me = Self {
            syms,
            queue,
            mgr,
            shared,
        };

        // Prove the framework answers this (unentitled) process: a query must complete.
        me.refresh().context("initial NetworkStatistics query")?;
        log::debug!("nstat: {} sources at start", lock(&me.shared).sources.len());
        Ok(me)
    }

    /// Runs one manager query on the queue and waits (bounded) for its completion block.
    fn query(&self, f: unsafe extern "C" fn(Mgr, BlockPtr)) -> bool {
        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let d2 = done.clone();
        let block = RcBlock::new(move || {
            let (m, cv) = &*d2;
            *m.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cv.notify_all();
        });
        let mgr = self.mgr;
        on_queue(self.queue, || unsafe {
            f(mgr, &*block as *const _ as BlockPtr)
        });
        let (m, cv) = &*done;
        let g = m.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = cv
            .wait_timeout_while(g, QUERY_TIMEOUT, |finished| !*finished)
            .unwrap_or_else(|e| e.into_inner());
        *g
    }

    fn refresh(&mut self) -> Result<()> {
        let d = self.query(self.syms.query_all_descriptions);
        let c = self.query(self.syms.query_all_sources);
        if !d && !c {
            bail!("NetworkStatistics queries timed out");
        }
        Ok(())
    }

    /// Cumulative per-pid counters: closed sockets plus current counts of live ones.
    pub(crate) fn sample(&mut self) -> HashMap<i32, NetCounters> {
        if let Err(e) = self.refresh() {
            log::warn!("{e:#}");
        }
        let mut g = lock(&self.shared);
        log::debug!(
            "nstat: {} live sources, {} with pid",
            g.sources.len(),
            g.sources.values().filter(|s| s.pid.is_some()).count()
        );
        let mut out = g.closed.clone();
        let mut live_pids = std::collections::HashSet::new();
        for s in g.sources.values() {
            if let Some(pid) = s.pid {
                live_pids.insert(pid);
                let e = out.entry(pid).or_default();
                *e = crate::add(*e, s.counts);
            }
        }
        // Forget accumulators of processes that are gone.
        g.closed
            .retain(|pid, _| live_pids.contains(pid) || crate::pid_alive(*pid));
        out.retain(|pid, _| live_pids.contains(pid) || crate::pid_alive(*pid));
        out
    }
}

impl Drop for NStat {
    fn drop(&mut self) {
        let (mgr, destroy) = (self.mgr, self.syms.destroy);
        on_queue(self.queue, || unsafe { destroy(mgr) });
        // Pending work items retain the queue, so releasing our reference is safe.
        unsafe { dispatch_release(self.queue) };
    }
}
