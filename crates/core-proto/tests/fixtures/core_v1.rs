// Shared by the desktop and independent mobile test targets only.
use serde_json::{from_str, from_value, to_value, Value};

const NO_EXTENSIONS: ExtensionCapabilities = ExtensionCapabilities {
    supports_cursor_sync: false,
    supports_multipath_attach: false,
    supports_mic_passthrough: false,
    supports_gamepad: false,
    supports_agent_focus: false,
};

fn vectors() -> Value {
    from_str(include_str!("core_v1_handshake.json")).unwrap()
}

fn with_extensions(mut hello: Value, offer: &Value) -> Value {
    let fields = if hello.get("capabilities").is_some() {
        &mut hello["capabilities"]
    } else {
        &mut hello
    };
    fields
        .as_object_mut()
        .unwrap()
        .extend(offer.as_object().unwrap().clone());
    hello
}

fn assert_server_wire(server: &ServerHello, mut expected: Value) {
    // The mobile v1 copy omits the desktop's input sequencing flag.
    if !SERIALIZES_INPUT_SEQ_CAPABILITY {
        expected["capabilities"]
            .as_object_mut()
            .unwrap()
            .remove("supports_input_seq");
    }
    assert_eq!(to_value(server).unwrap(), expected);
}

#[test]
fn legacy_v1_handshake_preserves_wire_format() {
    let vectors = vectors();
    let client_wire = &vectors["legacy_client_hello"];
    let server_wire = &vectors["legacy_server_hello"];
    let client: ClientHello = from_value(client_wire.clone()).unwrap();
    let server: ServerHello = from_value(server_wire.clone()).unwrap();

    assert_eq!(client.extensions, NO_EXTENSIONS);
    assert_eq!(server.capabilities.extensions, NO_EXTENSIONS);
    assert_eq!(to_value(&client).unwrap(), *client_wire);
    assert_server_wire(&server, server_wire.clone());
}

#[test]
fn legacy_enabled_capabilities_preserve_wire_format() {
    let mut server_wire = vectors()["legacy_server_hello"].clone();
    server_wire["capabilities"]["supports_clipboard"] = Value::Bool(true);
    server_wire["capabilities"]["supports_input_seq"] = Value::Bool(true);
    let server: ServerHello = from_value(server_wire.clone()).unwrap();

    assert!(server.capabilities.supports_clipboard);
    assert_server_wire(&server, server_wire);
}

#[test]
fn each_wire_capability_negotiates_independently() {
    let vectors = vectors();
    let expected = [
        ExtensionCapabilities {
            supports_cursor_sync: true,
            ..NO_EXTENSIONS
        },
        ExtensionCapabilities {
            supports_multipath_attach: true,
            ..NO_EXTENSIONS
        },
        ExtensionCapabilities {
            supports_mic_passthrough: true,
            ..NO_EXTENSIONS
        },
        ExtensionCapabilities {
            supports_gamepad: true,
            ..NO_EXTENSIONS
        },
        ExtensionCapabilities {
            supports_agent_focus: true,
            ..NO_EXTENSIONS
        },
    ];
    let offers = vectors["single_extensions"].as_array().unwrap();
    assert_eq!(offers.len(), expected.len());

    let mut parsed = Vec::new();
    for (offer, expected) in offers.iter().zip(expected) {
        let client_wire = with_extensions(vectors["legacy_client_hello"].clone(), offer);
        let server_wire = with_extensions(vectors["legacy_server_hello"].clone(), offer);
        let client: ClientHello = from_value(client_wire.clone()).unwrap();
        let server: ServerHello = from_value(server_wire.clone()).unwrap();

        assert_eq!(client.extensions, expected);
        assert_eq!(server.capabilities.extensions, expected);
        assert_eq!(to_value(&client).unwrap(), client_wire);
        assert_server_wire(&server, server_wire);
        parsed.push((client.extensions, server.capabilities.extensions));
    }

    let legacy_client: ClientHello = from_value(vectors["legacy_client_hello"].clone()).unwrap();
    let legacy_server: ServerHello = from_value(vectors["legacy_server_hello"].clone()).unwrap();
    for (client_index, (client, _)) in parsed.iter().copied().enumerate() {
        assert_eq!(
            client.intersection(legacy_server.capabilities.extensions),
            NO_EXTENSIONS
        );
        for (host_index, (_, host)) in parsed.iter().copied().enumerate() {
            let negotiated = if client_index == host_index {
                expected[client_index]
            } else {
                NO_EXTENSIONS
            };
            assert_eq!(client.intersection(host), negotiated);
            assert_eq!(host.intersection(client), negotiated);
        }
    }
    for (_, host) in parsed {
        assert_eq!(legacy_client.extensions.intersection(host), NO_EXTENSIONS);
    }
}

#[test]
fn mixed_offers_require_both_peers_to_opt_in() {
    let vectors = vectors();
    let client: ClientHello = from_value(with_extensions(
        vectors["legacy_client_hello"].clone(),
        &vectors["client_offer"],
    ))
    .unwrap();
    let server: ServerHello = from_value(with_extensions(
        vectors["legacy_server_hello"].clone(),
        &vectors["host_offer"],
    ))
    .unwrap();

    assert_eq!(
        client
            .extensions
            .intersection(server.capabilities.extensions),
        ExtensionCapabilities {
            supports_cursor_sync: true,
            ..NO_EXTENSIONS
        }
    );
    assert!(to_value(&client)
        .unwrap()
        .get("supports_multipath_attach")
        .is_none());
    assert!(to_value(&server).unwrap()["capabilities"]
        .get("supports_gamepad")
        .is_none());
}

