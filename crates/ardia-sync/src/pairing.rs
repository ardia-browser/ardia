use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use ardia_state::sync_engine::sync_core::SyncKeys;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use curve25519_dalek::constants::X25519_BASEPOINT;
use curve25519_dalek::montgomery::MontgomeryPoint;
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

pub fn x25519(scalar: &[u8; 32], u_coord: &[u8; 32]) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(MontgomeryPoint(*u_coord).mul_clamped(*scalar).to_bytes())
}

pub fn x25519_public(scalar: &[u8; 32]) -> [u8; 32] {
    X25519_BASEPOINT.mul_clamped(*scalar).to_bytes()
}

pub struct PairingKeypair {
    pub secret: Zeroizing<[u8; 32]>,
    pub public: [u8; 32],
}

pub fn generate_keypair() -> Result<PairingKeypair, String> {
    use ardia_crypto::Crypto as _;
    let mut secret = Zeroizing::new([0u8; 32]);
    ardia_crypto::Backend::fill_random(&mut *secret)
        .map_err(|_| "could not generate pairing key".to_owned())?;
    let public = x25519_public(&secret);
    Ok(PairingKeypair { secret, public })
}

fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn derive_pairing_key(
    shared: &[u8; 32],
    code: &str,
    slot_id: &str,
    opener_pub: &[u8; 32],
    joiner_pub: &[u8; 32],
) -> Zeroizing<[u8; 32]> {
    let norm = normalize_code(code);
    let mut salt = Vec::with_capacity(norm.len() + slot_id.len() + 64);
    salt.extend_from_slice(norm.as_bytes());
    salt.extend_from_slice(slot_id.as_bytes());
    salt.extend_from_slice(opener_pub);
    salt.extend_from_slice(joiner_pub);
    let hk = Hkdf::<Sha256>::new(Some(&salt), shared);
    let mut out = Zeroizing::new([0u8; 32]);
    let _ = hk.expand(b"ardia-sync-pair-cdk/v2", &mut *out);
    out
}

pub fn encode_pub(pk: &[u8; 32]) -> String {
    URL_SAFE_NO_PAD.encode(pk)
}

pub fn decode_pub(encoded: &str) -> Option<[u8; 32]> {
    URL_SAFE_NO_PAD.decode(encoded).ok()?.try_into().ok()
}

pub fn seal_sync_root_for_joiner(
    sync_root: &[u8; 32],
    opener: &PairingKeypair,
    joiner_pub: &[u8; 32],
    code: &str,
    slot_id: &str,
    chain_tag: &str,
    new_device_id: &str,
) -> Option<String> {
    use ardia_crypto::Crypto as _;
    let shared = x25519(&opener.secret, joiner_pub);
    if shared.iter().all(|&b| b == 0) {
        return None;
    }
    let key = derive_pairing_key(&shared, code, slot_id, &opener.public, joiner_pub);
    let cipher = Aes256Gcm::new_from_slice(&*key).ok()?;
    let mut nonce_bytes = [0u8; 12];
    ardia_crypto::Backend::fill_random(&mut nonce_bytes).ok()?;
    let aad = format!("{slot_id}:{chain_tag}");
    let mut plain = Zeroizing::new(Vec::with_capacity(32 + new_device_id.len()));
    plain.extend_from_slice(sync_root);
    plain.extend_from_slice(new_device_id.as_bytes());
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plain,
                aad: aad.as_bytes(),
            },
        )
        .ok()?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Some(URL_SAFE_NO_PAD.encode(out))
}

