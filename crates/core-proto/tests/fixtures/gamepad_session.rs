// Compiled against the independent desktop and mobile Core clients.
use super::*;
use crate::gamepad::{
    GamepadArrival, GamepadClient, GamepadKind, GamepadRumble, GamepadState, MOTORS, STREAM_MAGIC,
};
use iroh::endpoint::{presets::Minimal, Connection, QuicTransportConfig};
use iroh::Endpoint;

async fn expect_no_gamepad_traffic(peer: &Connection, stage: &str) {
    // The normal control stream has already been accepted. Gamepad opens the
    // only other client bidi stream in this fixture and sends the only uplink datagrams.
    tokio::select! {
        biased;
        _ = peer.accept_bi() => panic!("{stage}: unexpected lifecycle stream or connection closure"),
        _ = peer.read_datagram() => panic!("{stage}: unexpected datagram or connection closure"),
        _ = tokio::time::sleep(Duration::from_millis(50)) => {}
    }
}

fn assert_inactive(gamepad: &mut GamepadClient, state: GamepadState) {
    assert_eq!(
        gamepad.send(state).unwrap_err(),
        "gamepad session is inactive"
    );
}

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    opt_in: bool,
    host_support: bool,
    requested_aux: bool,
    negotiated_aux: bool,
    accepted: bool,
    end_control: bool,
}

