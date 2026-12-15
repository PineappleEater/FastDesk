use sha2::{Digest, Sha256};

// SHA-256 fingerprints of the lowercase ASCII namespace ID and the two raw key byte arrays.
// All passphrases in these vectors are synthetic.
const VECTORS: [(&str, [&str; 3]); 2] = [
    (
        "FASTDESK-SYNTHETIC-KDF-V1",
        [
            "5d5a5b59d188d80b82fd20cd7117499d0b7843c7299e57dccf28f8ec0a1bba47",
            "a8f7e8df14ffeac1d8e22a15e504f7e09dfdfa1a0b3020b26c8296594a148e38",
            "6ec70d340f43e3bd5a54640bbafba58a2a2fbd35fe40eb563a33c3d9b681a2a5",
        ],
    ),
    (
        "FastDesk  synthetic v1 \u{00e9}",
        [
            "ea05331cc53fdf5c2b17f93969588027d8d1fe732134ad851c5d4ea090a9815e",
            "61a9e984b0e29fb229576eb53494ad821dc5be96e595666f1d1511acf85c6905",
            "50fabc419411cb67048e0d02eb3a41611d539c179d551ee6d20de6e3cc86c352",
        ],
    ),
];

type DerivedKeys = (String, [u8; 32], [u8; 32]);

pub fn assert_workspace_kdf_v1(derive: impl Fn(&str) -> Result<DerivedKeys, String>) {
    for (passphrase, expected) in VECTORS {
        let padded = format!(" \t\u{00a0}{passphrase}\u{3000}\r\n");
        for input in [passphrase, padded.as_str()] {
            let (namespace_id, meta_key, auth_key) = derive(input).unwrap();
            let outputs = [
                ("namespace ID", namespace_id.as_bytes()),
                ("metadata key", meta_key.as_slice()),
                ("tunnel authentication key", auth_key.as_slice()),
            ];
            for ((output, bytes), fingerprint) in outputs.into_iter().zip(expected) {
                assert_eq!(
                    hex::encode(Sha256::digest(bytes)),
                    fingerprint,
                    "v1 {output} drifted for {input:?}"
                );
            }
        }
    }

    for blank in ["", " \t\r\n", "\u{00a0}\u{3000}"] {
        assert!(derive(blank).is_err(), "v1 accepted blank input {blank:?}");
    }
}
