//! FastDesk Core v1 — Native single-QUIC remote desktop protocol & session engine.
//!
//! Replaces the multi-port legacy Moonlight/RTSP/ENet/loopback-bridge stack with a single
//! authenticated `iroh` QUIC connection carrying:
//! - Unreliable QUIC datagrams (with adaptive XOR-parity FEC & uni-stream fallback for giant IDRs)
//!   for low-latency HEVC/AV1/H.264 video and Opus audio
//! - Stream 0: 1-RTT zero-knowledge workspace HMAC auth, capability negotiation & online dynamic
//!   control (`SetBitrate`, `ForceIdr`, `SetDisplay`, `SetPrivacyScreen`, `SetVfr`, `ClientTelemetry`)
//! - Stream 1: Compact binary input events (mouse abs/rel, buttons, high-res scroll, keyboard)
//! - Session-ID hot path migration: switch LAN / P2P / Relay connections in <50ms without
//!   restarting capture, encoder, or virtual display.

pub mod abr;
pub mod agent;
pub mod control;
pub mod cursor;
mod cursor_host;
pub mod cursor_stream;
pub mod gamepad;
mod gamepad_host;
pub mod held_input;
pub mod input_queue;
pub mod mic;
pub mod session;
pub mod wire;

/// Dedicated QUIC ALPN for FastDesk Core v1, coexisting alongside legacy `fastdesk/tunnel/1`.
pub const CORE_ALPN: &[u8] = b"fastdesk-core/1";

/// Current FastDesk Core protocol version.
pub const CORE_PROTOCOL_VERSION: u16 = 1;

#[cfg(test)]
mod alpn_tests {
    #[test]
    fn core_alpn_matches_p2p_crate() {
        assert_eq!(crate::CORE_ALPN, fastdesk_p2p::tunnel::CORE_ALPN);
    }
}
