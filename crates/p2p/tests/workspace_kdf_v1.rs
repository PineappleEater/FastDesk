use fastdesk_p2p::crypto::derive_workspace_keys;

#[path = "../../../apps/mobile/rust-core/tests/support/workspace_kdf_v1.rs"]
mod vectors;

#[test]
fn workspace_kdf_v1_matches_fixed_vectors() {
    vectors::assert_workspace_kdf_v1(|passphrase| {
        derive_workspace_keys(passphrase)
            .map(|keys| (keys.namespace_id.clone(), keys.meta_key, keys.auth_key))
    });
}