#[tokio::test]
async fn gamepad_requires_a_fresh_mutual_primary_handshake() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let alpn = b"fastdesk-core/1";
        let config = || {
            QuicTransportConfig::builder()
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
        let state = GamepadState {
            seq: 42,
            lx: 1000,
            ..Default::default()
        };
        let mutual = Case {
            name: "mutual primary connection",
            opt_in: true,
            host_support: true,
            requested_aux: false,
            negotiated_aux: false,
            accepted: true,
            end_control: false,
        };
        let mut retired: Option<GamepadClient> = None;

        for case in [
            Case {
                name: "legacy peers",
                opt_in: false,
                host_support: false,
                ..mutual
            },
            Case {
                name: "unsolicited host capability",
                opt_in: false,
                ..mutual
            },
            Case {
                name: "requested secondary display",
                requested_aux: true,
                negotiated_aux: true,
                ..mutual
            },
            Case {
                name: "host assigns secondary display",
                negotiated_aux: true,
                ..mutual
            },
            Case {
                name: "rejected handshake",
                accepted: false,
                ..mutual
            },
            Case {
                name: "mutual primary connection with control EOF",
                end_control: true,
                ..mutual
            },
            Case {
                name: "reconnect to legacy host after negotiation",
                host_support: false,
                ..mutual
            },
            mutual,
        ] {
            let offer = case.opt_in && !case.requested_aux;
            let connect = async {
                let conn = client.connect(host.addr(), alpn).await.unwrap();
                let client_conn = conn.clone();
                let request = StreamSpec {
                    secondary_display: case.requested_aux,
                    ..Default::default()
                };
                let result = if case.opt_in {
                    CoreClientSession::attach_with_gamepad(
                        conn,
                        *client.id().as_bytes(),
                        [51; 32],
                        "gamepad-test".into(),
                        OsKind::Windows,
                        request,
                    )
                    .await
                } else {
                    CoreClientSession::attach_with_cursor(
                        conn,
                        *client.id().as_bytes(),
                        [51; 32],
                        "gamepad-test".into(),
                        OsKind::Windows,
                        request,
                        None,
                        None,
                    )
                    .await
                };
                (client_conn, result)
            };
            let accept = async {
                let conn = host.accept().await.unwrap().await.unwrap();
                let (mut send, mut recv) = conn.accept_bi().await.unwrap();
                let wire: serde_json::Value = read_json_frame(&mut recv).await.unwrap();
                assert_eq!(
                    wire.get("supports_gamepad").is_some(),
                    offer,
                    "{}",
                    case.name
                );
                let hello: ClientHello = serde_json::from_value(wire).unwrap();
                assert_eq!(hello.extensions.supports_gamepad, offer, "{}", case.name);
                assert_eq!(hello.requested.secondary_display, case.requested_aux);
                assert!(hello.resume_session_id.is_none());
                expect_no_gamepad_traffic(&conn, "before ServerHello").await;
                let mut caps = HostCapabilities::default();
                caps.extensions.supports_gamepad = case.host_support;
                let reply = ServerHello {
                    accepted: case.accepted,
                    reject_reason: String::new(),
                    session_id: 7,
                    resumed: false,
                    host_name: "gamepad-test".into(),
                    host_os: OsKind::Windows,
                    capabilities: caps,
                    negotiated: StreamSpec {
                        secondary_display: case.negotiated_aux,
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

            let ((client_conn, result), (peer, mut control_send, _control_recv)) =
                tokio::join!(connect, accept);
            if let Some(old) = retired.as_mut() {
                assert_inactive(old, state);
            }
            if !case.accepted {
                assert!(result.is_err(), "{}", case.name);
                client_conn.close(0u32.into(), b"handshake rejected");
                continue;
            }

            let (session, _streams) = result.unwrap();
            let negotiated = offer && case.host_support && !case.negotiated_aux;
            assert_eq!(
                session
                    .server_hello
                    .capabilities
                    .extensions
                    .supports_gamepad,
                negotiated,
                "{}",
                case.name
            );
            let gamepad = session.take_gamepad();
            assert_eq!(gamepad.is_some(), negotiated, "{}", case.name);
            let Some(mut gamepad) = gamepad else {
                expect_no_gamepad_traffic(&peer, case.name).await;
                session.close(false).await;
                continue;
            };
            assert!(
                session.take_gamepad().is_none(),
                "only one handle per attachment"
            );

            assert!(
                gamepad.send(state).is_err(),
                "state requires an acknowledged arrival"
            );
            expect_no_gamepad_traffic(&peer, "before controller arrival").await;

            let acknowledge = async {
                let (mut send, mut recv) = peer.accept_bi().await.unwrap();
                let mut wire = [0; 7];
                recv.read_exact(&mut wire).await.unwrap();
                assert_eq!(wire[0], STREAM_MAGIC);
                assert_eq!(
                    GamepadArrival::decode(&wire[1..]),
                    Some(GamepadArrival {
                        slot: 0,
                        tag: 1,
                        kind: GamepadKind::Xbox360,
                        capabilities: MOTORS,
                    })
                );
                expect_no_gamepad_traffic(&peer, "before arrival acknowledgment").await;
                send.write_all(&wire[1..4]).await.unwrap();
                (send, recv)
            };
            let (arrival, _lifecycle) =
                tokio::join!(gamepad.arrive(0, GamepadKind::Xbox360, MOTORS), acknowledge);
            arrival.unwrap();
            gamepad.send(state).unwrap();
            let wire = peer.read_datagram().await.unwrap();
            assert_eq!(
                GamepadState::from_datagram(&wire),
                Some(GamepadState { flags: 1, ..state })
            );
            let rumble = GamepadRumble {
                tag: 1,
                low: 100,
                ..Default::default()
            };
            peer.send_datagram(rumble.datagram().unwrap()).unwrap();
            assert_eq!(gamepad.rumble().await, Some(rumble));

            if case.end_control {
                control_send.finish().unwrap();
                // A duplicate state distinguishes revocation from an open gate
                // without queuing extra datagrams while the reader observes EOF.
                tokio::time::timeout(Duration::from_secs(2), async {
                    loop {
                        match gamepad.send(state).unwrap_err().as_str() {
                            "gamepad session is inactive" => break,
                            "stale gamepad state" => {
                                tokio::time::sleep(Duration::from_millis(1)).await;
                            }
                            error => {
                                panic!("unexpected send error while awaiting control EOF: {error}")
                            }
                        }
                    }
                })
                .await
                .expect("control EOF should revoke the gamepad handle");
                assert!(peer.close_reason().is_none());
                expect_no_gamepad_traffic(&peer, "after control EOF").await;
            } else {
                peer.close(0u32.into(), b"test peer disconnected");
                client_conn.closed().await;
                assert_inactive(&mut gamepad, state);
            }
            session.close(false).await;
            let newer_state = GamepadState { seq: 43, ..state };
            assert_inactive(&mut gamepad, newer_state);
            retired = Some(gamepad);
        }

        client.close().await;
        host.close().await;
    })
    .await
    .expect("gamepad negotiation fixture stalled");
}
