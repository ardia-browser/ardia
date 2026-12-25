#![cfg(feature = "post-quantum")]

use base64::prelude::{Engine, BASE64_STANDARD};
use crypto::Backend;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::Value;
use update_core::{
    verify_linux_manifest_hybrid, verify_linux_update, verify_linux_update_hybrid,
    verify_windows_update, verify_windows_update_hybrid, Channel, HybridKeys, HybridSignatures,
    PackageKind, UpdateCpu, UpdateError, WindowsCpu, MAX_MANIFEST_BYTES,
    MAX_WINDOWS_MANIFEST_BYTES, POST_QUANTUM_KEY_BYTES, POST_QUANTUM_SIGNATURE_BYTES,
    WINDOWS_PUBLISHED_UNDER,
};

const PLATFORMS: [&str; 2] = ["linux", "windows"];
const ML_DSA_KEY_BYTES: usize = 2592;
const ML_DSA_SIGNATURE_BYTES: usize = 4627;

struct Release {
    manifest: Vec<u8>,
    ed25519_key: [u8; 32],
    ed25519: Vec<u8>,
    post_quantum_key: [u8; POST_QUANTUM_KEY_BYTES],
    post_quantum: Vec<u8>,
}

fn raw_keys(pem: &str) -> Vec<u8> {
    pem.split("-----BEGIN PUBLIC KEY-----")
        .skip(1)
        .zip([ML_DSA_KEY_BYTES, POST_QUANTUM_KEY_BYTES - ML_DSA_KEY_BYTES])
        .flat_map(|(block, length)| {
            let body = block.split("-----END").next().unwrap();
            let der = BASE64_STANDARD
                .decode(body.split_whitespace().collect::<String>())
                .unwrap();
            der[der.len() - length..].to_vec()
        })
        .collect()
}

fn release(platform: &str) -> Release {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../import-core/tests/post-quantum-vectors.json"
    ))
    .unwrap();
    let manifest = vectors[platform]["manifest"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    let ed25519 = SigningKey::from_bytes(&[0x52; 32]);
    Release {
        ed25519_key: ed25519.verifying_key().to_bytes(),
        ed25519: ed25519.sign(&manifest).to_bytes().to_vec(),
        post_quantum_key: raw_keys(vectors["publicKey"].as_str().unwrap())
            .try_into()
            .unwrap(),
        post_quantum: BASE64_STANDARD
            .decode(vectors[platform]["signature"].as_str().unwrap())
            .unwrap(),
        manifest,
    }
}

impl Release {
    fn keys(&self) -> HybridKeys<'_> {
        HybridKeys {
            ed25519: &self.ed25519_key,
            post_quantum: &self.post_quantum_key,
        }
    }

    fn signatures(&self) -> HybridSignatures<'_> {
        HybridSignatures {
            ed25519: &self.ed25519,
            post_quantum: &self.post_quantum,
        }
    }

    fn linux_as(
        &self,
        version: &str,
        installed: &str,
        kind: PackageKind,
    ) -> Result<u64, UpdateError> {
        verify_linux_update_hybrid::<Backend>(
            self.keys(),
            &self.manifest,
            self.signatures(),
            version,
            installed,
            (UpdateCpu::X64, kind),
            Channel::Stable,
        )
        .map(|package| package.size)
    }

    fn windows_over(&self, current_build: u64) -> Result<u64, UpdateError> {
        verify_windows_update_hybrid::<Backend>(
            self.keys(),
            &self.manifest,
            self.signatures(),
            WINDOWS_PUBLISHED_UNDER,
            WindowsCpu::X64,
            current_build,
            Channel::Stable,
        )
        .map(|update| update.installer.bytes)
    }

    fn check(&self, platform: &str) -> Result<u64, UpdateError> {
        if platform == "windows" {
            return self.windows_over(59);
        }
        let update = self.linux_as("0.2.48", "0.2.47", PackageKind::Deb);
        let manifest = verify_linux_manifest_hybrid::<Backend>(
            self.keys(),
            &self.manifest,
            self.signatures(),
            UpdateCpu::X64,
        )
        .map(|manifest| manifest.package(PackageKind::Deb).unwrap().size);
        assert_eq!(update, manifest);
        update
    }
}

#[test]
fn a_release_signed_by_the_release_script_verifies() {
    for platform in PLATFORMS {
        assert_eq!(release(platform).check(platform), Ok(1000), "{platform}");
    }
}

