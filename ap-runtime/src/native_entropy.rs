//! Engage 2.0.0 SDK cryptographic random source.
//!
//! `nn::os::GenerateRandomBytes` delegates to TinyMT in the audited SDK and
//! must not be used for TLS. This API initializes the `csrng` service and
//! aborts on service failure; it never reports success with fallback bytes.
//! Static ABI audit: artifacts/ph03-aws-sdk-runtime-audit.json.
extern "C" {
    #[link_name = "\u{1}_ZN2nn6crypto36GenerateCryptographicallyRandomBytesEPvm"]
    fn generate_crypto_random_bytes(output: *mut u8, length: u64);
}

pub fn fill(output: &mut [u8]) -> Result<(), getrandom::Error> {
    if !output.is_empty() {
        unsafe { generate_crypto_random_bytes(output.as_mut_ptr(), output.len() as u64) };
    }
    Ok(())
}
