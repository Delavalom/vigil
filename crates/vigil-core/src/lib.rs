//! Vigil core: reads process and system numbers on macOS.
//!
//! Everything here works without root for the current user's processes.
//! Processes owned by other users (and root) only report their name, path and
//! parent unless the privileged helper fills in their usage
//! (see `ProcessSampler::sample_with`).

pub mod energy;
pub mod iokit;
pub mod mach_task;
pub mod proc;
pub mod rusage;
pub mod sampler;
pub mod system;
pub mod time;
pub mod types;
pub mod users;

pub use sampler::ProcessSampler;
pub use system::SystemSampler;
pub use types::*;