#[test]
fn of_the_eight_combinations_only_three_valid_signatures_pass() {
    for platform in PLATFORMS {
        for broken in 0..8 {
            let mut release = release(platform);
            release.ed25519[10] ^= broken & 1;
            release.post_quantum[100] ^= broken >> 1 & 1;
            release.post_quantum[POST_QUANTUM_SIGNATURE_BYTES - 1] ^= broken >> 2;
            let want = if broken == 0 {
                Ok(1000)
            } else {
                Err(UpdateError::Signature)
            };
            assert_eq!(release.check(platform), want, "{platform} {broken:03b}");
        }
    }
}

#[test]
fn a_missing_or_foreign_part_is_refused() {
    type Break = fn(&mut Release);
    let breaks: [(&str, Break); 11] = [
        ("no Ed25519 signature", |release| release.ed25519.clear()),
        ("another Ed25519 key", |release| {
            release.ed25519_key = SigningKey::from_bytes(&[0x4f; 32])
                .verifying_key()
                .to_bytes()
        }),
        ("no post-quantum signature", |release| {
            release.post_quantum.clear()
        }),
        ("no ML-DSA signature", |release| {
            release.post_quantum.drain(..ML_DSA_SIGNATURE_BYTES);
        }),
        ("no SLH-DSA signature", |release| {
            release.post_quantum.truncate(ML_DSA_SIGNATURE_BYTES)
        }),
        ("a zeroed ML-DSA signature", |release| {
            release.post_quantum[..ML_DSA_SIGNATURE_BYTES].fill(0)
        }),
        ("a zeroed SLH-DSA signature", |release| {
            release.post_quantum[ML_DSA_SIGNATURE_BYTES..].fill(0)
        }),
        ("a byte too many", |release| release.post_quantum.push(0)),
        ("another ML-DSA key", |release| {
            release.post_quantum_key[40] ^= 1
        }),
        ("another SLH-DSA key", |release| {
            release.post_quantum_key[POST_QUANTUM_KEY_BYTES - 1] ^= 1
        }),
        ("a changed manifest", |release| {
            let at = release
                .manifest
                .windows(4)
                .position(|text| text == b"1000")
                .unwrap();
            release.manifest[at + 3] = b'1';
        }),
    ];
    for platform in PLATFORMS {
        for (name, apply) in breaks {
            let mut broken = release(platform);
            apply(&mut broken);
            assert_eq!(
                broken.check(platform),
                Err(UpdateError::Signature),
                "{platform}: {name}"
            );
        }
    }
}

#[test]
fn a_signature_counts_only_for_its_own_platform() {
    assert_eq!(
        release("linux").check("windows"),
        Err(UpdateError::Signature)
    );
    assert_eq!(
        release("windows").check("linux"),
        Err(UpdateError::Signature)
    );
}

#[test]
fn the_update_rules_still_apply() {
    let linux = release("linux");
    for (version, installed, kind, want) in [
        ("0.2.48", "0.2.48", PackageKind::Deb, UpdateError::NotNewer),
        ("0.2.49", "0.2.48", PackageKind::Deb, UpdateError::Manifest),
        ("0.2.48", "0.2.47", PackageKind::Tarball, UpdateError::Kind),
    ] {
        assert_eq!(linux.linux_as(version, installed, kind), Err(want));
    }
    assert_eq!(
        release("windows").windows_over(60),
        Err(UpdateError::NotNewer)
    );
    for (platform, limit) in PLATFORMS
        .into_iter()
        .zip([MAX_MANIFEST_BYTES, MAX_WINDOWS_MANIFEST_BYTES])
    {
        let mut release = release(platform);
        release.manifest.resize(limit + 1, b'x');
        assert_eq!(
            release.check(platform),
            Err(UpdateError::TooLarge),
            "{platform}"
        );
    }
}

#[test]
fn installed_apps_still_take_the_same_manifest_with_ed25519_alone() {
    let linux = release("linux");
    assert!(verify_linux_update::<Backend>(
        &linux.ed25519_key,
        &linux.manifest,
        &linux.ed25519,
        "0.2.48",
        "0.2.47",
        PackageKind::Deb,
        Channel::Stable,
    )
    .is_ok());
    let windows = release("windows");
    assert!(verify_windows_update::<Backend>(
        &windows.ed25519_key,
        &windows.manifest,
        &windows.ed25519,
        WINDOWS_PUBLISHED_UNDER,
        WindowsCpu::X64,
        59,
        Channel::Stable,
    )
    .is_ok());
}
