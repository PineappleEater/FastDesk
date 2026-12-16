// Compiled against the independent desktop and mobile Core clients.
use super::*;
use iroh::endpoint::presets::Minimal;
use iroh::Endpoint;

const MIC_GOLDEN_DATAGRAM: &[u8] = &[
    0xfd, 0x05, 0x12, 0x34, 0x02, 0x01, 0x02, 0x03, 0x04, 0x98, 0xaa,
];

#[tokio::test]
async fn mic_requires_explicit_primary_opt_in_and_mutual_handshake() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let alpn = b"fastdesk-core/1";
        let config = || {
            iroh::endpoint::QuicTransportConfig::builder()
                .datagram_receive_buffer_size(Some(4096))
                .datagram_send_buffer_size(4096)
                .build()
        };
        let host = Endpoint::builder(Minimal)
            .alpns(vec![alpn.to_vec()])
            .transport_config(config())
            .bind()
            .await
            .unwrap();
        let client = Endpoint::builder(Minimal)
            .transport_config(config())
            .bind()
            .await
            .unwrap();
        let packet = MicPacket {
            seq: 0x1234,
            capture_ts_us: 0x0102_0304,
            flags: 2,
            opus_payload: Bytes::from_static(&[0x98, 0xaa]),
        };
        assert_eq!(packet.encode().unwrap().as_ref(), MIC_GOLDEN_DATAGRAM);
        assert_eq!(
            MicPacket::decode(Bytes::from_static(MIC_GOLDEN_DATAGRAM)),
            Some(packet.clone())
        );

        for (opt_in, support, requested_aux, negotiated_aux, accepted, end_control) in [
            (false, false, false, false, true, false),
            (false, true, false, false, true, false),
            (true, false, false, false, true, false),
            (true, true, false, false, true, false),
            (true, true, false, false, true, true),
            (true, true, true, true, true, false),
            (true, true, false, true, true, false),
            (true, true, false, false, false, false),
        ] {
            let offer = opt_in && !requested_aux;
            let addr = host.addr();
            let connect = async {
                let conn = client.connect(addr, alpn).await.unwrap();
                CoreClientSession::attach_with_extensions(
                    conn,
                    *client.id().as_bytes(),
                    [29; 32],
                    "mic-test".into(),
                    OsKind::Windows,
                    StreamSpec {
                        secondary_display: requested_aux,
                        ..Default::default()
                    },
                    None,
                    None,
                    opt_in,
                    false,
                )
                .await
            };
            let accept = async {
                let conn = host.accept().await.unwrap().await.unwrap();
                let (mut send, mut recv) = conn.accept_bi().await.unwrap();
                let wire: serde_json::Value = read_json_frame(&mut recv).await.unwrap();
                assert_eq!(wire.get("supports_mic_passthrough").is_some(), offer);
                let hello: ClientHello = serde_json::from_value(wire).unwrap();
                assert_eq!(hello.extensions.supports_mic_passthrough, offer);
                let mut caps = HostCapabilities::default();
                // A legacy host omits the flag. A mock positive echo exercises the local gate.
                caps.extensions.supports_mic_passthrough = support;
                let reply = ServerHello {
                    accepted,
                    reject_reason: String::new(),
                    session_id: 7,
                    resumed: false,
                    host_name: "mic-test".into(),
                    host_os: OsKind::Windows,
                    capabilities: caps,
                    negotiated: StreamSpec {
                        secondary_display: negotiated_aux,
                        ..hello.requested
                    },
                    displays: Vec::new(),
                    active_display_id: String::new(),
                    pre_unlock_attempted: false,
                    pre_unlock_ok: false,
                    deferred_display_pending: false,
                };
                write_json_frame(&mut send, &reply).await.unwrap();
                (conn, send, recv)
            };
            let (result, (conn, mut send, mut recv)) = tokio::join!(connect, accept);
            if !accepted {
                assert!(result.is_err());
                continue;
            }
            let (session, _streams) = result.unwrap();
            let negotiated = offer && support && !negotiated_aux;
            assert_eq!(
                session
                    .server_hello
                    .capabilities
                    .extensions
                    .supports_mic_passthrough,
                negotiated
            );
            if negotiated {
                let mut invalid = packet.clone();
                invalid.flags = 0x80;
                assert!(session.send_mic(&invalid).is_err());
                session.send_mic(&packet).unwrap();
                assert_eq!(
                    conn.read_datagram().await.unwrap().as_ref(),
                    MIC_GOLDEN_DATAGRAM
                );
            } else {
                assert!(session.send_mic(&packet).is_err());
            }
            if end_control {
                // Ending the peer's control stream revokes the uplink even
                // while QUIC and its datagrams remain usable.
                send.finish().unwrap();
                loop {
                    if matches!(
                        session.send_mic(&packet),
                        Err(message) if message == "Microphone uplink is inactive"
                    ) {
                        break;
                    }
                    assert!(conn.close_reason().is_none());
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                assert!(conn.close_reason().is_none());
            }
            session.stop_mic();
            assert!(session.send_mic(&packet).is_err());
            session
                .send_control(ControlMessage::ForceIdr {
                    reason: "after-mic-stop".into(),
                })
                .await
                .unwrap();
            assert!(matches!(
                read_json_frame::<_, ControlMessage>(&mut recv).await.unwrap(),
                ControlMessage::ForceIdr { reason } if reason == "after-mic-stop"
            ));
            session.close(false).await;
            assert!(session.send_mic(&packet).is_err());
        }
        client.close().await;
        host.close().await;
    })
    .await
    .expect("microphone handshake matrix timed out");
}
