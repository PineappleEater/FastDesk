use fastdesk_mobile_core::crypto::derive_workspace_keys;

#[path = "support/workspace_kdf_v1.rs"]
mod vectors;

#[test]
fn workspace_kdf_v1_matches_fixed_vectors() {
    vectors::assert_workspace_kdf_v1(|passphrase| {
        derive_workspace_keys(passphrase).map(|keys| {
            (
                keys.namespace_id().to_owned(),
                *keys.meta_key(),
                *keys.auth_key(),
            )
        })
    });
}
