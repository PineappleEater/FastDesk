// Compiled against the independent desktop and mobile Core clients.
use super::*;
use crate::cursor::{CursorEncoder, CursorShape};
use iroh::endpoint::presets::Minimal;
use iroh::Endpoint;

#[tokio::test]
async fn cursor_requires_both_peers_and_malformed_stream_is_isolated() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let alpn = b"fastdesk-core/1";
        let host = Endpoint::builder(Minimal)
            .alpns(vec![alpn.to_vec()])
            .bind()
            .await
            .unwrap();
        let client = Endpoint::builder(Minimal).bind().await.unwrap();
        for (offer, support, native) in [
            (false, false, false),
            (false, true, false),
            (true, false, false),
            (true, true, false),
            (true, true, true),
        ] {
            let (target, mut rx) = CursorTarget::free_absolute();
            let (window, mut window_rx) = CursorTarget::free_absolute_window();
            let target = if native { window } else { target };
            let addr = host.addr();
            let connect = async {
                let conn = client.connect(addr, alpn).await.unwrap();
                CoreClientSession::attach_with_cursor(
                    conn,
                    *client.id().as_bytes(),
                    [43; 32],
                    "cursor-test".into(),
                    OsKind::Windows,
                    StreamSpec::default(),
                    None,
                    offer.then_some(target),
                )
                .await
                .unwrap()
            };
            let accept = async {
                let conn = host.accept().await.unwrap().await.unwrap();
                let (mut send, mut recv) = conn.accept_bi().await.unwrap();
                let wire: serde_json::Value = read_json_frame(&mut recv).await.unwrap();
                assert_eq!(wire.get("supports_cursor_sync").is_some(), offer);
                let hello: ClientHello = serde_json::from_value(wire).unwrap();
                assert_eq!(hello.extensions.supports_cursor_sync, offer);
                let mut caps = HostCapabilities::default();
                // A client must intersect even a host that incorrectly echoes an
                // unsolicited positive flag. False serializes as an old greeting.
                caps.extensions.supports_cursor_sync = support;
                let reply = ServerHello {
                    accepted: true,
                    reject_reason: String::new(),
                    session_id: 7,
                    resumed: false,
                    host_name: "cursor-test".into(),
                    host_os: OsKind::Windows,
                    capabilities: caps,
                    negotiated: hello.requested,
                    displays: Vec::new(),
                    active_display_id: String::new(),
                    pre_unlock_attempted: false,
                    pre_unlock_ok: false,
                    deferred_display_pending: false,
                };
                write_json_frame(&mut send, &reply).await.unwrap();
                (conn, send, recv)
            };
            let ((session, _streams), (conn, _send, mut recv)) = tokio::join!(connect, accept);
            assert_eq!(
                session
                    .server_hello
                    .capabilities
                    .extensions
                    .supports_cursor_sync,
                offer && support
            );

            // The input stream is allocated before any receipt. QUIC can
            // expose it on the host even when no input has yet been written.
            session
                .send_input(CoreInputEvent::MouseMoveRel { dx: 3, dy: -1 })
                .await
                .unwrap();
            let mut input = conn.accept_uni().await.unwrap();
            assert!(matches!(
                CoreInputEvent::read_from(&mut input).await.unwrap(),
                CoreInputEvent::MouseMoveRel { dx: 3, dy: -1 }
            ));

            // This mock deliberately violates the gate in the negative cases to
            // verify fail-closed behavior. No normal host sends these bytes.
            let mut stream = conn.open_uni().await.unwrap();
            let mut encoder = CursorEncoder::default();
            let mut data = vec![MAGIC_CURSOR_STREAM];
            data.extend(encoder.encode(&CursorShape::Standard(2)).unwrap().unwrap());
            stream.write_all(&data).await.unwrap();
            if offer && support {
                if native {
                    window_rx.changed().await.unwrap();
                    let update = window_rx.borrow_and_update().clone().unwrap();
                    assert_eq!(update.shape, CursorShape::Standard(2));
                    assert!(
                        tokio::time::timeout(Duration::from_millis(50), conn.accept_uni())
                            .await
                            .is_err(),
                        "host must keep embedding until the window has prepared the shape"
                    );
                    update.prepared();
                } else {
                    rx.changed().await.unwrap();
                    assert_eq!(*rx.borrow_and_update(), Some(CursorShape::Standard(2)));
                }
                let mut receipt = conn.accept_uni().await.unwrap();
                assert_eq!(
                    receipt.read_to_end(5).await.unwrap(),
                    [MAGIC_CURSOR_STREAM, 0, 0, 0, 0]
                );
                // An unknown record must clear local state and stop just the cursor stream.
                stream.write_all(&[0xff, 0, 0, 0, 1]).await.unwrap();
                if native {
                    window_rx.changed().await.unwrap();
                    assert!(window_rx.borrow().is_none());
                } else {
                    rx.changed().await.unwrap();
                }
            }
            assert!(stream.stopped().await.unwrap().is_some());
            assert_eq!(*rx.borrow(), None);
            session
                .send_control(ControlMessage::ForceIdr {
                    reason: "after-cursor".into(),
                })
                .await
                .unwrap();
            assert!(
                matches!(read_json_frame::<_, ControlMessage>(&mut recv).await.unwrap(),
                ControlMessage::ForceIdr { reason } if reason == "after-cursor")
            );
            session.close(false).await;
        }
        client.close().await;
        host.close().await;
    })
    .await
    .expect("cursor handshake matrix timed out");
}
