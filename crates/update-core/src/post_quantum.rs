use crypto::Crypto;
use fips205::slh_dsa_shake_256s;
use fips205::traits::{SerDes, Verifier};
use libcrux_ml_dsa::ml_dsa_87::{self, MLDSA87Signature, MLDSA87VerificationKey};

use crate::{
    verify_linux_manifest, verify_linux_update_for, verify_windows_update, Channel, LinuxManifest,
    Package, PackageKind, UpdateCpu, UpdateError, WindowsCpu, WindowsUpdate, MAX_MANIFEST_BYTES,
    MAX_WINDOWS_MANIFEST_BYTES, PUBLIC_KEY_BYTES,
};

const ML_DSA_KEY_BYTES: usize = 2592;
const ML_DSA_SIGNATURE_BYTES: usize = 4627;

pub const POST_QUANTUM_KEY_BYTES: usize = ML_DSA_KEY_BYTES + slh_dsa_shake_256s::PK_LEN;
pub const POST_QUANTUM_SIGNATURE_BYTES: usize =
    ML_DSA_SIGNATURE_BYTES + slh_dsa_shake_256s::SIG_LEN;
pub const LINUX_CONTEXT: &[u8] = b"ardia-linux-update";
pub const WINDOWS_CONTEXT: &[u8] = b"ardia-windows-update";

#[derive(Debug, Clone, Copy)]
pub struct HybridKeys<'a> {
    pub ed25519: &'a [u8; PUBLIC_KEY_BYTES],
    pub post_quantum: &'a [u8; POST_QUANTUM_KEY_BYTES],
}

#[derive(Debug, Clone, Copy)]
pub struct HybridSignatures<'a> {
    pub ed25519: &'a [u8],
    pub post_quantum: &'a [u8],
}

fn ml_dsa_verifies(key: &[u8], context: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), Ok(signature)) = (key.try_into(), signature.try_into()) else {
        return false;
    };
    ml_dsa_87::portable::verify(
        &MLDSA87VerificationKey::new(key),
        message,
        context,
        &MLDSA87Signature::new(signature),
    )
    .is_ok()
}

fn slh_dsa_verifies(key: &[u8], context: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), Ok(signature)) = (key.try_into(), signature.try_into()) else {
        return false;
    };
    slh_dsa_shake_256s::PublicKey::try_from_bytes(key)
        .is_ok_and(|key| key.verify(message, &signature, context))
}

fn check(
    key: &[u8; POST_QUANTUM_KEY_BYTES],
    context: &[u8],
    limit: usize,
    manifest: &[u8],
    signature: &[u8],
) -> Result<(), UpdateError> {
    if manifest.len() > limit {
        return Err(UpdateError::TooLarge);
    }
    let (ml_dsa_key, slh_dsa_key) = key.split_at(ML_DSA_KEY_BYTES);
    let Some((ml_dsa, slh_dsa)) = signature.split_at_checked(ML_DSA_SIGNATURE_BYTES) else {
        return Err(UpdateError::Signature);
    };
    if ml_dsa_verifies(ml_dsa_key, context, manifest, ml_dsa)
        && slh_dsa_verifies(slh_dsa_key, context, manifest, slh_dsa)
    {
        Ok(())
    } else {
        Err(UpdateError::Signature)
    }
}

pub fn verify_linux_manifest_hybrid<'a, C: Crypto>(
    keys: HybridKeys,
    manifest: &'a [u8],
    signatures: HybridSignatures,
    cpu: UpdateCpu,
) -> Result<LinuxManifest<'a>, UpdateError> {
    check(
        keys.post_quantum,
        LINUX_CONTEXT,
        MAX_MANIFEST_BYTES,
        manifest,
        signatures.post_quantum,
    )?;
    verify_linux_manifest::<C>(keys.ed25519, manifest, signatures.ed25519, cpu)
}

pub fn verify_linux_update_hybrid<C: Crypto>(
    keys: HybridKeys,
    manifest: &[u8],
    signatures: HybridSignatures,
    version: &str,
    installed: &str,
    package: (UpdateCpu, PackageKind),
    channel: Channel,
) -> Result<Package, UpdateError> {
    check(
        keys.post_quantum,
        LINUX_CONTEXT,
        MAX_MANIFEST_BYTES,
        manifest,
        signatures.post_quantum,
    )?;
    verify_linux_update_for::<C>(
        keys.ed25519,
        manifest,
        signatures.ed25519,
        version,
        installed,
        package,
        channel,
    )
}

pub fn verify_windows_update_hybrid<'a, C: Crypto>(
    keys: HybridKeys,
    manifest: &'a [u8],
    signatures: HybridSignatures,
    published_under: &str,
    cpu: WindowsCpu,
    current_build: u64,
    channel: Channel,
) -> Result<WindowsUpdate<'a>, UpdateError> {
    check(
        keys.post_quantum,
        WINDOWS_CONTEXT,
        MAX_WINDOWS_MANIFEST_BYTES,
        manifest,
        signatures.post_quantum,
    )?;
    verify_windows_update::<C>(
        keys.ed25519,
        manifest,
        signatures.ed25519,
        published_under,
        cpu,
        current_build,
        channel,
    )
}

#[cfg(test)]
mod tests {
    use base64::prelude::{Engine, BASE64_STANDARD};
    use serde_json::Value;

    #[test]
    fn ml_dsa_answers_the_wycheproof_edge_cases() {
        let vectors: Value = serde_json::from_str(include_str!(
            "../../import-core/tests/ml-dsa-87-wycheproof.json"
        ))
        .unwrap();
        let bytes = |value: &Value| BASE64_STANDARD.decode(value.as_str().unwrap()).unwrap();
        for case in vectors["cases"].as_array().unwrap() {
            assert_eq!(
                super::ml_dsa_verifies(
                    &bytes(&case["publicKey"]),
                    &bytes(&case["context"]),
                    &bytes(&case["message"]),
                    &bytes(&case["signature"]),
                ),
                case["valid"].as_bool().unwrap(),
                "{} {}",
                case["id"],
                case["comment"]
            );
        }
    }
}
