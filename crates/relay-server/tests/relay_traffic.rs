use std::{sync::Arc, time::Duration};

use fastdesk_relay_server::{
    start_fastdesk_server, InviteRelayAccess, RelayServerSettings, ServerState,
};
use iroh_base::{EndpointId, RelayUrl, SecretKey};
use iroh_dns::dns::DnsResolver;
use iroh_relay::{
    client::{Client, ClientBuilder, ConnectError},
    protos::{
        handshake,
        relay::{ClientToRelayMsg, Datagrams, RelayToClientMsg},
    },
    server::{
        Access, AccessControl, ClientRequest, ConnectionId, RelayConfig, Server, ServerConfig,
    },
    tls::{default_provider, CaTlsConfig},
};
use n0_future::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::{sync::mpsc, time::timeout};

const ALPHA: &str = "LOOPBACK-ALPHA";
const BETA: &str = "LOOPBACK-BETA";
const WAIT: Duration = Duration::from_secs(10);

fn settings() -> RelayServerSettings {
    RelayServerSettings {
        relay_bind: "127.0.0.1:0".into(),
        rendezvous_bind: "127.0.0.1:0".into(),
        quic_bind: String::new(),
        require_invite: true,
        invite_codes: vec![ALPHA.into(), BETA.into()],
        ..Default::default()
    }
}

async fn connect(
    relay_url: &RelayUrl,
    key: &SecretKey,
    invite: Option<&str>,
) -> Result<Client, ConnectError> {
    // The relay client prepares its TLS configuration even for a loopback ws URL.
    let tls = CaTlsConfig::embedded()
        .client_config(default_provider())
        .expect("configure relay test client crypto provider");
    let mut builder = ClientBuilder::new(relay_url.clone(), key.clone(), DnsResolver::new())
        .tls_client_config(tls);
    if let Some(invite) = invite {
        builder = builder.auth_token(invite);
    }
    timeout(WAIT, builder.connect())
        .await
        .expect("relay handshake timed out")
}

async fn next_message(client: &mut Client) -> RelayToClientMsg {
    client
        .next()
        .await
        .expect("relay connection ended prematurely")
        .expect("relay message failed")
}

async fn check_relay_ready(client: &mut Client) {
    timeout(WAIT, async {
        let nonce = [1; 8];
        client.send(ClientToRelayMsg::Ping(nonce)).await.unwrap();
        loop {
            if let RelayToClientMsg::Pong(received) = next_message(client).await {
                assert_eq!(received, nonce);
                break;
            }
        }
    })
    .await
    .expect("relay client did not finish registration");
}

async fn check_forwarding(
    sender: &mut Client,
    sender_id: EndpointId,
    receiver: &mut Client,
    receiver_id: EndpointId,
    payload: &[u8],
) {
    timeout(WAIT, async {
        sender
            .send(ClientToRelayMsg::Datagrams {
                dst_endpoint_id: receiver_id,
                datagrams: Datagrams::from(payload.to_vec()),
            })
            .await
            .unwrap();
        loop {
            if let RelayToClientMsg::Datagrams {
                remote_endpoint_id,
                datagrams,
            } = next_message(receiver).await
            {
                assert_eq!(remote_endpoint_id, sender_id);
                assert_eq!(datagrams.contents.as_ref(), payload);
                break;
            }
        }
    })
    .await
    .expect("relay did not forward the datagram");
}

