use super::*;
use fastdesk_workspace_sync::{Change, Member};
use iroh_base::SecretKey;
use std::sync::Arc;

fn key(n: u8) -> SecretKey {
    SecretKey::from_bytes(&[n; 32])
}

fn create() -> (String, Event) {
    let event = Directory::create(&key(1), "ac".repeat(32), "encrypted-profile".into()).unwrap();
    (event.id().unwrap(), event)
}

#[test]
fn saved_history_survives_restart_and_a_second_writer_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("groups.json");
    let (id, event) = create();
    {
        let store = Store::open(&path).unwrap();
        store.append(&id, event.clone()).unwrap();
        assert!(Store::open(&path).is_err());
        assert_eq!(store.read(&id).unwrap().unwrap().len(), 1);
    }
    let store = Store::open(&path).unwrap();
    let history = store.read(&id).unwrap().unwrap();
    assert_eq!(history[0].id().unwrap(), event.id().unwrap());
    assert_eq!(Directory::verify(&id, &history, None).unwrap().sequence, 1);
}

#[test]
fn stale_writes_and_removed_members_cannot_change_the_saved_roster() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("groups.json");
    let store = Store::open(&path).unwrap();
    let (id, event) = create();
    store.append(&id, event.clone()).unwrap();
    let root = Directory::verify(&id, &[event], None).unwrap();
    let admission = root
        .propose(
            &key(1),
            Change::Admit {
                member: Member {
                    identity: key(2).public(),
                    endpoint: key(2).public(),
                    grant: String::new(),
                    profile_ciphertext: "encrypted-profile-2".into(),
                },
            },
        )
        .unwrap();
    let concurrent = root
        .propose(
            &key(1),
            Change::SetProfile {
                identity: key(1).public(),
                ciphertext: "old view".into(),
            },
        )
        .unwrap();
    store.append(&id, admission.clone()).unwrap();
    store.append(&id, admission).unwrap(); // Safe retry after a lost response.
    assert_eq!(
        store.append(&id, concurrent).unwrap_err().0,
        StatusCode::CONFLICT
    );
    let mut state = Directory::verify(&id, &store.read(&id).unwrap().unwrap(), None).unwrap();
    let remove = state
        .propose(
            &key(1),
            Change::Remove {
                identity: key(2).public(),
            },
        )
        .unwrap();
    let stale_update = state
        .propose(
            &key(2),
            Change::SetProfile {
                identity: key(2).public(),
                ciphertext: "stale".into(),
            },
        )
        .unwrap();
    store.append(&id, remove.clone()).unwrap();
    state.apply(&remove).unwrap();
    assert!(store.append(&id, stale_update).is_err());
    let history = store.read(&id).unwrap().unwrap();
    assert_eq!(history.len(), 3);
    assert!(!Directory::verify(&id, &history, None)
        .unwrap()
        .members
        .contains_key(&key(2).public()));
}

#[test]
fn failed_persistence_leaves_the_accepted_state_unchanged() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("groups.json");
    let store = Store::open(&path).unwrap();
    let (id, event) = create();
    store.append(&id, event.clone()).unwrap();
    let state = Directory::verify(&id, &[event], None).unwrap();
    let edit = state
        .propose(
            &key(1),
            Change::SetProfile {
                identity: key(1).public(),
                ciphertext: "new encrypted note".into(),
            },
        )
        .unwrap();
    // Replacing a file with a directory simulates a failed commit portably.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(store.append(&id, edit).is_err());
    assert_eq!(store.read(&id).unwrap().unwrap().len(), 1);
}

#[test]
fn corrupt_or_unverified_saved_data_is_never_accepted_on_startup() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("groups.json");
    fs::write(&path, b"{").unwrap();
    assert!(Store::open(&path).is_err());
    let (id, mut event) = create();
    event.sequence = 8;
    fs::write(
        &path,
        serde_json::to_vec(&Ledger {
            groups: BTreeMap::from([(id, vec![event])]),
        })
        .unwrap(),
    )
    .unwrap();
    assert!(Store::open(&path).is_err());
}

