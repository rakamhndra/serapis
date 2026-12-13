//! The supervisor: it owns the crosvm process and the guest lifecycle.

pub mod control;
pub mod devbridge;
pub mod driver;
pub mod handshake;
pub mod link;
pub mod process;
pub mod run;
#[cfg(windows)]
pub mod sensors;
pub mod session;
pub mod token;
pub mod transport;
pub mod watchdog;
