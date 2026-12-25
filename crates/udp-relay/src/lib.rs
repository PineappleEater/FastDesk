//! Carries FastDesk's encrypted packets through a relay over UDP.
//!
//! The iroh relay speaks TCP. When a long line loses packets, TCP sends them again and keeps
//! everything behind them waiting, so pictures arrive late and in heaps. This one passes packets on
//! as they come and repairs losses on each leg, between a device and the relay, with a few extra
//! packets (see [`fec`]). QUIC between the two devices sees a line that loses next to nothing.
//!
//! The relay learns which devices talk and how much, as with the iroh relay. The packets are QUIC,
//! encrypted between the devices.

pub mod client;
pub mod fec;
#[cfg(feature = "iroh")]
pub mod iroh;
pub mod leg;
pub mod wire;

pub use client::{Config, Status, UdpRelay};
