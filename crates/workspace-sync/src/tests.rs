use super::*;

fn key(n: u8) -> SecretKey {
    SecretKey::from_bytes(&[n; 32])
}

fn start() -> (SecretKey, Vec<Event>, Directory) {
    let owner = key(1);
    let event = Directory::create(&owner, "aa".repeat(32), "encrypted-profile".into()).unwrap();
    let history = vec![event];
    let state = Directory::verify(&history[0].id().unwrap(), &history, None).unwrap();
    (owner, history, state)
}

fn member(n: u8) -> Member {
    Member {
        identity: key(n).public(),
        endpoint: key(n).public(),
        grant: String::new(),
        profile_ciphertext: format!("encrypted-profile-{n}"),
    }
}

fn commit(state: &mut Directory, history: &mut Vec<Event>, author: &SecretKey, change: Change) {
    let event = state.propose(author, change).unwrap();
    state.apply(&event).unwrap();
    history.push(event);
}

#[test]
fn all_members_can_manage_offline_members() {
    let (owner, mut history, mut state) = start();
    commit(
        &mut state,
        &mut history,
        &owner,
        Change::Admit { member: member(2) },
    );
    commit(
        &mut state,
        &mut history,
        &key(2),
        Change::Admit { member: member(3) },
    );
    commit(
        &mut state,
        &mut history,
        &key(3),
        Change::SetProfile {
            identity: key(3).public(),
            ciphertext: "new encrypted note".into(),
        },
    );
    commit(
        &mut state,
        &mut history,
        &key(2),
        Change::Remove {
            identity: owner.public(),
        },
    );
    let replayed =
        Directory::verify(&state.id, &history, Some((state.sequence, &state.head))).unwrap();
    assert_eq!(replayed.members, state.members);
    assert_eq!(replayed.sequence, 5);
    assert!(!replayed.members.contains_key(&owner.public()));
}

#[test]
fn admission_and_reentry_require_an_existing_device() {
    let (owner, mut history, mut state) = start();
    let admission = Change::Admit { member: member(2) };
    assert!(state.propose(&key(2), admission.clone()).is_err());
    commit(&mut state, &mut history, &owner, admission.clone());
    commit(
        &mut state,
        &mut history,
        &key(2),
        Change::Admit { member: member(3) },
    );
    commit(
        &mut state,
        &mut history,
        &key(3),
        Change::SetProfile {
            identity: owner.public(),
            ciphertext: "shared update".into(),
        },
    );
    commit(
        &mut state,
        &mut history,
        &owner,
        Change::Remove {
            identity: key(2).public(),
        },
    );
    assert!(state.propose(&key(2), admission.clone()).is_err());
    assert!(state
        .propose(
            &key(2),
            Change::SetProfile {
                identity: key(2).public(),
                ciphertext: "restored".into(),
            }
        )
        .is_err());
    // Re-approval by an existing device is intentional and remains possible.
    commit(&mut state, &mut history, &owner, admission);
}

#[test]
fn removing_oneself_is_rejected_without_changing_the_head() {
    let (owner, _, state) = start();
    for change in [Change::Remove {
        identity: owner.public(),
    }] {
        assert!(state.propose(&owner, change).is_err());
    }
    assert_eq!(state.sequence, 1);
    assert_eq!(state.members.len(), 1);
}

#[test]
fn concurrent_writes_and_old_snapshots_cannot_replace_accepted_state() {
    let (owner, mut history, mut state) = start();
    let stale = state
        .propose(&owner, Change::Admit { member: member(3) })
        .unwrap();
    let first_head = state.head.clone();
    commit(
        &mut state,
        &mut history,
        &owner,
        Change::Admit { member: member(2) },
    );
    let accepted_head = state.head.clone();
    assert!(state.apply(&stale).is_err());
    assert_eq!(state.head, accepted_head);
    assert!(!state.members.contains_key(&key(3).public()));
    assert!(Directory::verify(&state.id, &history[..1], Some((2, &accepted_head))).is_err());
    let fork = vec![history[0].clone(), stale];
    assert!(Directory::verify(&state.id, &fork, Some((2, &accepted_head))).is_err());
    assert!(Directory::verify(&state.id, &history, Some((1, &first_head))).is_ok());
}

