//! Both independent workspaces check the same synthetic bytes, generated with
//! Python hashlib, argon2-cffi (v19) and blake3, independently of the Rust KDF.
use serde::Deserialize;

#[derive(Deserialize)]
struct Expected {
    namespace_id: String,
    meta_key: String,
    auth_key: String,
}

#[derive(Deserialize)]
struct Vector {
    input: String,
    v1: Option<Expected>,
    v2: Option<Expected>,
}

#[derive(Deserialize)]
struct Qr {
    uri: String,
    version: Option<u8>,
}

#[derive(Deserialize)]
struct Fixtures {
    vectors: Vec<Vector>,
    qr: Vec<Qr>,
}

pub fn check(
    keys: impl Fn(&str, u8) -> Result<(String, [u8; 32], [u8; 32]), String>,
    pairing: impl Fn(&str) -> Result<u8, String>,
) {
    let fixtures: Fixtures = serde_json::from_str(include_str!("workspace.json")).unwrap();
    for v in fixtures.vectors {
        for (version, expected) in [(1, v.v1), (2, v.v2)] {
            let result = keys(&v.input, version);
            if let Some(expected) = expected {
                let (ns, meta, auth) = result.unwrap();
                assert_eq!(ns, expected.namespace_id);
                assert_eq!(hex::encode(meta), expected.meta_key);
                assert_eq!(hex::encode(auth), expected.auth_key);
            } else {
                assert!(result.is_err());
            }
        }
    }
    for qr in fixtures.qr {
        assert_eq!(pairing(&qr.uri).ok(), qr.version);
    }
}
