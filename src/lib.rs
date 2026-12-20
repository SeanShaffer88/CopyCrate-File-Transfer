pub mod exclude;
#[cfg(all(windows, feature = "desktop"))]
pub mod presets;
pub mod queue;

pub const TRANSFER_STOPPED: &str = "Stopped at your request. Retry this item to copy it.";
