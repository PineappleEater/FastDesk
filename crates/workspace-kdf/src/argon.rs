use argon2::{Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

/// Variable cost is for the standalone benchmark only. The public KDF pins all parameters.
pub fn derive_master(
    passphrase: &[u8],
    memory_kib: u32,
    iterations: u32,
    lanes: u32,
) -> Result<Zeroizing<[u8; 64]>, String> {
    let params = Params::new(memory_kib, iterations, lanes, Some(64))
        .map_err(|e| format!("invalid Argon2 parameters: {e}"))?;
    let mut master = Zeroizing::new([0; 64]);
    // The convenience API allocates the block matrix without wiping it on drop.
    let mut memory = Zeroizing::new(vec![argon2::Block::default(); params.block_count()]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(
            passphrase,
            b"fastdesk-zk-workspace-v2",
            &mut master[..],
            &mut memory[..],
        )
        .map_err(|e| format!("workspace derivation failed: {e}"))?;
    Ok(master)
}