#[test]
fn handshake_rejects_non_boolean_extension_flags() {
    let vectors = vectors();
    let invalid = &vectors["invalid_extension"];
    let client_wire = with_extensions(vectors["legacy_client_hello"].clone(), invalid);
    let server_wire = with_extensions(vectors["legacy_server_hello"].clone(), invalid);
    assert!(from_value::<ClientHello>(client_wire).is_err());
    assert!(from_value::<ServerHello>(server_wire).is_err());
}

#[tokio::test]
async fn unknown_controls_are_counted_and_never_forwarded() {
    let mut wire = Vec::new();
    for msg in [
        serde_json::json!({"type":"future_event", "value":{"type":"ping"}}),
        serde_json::json!({"type":"another_extension", "data":[1, 2, 3]}),
        serde_json::json!({"type":"ping", "seq":7, "client_ts_us":123}),
    ] {
        write_json_frame(&mut wire, &msg).await.unwrap();
    }
    let stats = ExtensionStats::default();
    let mut reader = wire.as_slice();
    assert_eq!(
        read_control_message(&mut reader, &stats).await.unwrap(),
        ControlMessage::Ping {
            seq: 7,
            client_ts_us: 123
        }
    );
    assert_eq!(stats.unknown_controls(), 2);
    assert!(reader.is_empty());
    assert!(serde_json::to_vec(&ControlMessage::Unknown).is_err());
}

#[tokio::test]
async fn bad_controls_and_handshakes_are_not_extensions() {
    let stats = ExtensionStats::default();
    for payload in [
        r#"{"type":"ping","seq":1}"#,
        r#"{"type":"set_bitrate","bitrate_kbps":"oops"}"#,
        r#"{"type":"encoder_stats","actual_bitrate_kbps":1,"actual_fps_x10":1,"encode_ms_x10":1,"width":1,"height":1,"desktop_state":"future"}"#,
        r#"{"type":"future","type":"ping"}"#,
        r#"{"type":999}"#,
        r#"{"seq":1}"#,
        r#"{"type":"future","payload":}"#,
    ] {
        let mut wire = (payload.len() as u32).to_be_bytes().to_vec();
        wire.extend_from_slice(payload.as_bytes());
        assert!(read_control_message(&mut wire.as_slice(), &stats)
            .await
            .is_err());
    }
    for len in [0, 10, MAX_CONTROL_FRAME_BYTES as u32 + 1] {
        let wire = len.to_be_bytes();
        assert!(read_control_message(&mut wire.as_slice(), &stats)
            .await
            .is_err());
    }
    assert_eq!(stats.unknown_controls(), 0);
    let mut wire = Vec::new();
    write_json_frame(&mut wire, &serde_json::json!({"type":"future"}))
        .await
        .unwrap();
    assert!(read_json_frame::<_, ClientHello>(&mut wire.as_slice())
        .await
        .is_err());
    assert!(read_json_frame::<_, ServerHello>(&mut wire.as_slice())
        .await
        .is_err());
}

#[test]
fn unknown_datagrams_are_counted_separately_from_bad_packets() {
    let stats = ExtensionStats::default();
    let parse = |raw| parse_media_datagram_with_stats(bytes::Bytes::from_static(raw), Some(&stats));
    for raw in [
        &[][..],
        &[0xfd],
        &[0xfc, 0xff],
        &[0xfd, 1],
        &[0xfd, 2],
        &[0xfd, 3],
        &[0xfd, 4],
    ] {
        assert!(parse(raw).is_none());
    }
    assert_eq!(stats.unknown_datagrams(), 0);
    assert!(parse(&[0xfd, 0xf0]).is_none());
    assert!(parse(&[0xfd, 0xff, 1, 2]).is_none());
    // A valid v1 Opus frame following the extension still reaches the decoder.
    let pkt = parse(&[
        0xfd, 3, 0, 7, 0, 0, 0xbb, 0x80, 0, 0, 0, 1, 0xec, 0xff, 0xfe,
    ]);
    assert!(matches!(pkt, Some(ParsedMediaDatagram::Audio(a)) if a.seq == 7));
    assert_eq!(stats.unknown_datagrams(), 2);
    assert_eq!(stats.unknown_controls(), 0);
}

#[test]
fn agent_wire_is_opt_in_and_roi_round_trips_with_fixed_point_coordinates() {
    let sample = serde_json::json!({"type":"agent_result","seq":7,"payload":{"state":"confirm"},
        "focus":{"x":100,"y":200,"w":300,"h":400,"step_label":"编辑","requires_confirm":true}});
    let msg: ControlMessage = from_value(sample.clone()).unwrap();
    assert_eq!(to_value(&msg).unwrap(), sample);
    let ControlMessage::AgentResult { focus: Some(f), .. } = msg else {
        panic!()
    };
    assert_eq!(
        crate::agent::AgentFocusRoi::from_native(&f.native().unwrap()).unwrap(),
        f
    );
    assert!(crate::agent::AgentFocusRoi { x: 65535, ..f }
        .native()
        .is_none());
    let empty: ControlMessage = from_str(r#"{"type":"agent_result"}"#).unwrap();
    assert!(matches!(
        empty,
        ControlMessage::AgentResult {
            seq: 0,
            focus: None,
            ..
        }
    ));
    let offered = ExtensionCapabilities {
        supports_agent_focus: true,
        ..NO_EXTENSIONS
    };
    for (a, b) in [
        (offered, NO_EXTENSIONS),
        (NO_EXTENSIONS, offered),
        (NO_EXTENSIONS, NO_EXTENSIONS),
    ] {
        assert!(!a.intersection(b).supports_agent_focus);
    }
    assert!(offered.intersection(offered).supports_agent_focus);
}
