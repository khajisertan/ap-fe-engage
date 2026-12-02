//! Small native smoke checks, not a substitute for the upstream test suite.
use aws_lc_rs::{
    aead, digest,
    rand::{SecureRandom, SystemRandom},
};
use std::io;

pub fn check() -> io::Result<()> {
    step("sha256_begin");
    let failed = || io::Error::new(io::ErrorKind::Other, "aws_lc_self_test_failed");
    // SHA-256("abc"), FIPS 180-4 example vector.
    let expected = [
        0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22,
        0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00,
        0x15, 0xad,
    ];
    if digest::digest(&digest::SHA256, b"abc").as_ref() != expected {
        return Err(failed());
    }
    step("sha256_passed");
    // AES-128-GCM empty plaintext/AAD, zero key and nonce.
    // The fixed nonce is used only for this public test vector.
    step("aes_gcm_begin");
    let key = aead::UnboundKey::new(&aead::AES_128_GCM, &[0; 16]).map_err(|_| failed())?;
    let key = aead::LessSafeKey::new(key);
    let mut sealed = Vec::new();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key([0; 12]),
        aead::Aad::empty(),
        &mut sealed,
    )
    .map_err(|_| failed())?;
    if sealed
        != [
            0x58, 0xe2, 0xfc, 0xce, 0xfa, 0x7e, 0x30, 0x61, 0x36, 0x7f, 0x1d, 0x57, 0xa4, 0xe7,
            0x45, 0x5a,
        ]
    {
        return Err(failed());
    }
    step("aes_gcm_passed");
    // Exercise the configured entropy path without logging its bytes.
    // Success here is not an entropy-quality statistical test.
    step("random_begin");
    SystemRandom::new()
        .fill(&mut [0; 32])
        .map_err(|_| failed())?;
    step("random_passed");
    Ok(())
}

fn step(operation: &str) {
    crate::worker::log(
        "crypto_provider_self_test_step",
        serde_json::json!({"operation":operation}),
    );
}
