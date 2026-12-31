#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]
#![deny(unsafe_code)]

#[cfg(target_vendor = "apple")]
#[allow(unsafe_code)]
#[path = "platform/apple.rs"]
mod platform;

#[cfg(not(target_vendor = "apple"))]
use self::zero as erase;
#[cfg(target_vendor = "apple")]
use platform::erase;
use zeroize::Zeroizing;

pub const KEY_BYTES: usize = 32;
pub const NONCE_BYTES: usize = 12;
pub const TAG_BYTES: usize = 16;
pub const DIGEST_BYTES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoError {
    Authentication,
    Length,
    Random,
}

pub fn wipe(bytes: &mut [u8]) {
    erase(bytes);
}

fn zero(bytes: &mut [u8]) {
    zeroize::Zeroize::zeroize(bytes);
}

pub struct Wiping(pub Vec<u8>);

impl Drop for Wiping {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

pub trait Crypto {
    fn sha256(data: &[u8]) -> [u8; DIGEST_BYTES];

    fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; DIGEST_BYTES];

    fn hkdf_sha256(ikm: &[u8], salt: &[u8], info: &[u8], out: &mut [u8])
        -> Result<(), CryptoError>;

    fn aes256gcm_seal(
        key: &[u8; KEY_BYTES],
        nonce: &[u8; NONCE_BYTES],
        aad: &[u8],
        plain: &[u8],
    ) -> Result<Vec<u8>, CryptoError>;

    fn aes256gcm_open(
        key: &[u8; KEY_BYTES],
        nonce: &[u8; NONCE_BYTES],
        aad: &[u8],
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, CryptoError>;

    fn aes256gcm_seal_in_place(
        key: &[u8; KEY_BYTES],
        nonce: &[u8; NONCE_BYTES],
        aad: &[u8],
        buffer: &mut Vec<u8>,
        start: usize,
    ) -> Result<(), CryptoError> {
        let plain = buffer.get(start..).ok_or(CryptoError::Length)?;
        let sealed = Self::aes256gcm_seal(key, nonce, aad, plain)?;
        buffer.truncate(start);
        buffer.extend_from_slice(&sealed);
        Ok(())
    }

    fn aes256gcm_open_in_place(
        key: &[u8; KEY_BYTES],
        nonce: &[u8; NONCE_BYTES],
        aad: &[u8],
        buffer: &mut Vec<u8>,
    ) -> Result<(), CryptoError> {
        let plain = Self::aes256gcm_open(key, nonce, aad, buffer)?;
        buffer.clear();
        buffer.extend_from_slice(&plain);
        Ok(())
    }

    fn fill_random(out: &mut [u8]) -> Result<(), CryptoError>;

    #[cfg(feature = "ed25519")]
    fn ed25519_verify(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool;
}

#[cfg(feature = "rustcrypto")]
mod rustcrypto;

#[cfg(feature = "rustcrypto")]
pub use rustcrypto::RustCrypto;

#[cfg(feature = "boringssl")]
mod boringssl;

#[cfg(feature = "ed25519")]
mod small_order;

#[cfg(feature = "boringssl")]
pub use boringssl::BoringSsl;

#[cfg(feature = "boringssl")]
pub type Backend = BoringSsl;

#[cfg(all(feature = "rustcrypto", not(feature = "boringssl")))]
pub type Backend = RustCrypto;

#[cfg(not(any(feature = "rustcrypto", feature = "boringssl")))]
compile_error!(
    "ardia-crypto needs a backend: enable the `rustcrypto` feature, or `boringssl` inside Chromium's GN build"
);

#[cfg(test)]
mod tests {
    use super::*;

    struct DefaultInPlace;

    impl Crypto for DefaultInPlace {
        fn sha256(data: &[u8]) -> [u8; DIGEST_BYTES] {
            Backend::sha256(data)
        }

        fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; DIGEST_BYTES] {
            Backend::hmac_sha256(key, parts)
        }

        fn hkdf_sha256(
            ikm: &[u8],
            salt: &[u8],
            info: &[u8],
            out: &mut [u8],
        ) -> Result<(), CryptoError> {
            Backend::hkdf_sha256(ikm, salt, info, out)
        }

        fn aes256gcm_seal(
            key: &[u8; KEY_BYTES],
            nonce: &[u8; NONCE_BYTES],
            aad: &[u8],
            plain: &[u8],
        ) -> Result<Vec<u8>, CryptoError> {
            Backend::aes256gcm_seal(key, nonce, aad, plain)
        }

        fn aes256gcm_open(
            key: &[u8; KEY_BYTES],
            nonce: &[u8; NONCE_BYTES],
            aad: &[u8],
            sealed: &[u8],
        ) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
            Backend::aes256gcm_open(key, nonce, aad, sealed)
        }

        fn fill_random(out: &mut [u8]) -> Result<(), CryptoError> {
            Backend::fill_random(out)
        }

        #[cfg(feature = "ed25519")]
        fn ed25519_verify(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
            Backend::ed25519_verify(public_key, message, signature)
        }
    }

    fn check_seal_bounds<C: Crypto>() {
        for original in [b"".as_slice(), b"prefix"] {
            let mut buffer = original.to_vec();
            let end = original.len();
            assert_eq!(
                C::aes256gcm_seal_in_place(
                    &[0; KEY_BYTES],
                    &[0; NONCE_BYTES],
                    b"",
                    &mut buffer,
                    end + 1
                ),
                Err(CryptoError::Length)
            );
            assert_eq!(buffer, original);

            C::aes256gcm_seal_in_place(&[0; KEY_BYTES], &[0; NONCE_BYTES], b"", &mut buffer, end)
                .unwrap();
            assert_eq!(&buffer[..end], original);
            assert_eq!(buffer.len(), end + TAG_BYTES);
        }
    }

    #[test]
    fn default_seal_in_place_checks_start() {
        check_seal_bounds::<DefaultInPlace>();
    }

    #[cfg(feature = "rustcrypto")]
    #[test]
    fn rustcrypto_seal_in_place_checks_start() {
        check_seal_bounds::<RustCrypto>();
    }
}

#[cfg(kani)]
pub mod proofs;
