pub mod atomic_json;
pub mod cache;
pub mod config;
pub mod proxy;

use std::time::SystemTime;

pub trait Clock {
    fn now(&self) -> SystemTime;
}

pub mod listeners;
pub use listeners::Bridge;

pub mod images;

pub trait Storage {
    type Error;
    fn upload(&self, image: &[u8], mime: &str) -> Result<String, Self::Error>;
    fn sign(&self, key: &str, expiry: SystemTime) -> Result<String, Self::Error>;
}

#[test]
fn startup_is_idle() {
    assert!(Bridge::default().active_ports().is_empty());
}
