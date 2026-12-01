//! Apple silicon sensors without root: CPU/GPU/ANE/DRAM power and GPU residency
//! (IOReport), temperatures (IOHID + SMC), fans and system power (SMC), and
//! per-process GPU time (IORegistry).
//!
//! Techniques adapted from macmon (github.com/vladkens/macmon, MIT) and
//! Stats (github.com/exelban/stats, MIT); the code here is our own.

mod cf;
mod gpu;
mod hid;
mod iokit;
mod ioreport;
mod smc;

use std::collections::HashSet;

pub use gpu::gpu_time_by_pid;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorSample {
    pub cpu_power_w: Option<f64>,
    pub gpu_power_w: Option<f64>,
    pub ane_power_w: Option<f64>,
    pub dram_power_w: Option<f64>,
    /// Whole-system power from SMC key "PSTR" if available.
    pub system_power_w: Option<f64>,
    /// GPU busy 0–100: IOAccelerator "PerformanceStatistics" → "Device Utilization %"
    /// (driver-smoothed; matches summed per-process GPU time), else IOReport residency.
    pub gpu_active_pct: Option<f64>,
    /// Average GPU clock while powered, from IOReport P-state residency and the DVFS table.
    pub gpu_freq_mhz: Option<f64>,
    /// Extra: share of time the GPU was clocked on (IOReport "GPUPH" non-OFF residency, 0–100),
    /// averaged since the previous call. Roughly 2x the busy % at idle, since the GPU idles in P1.
    #[serde(default)]
    pub gpu_residency_pct: Option<f64>,
    /// Average of CPU die sensors.
    pub cpu_temp_c: Option<f64>,
    /// Average of GPU sensors.
    pub gpu_temp_c: Option<f64>,
    /// Every named sensor, for a details list.
    pub temps: Vec<Temp>,
    /// Empty on fanless Macs.
    pub fans: Vec<Fan>,
    /// Cumulative GPU time per pid in nanoseconds.
    pub gpu_time_by_pid: Vec<(i32, u64)>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Temp {
    pub name: String,
    pub celsius: f64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fan {
    pub id: u32,
    pub rpm: f64,
    pub min_rpm: f64,
    pub max_rpm: f64,
}

pub struct Sensors {
    ioreport: Option<ioreport::IoReport>,
    smc: Option<smc::Smc>,
    hid: Option<hid::Hid>,
    smc_temps: Vec<SmcTemp>,
    smc_cursor: usize,
    fans: Vec<Fan>, // id, min and max are static; rpm refreshed per sample
    has_pstr: bool,
}

struct SmcTemp {
    key: String,
    is_cpu: bool,
    last: Option<f64>,
}

// SAFETY: every handle (IOReport subscription, CF objects, SMC connection, HID client)
// is owned exclusively by this struct and only touched through `&mut self`; none of them
// has thread affinity, so moving the whole struct to another thread is sound.
unsafe impl Send for Sensors {}

/// SMC temperature keys macmon treats as CPU ("Tp" P-cluster, "Te" E-cluster) and GPU ("Tg").
fn classify_smc_temp(key: &str) -> Option<bool> {
    if key.starts_with("Tp") || key.starts_with("Te") {
        Some(true)
    } else if key.starts_with("Tg") {
        Some(false)
    } else {
        None
    }
}

/// HID temperature sensors re-read per sample besides die sensors (~1 ms each).
const HID_BUDGET: usize = 4;
/// SMC temperature keys re-read per sample (~0.2 ms each; M1 Pro has 37 Tp/Te/Tg keys).
const SMC_TEMP_BUDGET: usize = 16;

fn sane_temp(t: f64) -> bool {
    t > 5.0 && t < 130.0
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

impl Sensors {
    /// Opens IOReport subscriptions, SMC, HID. Never panics; missing parts just yield None/empty.
    pub fn new() -> anyhow::Result<Self> {
        let ioreport = ioreport::IoReport::new();
        if ioreport.is_none() {
            log::warn!("vigil-sensors: IOReport unavailable; no power/GPU residency");
        }
        let hid = hid::Hid::open();
        let mut smc = smc::Smc::open();
        let (mut smc_temps, mut fans, mut has_pstr) = (Vec::new(), Vec::new(), false);
        if let Some(s) = smc.as_mut() {
            // Only temperature keys need a type lookup; skipping the rest halves init time.
            for (key, ty) in s.keys(|k| classify_smc_temp(k).is_some()) {
                let Some(is_cpu) = classify_smc_temp(&key) else {
                    continue;
                };
                if ty != "flt " {
                    continue;
                }
                let last = s.read_f64(&key).filter(|t| sane_temp(*t));
                if last.is_some() && !smc_temps.iter().any(|t: &SmcTemp| t.key == key) {
                    smc_temps.push(SmcTemp { key, is_cpu, last });
                }
            }
            let n = s.read_f64("FNum").unwrap_or(0.0) as u32;
            for id in 0..n.min(8) {
                if s.read_f64(&format!("F{id}Ac")).is_none() {
                    continue;
                }
                let min_rpm = s.read_f64(&format!("F{id}Mn")).unwrap_or(0.0);
                let max_rpm = s.read_f64(&format!("F{id}Mx")).unwrap_or(0.0);
                fans.push(Fan {
                    id,
                    rpm: 0.0,
                    min_rpm,
                    max_rpm,
                });
            }
            has_pstr = s.read_f64("PSTR").is_some();
        } else {
            log::warn!("vigil-sensors: AppleSMC unavailable; no fans/system power");
        }
        Ok(Self {
            ioreport,
            smc,
            hid,
            smc_temps,
            smc_cursor: 0,
            fans,
            has_pstr,
        })
    }

    /// Takes a sample. Power/GPU numbers are averages since the previous call
    /// (the first call returns None for those).
    pub fn sample(&mut self) -> SensorSample {
        let mut out = SensorSample::default();

        if let Some(io) = self.ioreport.as_mut() {
            let r = io.sample();
            out.cpu_power_w = r.cpu_w;
            out.gpu_power_w = r.gpu_w;
            out.ane_power_w = r.ane_w;
            out.dram_power_w = r.dram_w;
            out.gpu_residency_pct = r.gpu_active_pct;
            out.gpu_freq_mhz = r.gpu_freq_mhz;
        }
        out.gpu_active_pct = gpu::device_utilization_pct().or(out.gpu_residency_pct);

        self.read_temps(&mut out);

        if let Some(s) = self.smc.as_mut() {
            if self.has_pstr {
                out.system_power_w = s.read_f64("PSTR").filter(|w| *w >= 0.0);
            }
            for fan in &self.fans {
                let Some(rpm) = s.read_f64(&format!("F{}Ac", fan.id)) else {
                    continue;
                };
                out.fans.push(Fan {
                    rpm: rpm.max(0.0),
                    ..fan.clone()
                });
            }
        }

        out.gpu_time_by_pid = gpu::gpu_time_by_pid();
        out
    }

    fn read_temps(&mut self, out: &mut SensorSample) {
        let mut seen = HashSet::new();
        let (mut hid_cpu, mut hid_gpu) = (vec![], vec![]);
        if let Some(h) = self.hid.as_mut() {
            for (name, kind, t) in h.refresh(HID_BUDGET) {
                match kind {
                    hid::Kind::Cpu => hid_cpu.push(t),
                    hid::Kind::Gpu => hid_gpu.push(t),
                    hid::Kind::Other => {}
                }
                if seen.insert(name.clone()) {
                    out.temps.push(Temp { name, celsius: t });
                }
            }
        }
        // SMC keys are refreshed round-robin, so a value is at most a few samples old.
        if let (Some(s), n) = (self.smc.as_mut(), self.smc_temps.len()) {
            for k in 0..SMC_TEMP_BUDGET.min(n) {
                let t = &mut self.smc_temps[(self.smc_cursor + k) % n];
                if let Some(v) = s.read_f64(&t.key).filter(|v| sane_temp(*v)) {
                    t.last = Some(v);
                }
            }
            self.smc_cursor = (self.smc_cursor + SMC_TEMP_BUDGET) % n.max(1);
        }
        let (mut smc_cpu, mut smc_gpu) = (vec![], vec![]);
        for t in &self.smc_temps {
            let Some(v) = t.last else { continue };
            if t.is_cpu { &mut smc_cpu } else { &mut smc_gpu }.push(v);
            let name = format!("SMC {}", t.key);
            if seen.insert(name.clone()) {
                out.temps.push(Temp { name, celsius: v });
            }
        }
        // HID die sensors first (macmon), else SMC Tp/Te and Tg keys. On M1 Pro + macOS 26 the
        // HID list has only "PMU tdie*"-style sensors, so the SMC keys are what is used there.
        out.cpu_temp_c = mean(&hid_cpu).or_else(|| mean(&smc_cpu));
        out.gpu_temp_c = mean(&hid_gpu).or_else(|| mean(&smc_gpu));
    }
}

/// Every SMC key with its type and decoded value (diagnostics; slow, ~1 call per key).
pub fn smc_dump() -> Vec<(String, String, Option<f64>)> {
    let Some(mut s) = smc::Smc::open() else {
        return Vec::new();
    };
    s.keys(|_| true)
        .into_iter()
        .map(|(k, ty)| {
            let v = s.read_f64(&k);
            (k, ty, v)
        })
        .collect()
}
