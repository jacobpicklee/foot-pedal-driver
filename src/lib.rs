pub mod backup;
pub mod keys;
pub mod log;
pub mod proto;
pub mod remap;

#[cfg(windows)]
pub mod hid;
#[cfg(windows)]
pub mod hook;
#[cfg(windows)]
pub mod inject;
#[cfg(windows)]
pub mod pedal;
#[cfg(windows)]
pub mod setup;