#[test]
fn root_signature_and_profile_limits_are_checked() {
    let (owner, history, state) = start();
    let mut modified = history.clone();
    modified[0].version = 2;
    assert!(Directory::verify(&state.id, &modified, None).is_err());
    let mut modified = history.clone();
    modified[0].change = Change::Remove {
        identity: owner.public(),
    };
    assert!(Directory::verify(&state.id, &modified, None).is_err());
    let other = Directory::create(&key(4), "bb".repeat(32), "other profile".into()).unwrap();
    assert!(Directory::verify(&state.id, &[other], None).is_err());
    assert!(state
        .propose(
            &owner,
            Change::SetProfile {
                identity: owner.public(),
                ciphertext: "x".repeat(MAX_PROFILE_BYTES + 1),
            }
        )
        .is_err());
    assert!(state
        .propose(
            &owner,
            Change::Admit {
                member: Member {
                    endpoint: owner.public(),
                    ..member(3)
                },
            }
        )
        .is_err());
    assert!(Directory::verify(&state.id, &[], None).is_err());
}

#[test]
fn invitation_is_pending_then_a_peer_can_remove_the_creator() {
    use crate::{client::Replica, personal::*, policy::Policy, profile::Profile};
    let a = key(1);
    let b = key(2);
    let meta = [7; 32];
    let device = Profile {
        name: "Mac".into(),
        ..Default::default()
    };
    let root = Replica::from_root(root(&a, a.public(), &meta, &device).unwrap()).unwrap();
    let cfg = Settings {
        passphrase: "secret-do-not-expose".into(),
        device_group_id: root.group_id.clone(),
        ..Default::default()
    };
    let code = Invitation::create(&cfg, &meta).unwrap();
    assert!(!decode::<serde_json::Value>(&code)
        .unwrap()
        .to_string()
        .contains(&cfg.passphrase));
    let req = Invitation::parse(&code)
        .unwrap()
        .request(&b, b.public(), &device)
        .unwrap();
    assert!(receive(&root, &b, b.public()).unwrap().is_none());
    assert!(approve(&req, &cfg, &[3; 32]).is_err());
    assert_eq!(
        view(&root, &a, &meta, &[req.clone()])
            .unwrap()
            .requests
            .len(),
        1
    );
    let mut live = root.clone();
    live.events.push(
        live.directory()
            .unwrap()
            .propose(&a, approve(&req, &cfg, &meta).unwrap())
            .unwrap(),
    );
    assert_eq!(
        receive(&live, &b, b.public()).unwrap().unwrap().passphrase,
        cfg.passphrase
    );
    assert!(receive(&live, &b, a.public()).is_err());
    let host = Policy::new(
        root.group_id.clone(),
        std::time::Duration::from_secs(90),
        a.public().to_string(),
    );
    host.accept(&live).unwrap();
    assert!(host.permits(&b.public().to_string()));
    let (backup, save) = backup(&cfg).unwrap();
    live.events
        .push(live.directory().unwrap().propose(&b, save).unwrap());
    let (_, restore_key) = restore(&backup).unwrap();
    let recover_change = recover(&key(3), key(3).public(), &meta, &device).unwrap();
    let mut restored = live.clone();
    restored.events.push(
        live.directory()
            .unwrap()
            .propose(&restore_key, recover_change.clone())
            .unwrap(),
    );
    assert_eq!(restored.directory().unwrap().members.len(), 1);
    assert!(restored
        .directory()
        .unwrap()
        .propose(&restore_key, recover_change.clone())
        .is_err());
    live.events.push(
        live.directory()
            .unwrap()
            .propose(
                &b,
                Change::Remove {
                    identity: a.public(),
                },
            )
            .unwrap(),
    );
    host.accept(&live).unwrap();
    assert!(!host.permits(&b.public().to_string()));
    assert!(host.accept(&root).is_err());
    assert!(live
        .directory()
        .unwrap()
        .propose(&restore_key, recover_change)
        .is_err());
}