#[tokio::test]
async fn authenticated_relay_payload_and_rendezvous_use_separate_paths() {
    let server = start_fastdesk_server(settings()).await.unwrap();
    let alpha_key = SecretKey::generate();
    let beta_key = SecretKey::generate();

    for invite in [None, Some("UNKNOWN-LOOPBACK-INVITE")] {
        let error = connect(&server.relay_url, &alpha_key, invite)
            .await
            .expect_err("relay admitted a client without a valid invite");
        assert!(
            matches!(
                error,
                ConnectError::Handshake {
                    source: handshake::Error::ServerDeniedAuth { .. },
                    ..
                }
            ),
            "expected relay admission denial, got {error:?}"
        );
    }

    let mut alpha = connect(&server.relay_url, &alpha_key, Some(ALPHA))
        .await
        .unwrap();
    let mut beta = connect(&server.relay_url, &beta_key, Some(BETA))
        .await
        .unwrap();
    check_relay_ready(&mut alpha).await;
    check_relay_ready(&mut beta).await;

    let metrics = &server.relay_server.metrics().server;
    let relay_payload = || (metrics.bytes_recv.get(), metrics.bytes_sent.get());
    let baseline = relay_payload();
    let alpha_payload = [0xA7; 193];
    let beta_payload = [0xB3; 311];
    check_forwarding(
        &mut alpha,
        alpha_key.public(),
        &mut beta,
        beta_key.public(),
        &alpha_payload,
    )
    .await;
    let alpha_bytes = alpha_payload.len() as u64;
    assert_eq!(
        relay_payload(),
        (baseline.0 + alpha_bytes, baseline.1 + alpha_bytes)
    );
    check_forwarding(
        &mut beta,
        beta_key.public(),
        &mut alpha,
        alpha_key.public(),
        &beta_payload,
    )
    .await;
    // The iroh counters track relay payload in each direction across the whole server.
    let transferred = alpha_bytes + beta_payload.len() as u64;
    let after_relay = (baseline.0 + transferred, baseline.1 + transferred);
    assert_eq!(relay_payload(), after_relay);

    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap();
    let room_url = format!("{}/v1/rooms/abcd", server.rendezvous_url);
    http.post(format!("{room_url}/announce"))
        .header("X-Invite-Code", ALPHA)
        .json(&json!({ "device_id": "1234", "ciphertext_b64": "ZmFrZQ==" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let reply: Value = http
        .get(format!("{room_url}/peers"))
        .header("X-Invite-Code", ALPHA)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reply["peers"][0]["device_id"], "1234");
    assert_eq!(relay_payload(), after_relay);

    server.shutdown().await;
}

#[derive(Debug, PartialEq, Eq)]
enum ConnectionEvent {
    Admitted(EndpointId, ConnectionId, Option<String>),
    Disconnected(EndpointId, ConnectionId),
}

#[derive(Debug)]
struct ObservedInviteAccess {
    access: InviteRelayAccess,
    events: mpsc::UnboundedSender<ConnectionEvent>,
}

impl AccessControl for ObservedInviteAccess {
    async fn on_connect(&self, request: &ClientRequest) -> Access {
        let decision = self.access.on_connect(request).await;
        if matches!(&decision, Access::Allow) {
            let _ = self.events.send(ConnectionEvent::Admitted(
                request.endpoint_id(),
                request.connection_id(),
                request.auth_token(),
            ));
        }
        decision
    }

    fn on_disconnect(&self, endpoint_id: EndpointId, connection_id: ConnectionId) {
        self.access.on_disconnect(endpoint_id, connection_id);
        let _ = self
            .events
            .send(ConnectionEvent::Disconnected(endpoint_id, connection_id));
    }
}

async fn next_event(events: &mut mpsc::UnboundedReceiver<ConnectionEvent>) -> ConnectionEvent {
    timeout(WAIT, events.recv())
        .await
        .expect("relay lifecycle event timed out")
        .expect("relay lifecycle observer closed")
}

#[tokio::test]
async fn connections_using_the_same_endpoint_keep_distinct_invite_attribution() {
    let (event_sender, mut events) = mpsc::unbounded_channel();
    let mut relay = RelayConfig::new(([127, 0, 0, 1], 0));
    relay.access = Arc::new(ObservedInviteAccess {
        access: InviteRelayAccess {
            state: ServerState::new(settings()),
        },
        events: event_sender,
    });
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    let server = Server::spawn(config).await.unwrap();
    let relay_url = format!("http://{}", server.http_addr().unwrap())
        .parse()
        .unwrap();

    let key = SecretKey::generate();
    let endpoint_id = key.public();
    let mut alpha = connect(&relay_url, &key, Some(ALPHA)).await.unwrap();
    check_relay_ready(&mut alpha).await;
    let ConnectionEvent::Admitted(alpha_endpoint, alpha_id, alpha_invite) =
        next_event(&mut events).await
    else {
        panic!("expected first connection admission");
    };
    assert_eq!(alpha_endpoint, endpoint_id);
    assert_eq!(alpha_invite.as_deref(), Some(ALPHA));

    let mut beta = connect(&relay_url, &key, Some(BETA)).await.unwrap();
    check_relay_ready(&mut beta).await;
    let ConnectionEvent::Admitted(beta_endpoint, beta_id, beta_invite) =
        next_event(&mut events).await
    else {
        panic!("expected second connection admission");
    };
    assert_eq!(beta_endpoint, endpoint_id);
    assert_eq!(beta_invite.as_deref(), Some(BETA));
    assert_ne!(alpha_id, beta_id);

    let clients = server.relay_service().unwrap().clients();
    assert!(clients.disconnect(endpoint_id, Some(alpha_id)));
    assert_eq!(
        next_event(&mut events).await,
        ConnectionEvent::Disconnected(endpoint_id, alpha_id)
    );
    check_relay_ready(&mut beta).await;
    assert!(clients.disconnect(endpoint_id, Some(beta_id)));
    assert_eq!(
        next_event(&mut events).await,
        ConnectionEvent::Disconnected(endpoint_id, beta_id)
    );

    server.shutdown().await.unwrap();
}
