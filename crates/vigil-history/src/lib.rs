//! Vigil history: a local SQLite timeline of the Mac's numbers, plain-language
//! insights about it, and the alert rules that watch live samples.

pub mod alerts;
pub mod insights;
pub mod store;
pub mod text;

pub use alerts::{Alert, AlertConfig, AlertEngine, AlertKind, Fix};
pub use insights::{Insight, insights};
pub use alerts::LiveInput;
pub use store::{AlertRecord, ProcAggregate, ProcPoint, Store, SystemPoint, select_for_history};

/// True when memory never comes back down: the lowest value in the last third
/// is at least `min_rise` above the highest value in the first third. A
/// sawtooth (memory that is used and freed again) fails this; a leak passes.
pub fn rising_floor(values: &[u64], min_rise: u64) -> bool {
    if values.len() < 6 {
        return false;
    }
    let third = values.len() / 3;
    let early_max = values[..third].iter().copied().max().unwrap_or(0);
    let late_min = values[values.len() - third..].iter().copied().min().unwrap_or(0);
    late_min >= early_max.saturating_add(min_rise)
}

#[cfg(test)]
mod tests {
    #[test]
    fn rising_floor_cases() {
        let leak: Vec<u64> = (0..30).map(|i| 100 + i * 10).collect();
        assert!(super::rising_floor(&leak, 50));
        let saw: Vec<u64> = (0..30).map(|i| 100 + (i % 5) * 100).collect();
        assert!(!super::rising_floor(&saw, 50));
        assert!(!super::rising_floor(&[1, 2, 3], 0));
    }
}