pub fn open_sync_root_from_opener(
    bundle_b64: &str,
    joiner: &PairingKeypair,
    opener_pub: &[u8; 32],
    code: &str,
    slot_id: &str,
    chain_tag: &str,
) -> Option<(Zeroizing<[u8; 32]>, String)> {
    let raw = URL_SAFE_NO_PAD.decode(bundle_b64).ok()?;
    if raw.len() < 12 + 32 + 16 {
        return None;
    }
    let shared = x25519(&joiner.secret, opener_pub);
    if shared.iter().all(|&b| b == 0) {
        return None;
    }
    let key = derive_pairing_key(&shared, code, slot_id, opener_pub, &joiner.public);
    let cipher = Aes256Gcm::new_from_slice(&*key).ok()?;
    let aad = format!("{slot_id}:{chain_tag}");
    let plain = Zeroizing::new(
        cipher
            .decrypt(
                Nonce::from_slice(&raw[..12]),
                Payload {
                    msg: &raw[12..],
                    aad: aad.as_bytes(),
                },
            )
            .ok()?,
    );
    if plain.len() <= 32 {
        return None;
    }
    let mut sync_root = Zeroizing::new([0u8; 32]);
    sync_root.copy_from_slice(&plain[..32]);
    let device_id = String::from_utf8(plain[32..].to_vec()).ok()?;
    if device_id.is_empty() || SyncKeys::from_relay_sync_root(&sync_root).chain_tag() != chain_tag {
        return None;
    }
    Some((sync_root, device_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> [u8; 32] {
        let mut out = [0u8; 32];
        for i in 0..32 {
            out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap();
        }
        out
    }

    #[test]
    fn x25519_matches_rfc7748_section_6_1_vectors() {
        let s1 = hex("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4");
        let u1 = hex("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c");
        let e1 = hex("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552");
        assert_eq!(*x25519(&s1, &u1), e1);

        let alice_sk = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        let alice_pk = hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
        let bob_sk = hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
        let bob_pk = hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
        let shared = hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
        assert_eq!(x25519_public(&alice_sk), alice_pk);
        assert_eq!(x25519_public(&bob_sk), bob_pk);
        assert_eq!(*x25519(&alice_sk, &bob_pk), shared);
        assert_eq!(*x25519(&bob_sk, &alice_pk), shared);
    }

    #[test]
    fn sync_root_pairing_round_trips_and_rejects_wrong_code_or_chain() {
        let opener = generate_keypair().unwrap();
        let joiner = generate_keypair().unwrap();
        let root = SyncKeys::derive_relay_sync_root(&[42u8; 32]);
        let chain = SyncKeys::from_relay_sync_root(&root).chain_tag().to_owned();
        let seal = |root: &[u8; 32], chain: &str| {
            seal_sync_root_for_joiner(
                root,
                &opener,
                &joiner.public,
                "AB34CD",
                "slot-1",
                chain,
                "dev-b",
            )
            .unwrap()
        };
        let open = |bundle: &str, code: &str, chain: &str| {
            open_sync_root_from_opener(bundle, &joiner, &opener.public, code, "slot-1", chain)
        };
        let bundle = seal(&root, chain.as_str());
        let (opened_root, opened_dev) = open(bundle.as_str(), "ab34cd", chain.as_str()).unwrap();
        assert_eq!(*opened_root, *root);
        assert_eq!(opened_dev, "dev-b");
        assert!(open(bundle.as_str(), "WRONG1", chain.as_str()).is_none());
        let other = SyncKeys::new(&[42u8; 32]).chain_tag().to_owned();
        assert!(
            open(
                seal(&root, other.as_str()).as_str(),
                "AB34CD",
                other.as_str()
            )
            .is_none()
        );
        assert!(
            open(
                seal(&[42u8; 32], chain.as_str()).as_str(),
                "AB34CD",
                chain.as_str()
            )
            .is_none()
        );
    }

    #[test]
    fn pairing_keys_use_the_v2_label() {
        let shared = [7u8; 32];
        let derived = derive_pairing_key(&shared, "ab-34", "slot", &[1u8; 32], &[2u8; 32]);
        let mut salt = b"AB34slot".to_vec();
        salt.extend_from_slice(&[1u8; 32]);
        salt.extend_from_slice(&[2u8; 32]);
        let mut expected = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&salt), &shared)
            .expand(b"ardia-sync-pair-cdk/v2", &mut expected)
            .unwrap();
        assert_eq!(*derived, expected);
    }
}