#[tokio::test]
async fn route_reports_disabled_sync_and_requires_the_existing_invite() {
    let state = ServerState::new(crate::RelayServerSettings::default());
    let (id, _) = create();
    assert_eq!(
        read(State(state), Path(id.clone()), HeaderMap::new())
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let state = ServerState::new(crate::RelayServerSettings {
        require_invite: true,
        invite_codes: vec!["test-service-invite".into()],
        ..Default::default()
    });
    assert_eq!(
        read(State(state), Path(id), HeaderMap::new()).await.0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn native_client_round_trip_rejects_a_conflict_and_retains_its_checkpoint() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("groups.json");
    let mut state = ServerState::new(crate::RelayServerSettings::default());
    state.device_groups = Some(Arc::new(Store::open(&path).unwrap()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, crate::build_rendezvous_router(state))
            .await
            .unwrap()
    });
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let client =
        fastdesk_workspace_sync::client::Client::new(http, &format!("http://{address}"), "")
            .unwrap();
    let (_, root) = create();
    let first = client.create(root).await.unwrap();
    let loaded = client.load(&first.group_id).await.unwrap();
    let request = fastdesk_workspace_sync::admission::Request::create(
        &first.group_id,
        &key(2),
        key(2).public(),
        "encrypted-phone-name".into(),
        crate::now_unix_secs(),
        "de".repeat(32),
    )
    .unwrap();
    client.request_admission(&request).await.unwrap();
    let requests = client.pending(&first.group_id).await.unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0]
            .validate(crate::now_unix_secs())
            .unwrap()
            .identity,
        key(2).public()
    );
    assert!(!client
        .refresh(&first)
        .await
        .unwrap()
        .directory()
        .unwrap()
        .members
        .contains_key(&key(2).public()));
    assert_eq!(
        loaded.directory().unwrap().head,
        first.directory().unwrap().head
    );
    let second = client
        .change(
            &first,
            &key(1),
            Change::SetProfile {
                identity: key(1).public(),
                ciphertext: "encrypted-shared-note".into(),
            },
        )
        .await
        .unwrap();
    assert!(client
        .change(
            &first,
            &key(1),
            Change::Admit {
                member: Member {
                    identity: key(3).public(),
                    endpoint: key(3).public(),
                    grant: String::new(),
                    profile_ciphertext: "new-encrypted-profile".into(),
                },
            }
        )
        .await
        .is_err());
    assert_eq!(
        client
            .refresh(&first)
            .await
            .unwrap()
            .directory()
            .unwrap()
            .head,
        second.directory().unwrap().head
    );
    assert!(second.accept(first.events.clone()).is_err());
    task.abort();
}

#[tokio::test]
async fn equal_members_invite_edit_and_revoke_over_http() {
    use fastdesk_workspace_sync::{client::Client, personal::*, profile::Profile};
    let folder = tempfile::tempdir().unwrap();
    let mut state = ServerState::new(crate::RelayServerSettings::default());
    state.device_groups = Some(Arc::new(
        Store::open(&folder.path().join("devices.json")).unwrap(),
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, crate::build_rendezvous_router(state))
            .await
            .unwrap();
    });
    let url = std::env::var("FD_LOOPBACK_TEST_PORT")
        .ok()
        .map(|v| format!("http://127.0.0.1:{}", v.parse::<u16>().unwrap()))
        .unwrap_or_else(|| format!("http://{address}"));
    let client = Client::new(reqwest::Client::new(), &url, "").unwrap();
    let meta = [39; 32];
    let a = key(16);
    let b = key(17);
    let c = key(18);
    let pc = Profile {
        name: "Computer".into(),
        platform: "windows".into(),
        can_host: true,
        ..Default::default()
    };
    let phone = Profile {
        name: "Phone".into(),
        platform: "ios".into(),
        ..Default::default()
    };
    let mut rep = client
        .create(root(&a, a.public(), &meta, &pc).unwrap())
        .await
        .unwrap();
    let cfg = Settings {
        passphrase: "mock-key".into(),
        device_group_id: rep.group_id.clone(),
        rendezvous_url: url,
        ..Default::default()
    };
    for (sender, recipient) in [(&a, &b), (&b, &c)] {
        let invite = Invitation::parse(&Invitation::create(&cfg, &meta).unwrap()).unwrap();
        let req = invite
            .request(recipient, recipient.public(), &phone)
            .unwrap();
        client.request_admission(&req).await.unwrap();
        let pending = client.pending(&rep.group_id).await.unwrap();
        let v = view(&rep, sender, &meta, &pending).unwrap();
        assert_eq!(v.requests.len(), 1);
        assert!(receive(&rep, recipient, recipient.public())
            .unwrap()
            .is_none());
        let row = &v.requests[0];
        let grant = Edit {
            target: row.identity.clone(),
            request_id: row.request_id.clone(),
            ..Default::default()
        };
        rep = edit(&client, &rep, sender, &cfg, &meta, "approve", grant)
            .await
            .unwrap();
        let saved = client.load(&rep.group_id).await.unwrap();
        assert_eq!(
            receive(&saved, recipient, recipient.public())
                .unwrap()
                .unwrap()
                .passphrase,
            cfg.passphrase
        );
    }
    let edit_name = Edit {
        target: a.public().to_string(),
        note: Some("Studio".into()),
        group: Some("Home".into()),
        favorite: Some(true),
        ..Default::default()
    };
    rep = edit(&client, &rep, &b, &cfg, &meta, "profile", edit_name)
        .await
        .unwrap();
    let saved = client.refresh(&rep).await.unwrap();
    let v = view(&saved, &c, &meta, &[]).unwrap();
    assert_eq!(v.members[0].profile.note, "Studio");
    assert_eq!(v.members[0].profile.group, "Home");
    let remove = Edit {
        target: a.public().to_string(),
        ..Default::default()
    };
    rep = edit(&client, &rep, &c, &cfg, &meta, "remove", remove)
        .await
        .unwrap();
    assert!(!view(&rep, &a, &meta, &[]).unwrap().admitted);
    assert_eq!(rep.directory().unwrap().members.len(), 2);
    task.abort();
}
