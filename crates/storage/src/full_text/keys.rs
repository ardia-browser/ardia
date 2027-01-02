use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use browsing::history_index::{IndexKey, host_suffixes, lookup_keys, put_text, take_text};
use crypto::{Backend, Crypto, KEY_BYTES, NONCE_BYTES};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

use super::filter::Probe;
use crate::error::{Result, StorageError};

pub const TAG_BYTES: usize = 16;
pub const HASH_BYTES: usize = 32;
const ENVELOPE_VERSION: u8 = 2;

pub type Tag = [u8; TAG_BYTES];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealedPart {
    Head = 1,
    Body = 2,
}

#[must_use]
pub fn build_aad(profile: &Tag, url: &Tag, part: SealedPart) -> [u8; 2 + TAG_BYTES * 2] {
    let mut aad = [0u8; 2 + TAG_BYTES * 2];
    aad[0] = ENVELOPE_VERSION;
    aad[1] = part as u8;
    aad[2..2 + TAG_BYTES].copy_from_slice(profile);
    aad[2 + TAG_BYTES..].copy_from_slice(url);
    aad
}

pub struct DerivedKeys {
    enc: LessSafeKey,
    tok: Hmac<Sha256>,
}

impl DerivedKeys {
    pub fn derive(master: &[u8; KEY_BYTES], salt: &[u8]) -> Result<Self> {
        let mut enc = Zeroizing::new([0u8; KEY_BYTES]);
        let mut tok = Zeroizing::new([0u8; KEY_BYTES]);
        Backend::hkdf_sha256(master, salt, b"ardia.history-index.enc.v1", &mut *enc)
            .map_err(|_| StorageError::Crypto)?;
        Backend::hkdf_sha256(master, salt, b"ardia.history-index.tok.v1", &mut *tok)
            .map_err(|_| StorageError::Crypto)?;
        let enc = UnboundKey::new(&AES_256_GCM, &*enc).map_err(|_| StorageError::Crypto)?;
        let tok = <Hmac<Sha256> as Mac>::new_from_slice(&*tok).map_err(|_| StorageError::Crypto)?;
        Ok(Self {
            enc: LessSafeKey::new(enc),
            tok,
        })
    }

    fn mac(&self, parts: &[&[u8]]) -> [u8; HASH_BYTES] {
        let mut mac = self.tok.clone();
        for part in parts {
            mac.update(part);
        }
        mac.finalize().into_bytes().into()
    }

    fn tag(&self, domain: &[u8], value: &[u8]) -> Tag {
        let mut out = [0u8; TAG_BYTES];
        out.copy_from_slice(&self.mac(&[domain, value])[..TAG_BYTES]);
        out
    }

    #[must_use]
    pub fn profile(&self, profile: &str) -> Tag {
        self.tag(b"p:", profile.as_bytes())
    }

    #[must_use]
    pub fn url(&self, url: &str) -> Tag {
        self.tag(b"u:", url.as_bytes())
    }

    #[must_use]
    pub fn content(&self, head: &[u8], body: &[u8]) -> [u8; HASH_BYTES] {
        self.mac(&[b"c:", &Backend::sha256(head), &Backend::sha256(body)])
    }

    #[must_use]
    pub fn host_probe(&self, domain: &str) -> Probe {
        Probe::from_tag(self.tag(b"h:", domain.as_bytes()))
    }

    pub fn host_probes(&self, host: &str, mut each: impl FnMut(Probe)) {
        for suffix in host_suffixes(host) {
            each(self.host_probe(suffix));
        }
    }

    #[must_use]
    pub fn key_probe(&self, key: IndexKey<'_>) -> Probe {
        Probe::from_tag(self.tag(kind_domain(key.kind()), key.text().as_bytes()))
    }

    #[must_use]
    pub fn term_probes(&self, terms: &[String]) -> Vec<Probe> {
        terms
            .iter()
            .flat_map(|term| lookup_keys(term))
            .map(|key| self.key_probe(key))
            .collect()
    }

    pub fn seal(&self, aad: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0u8; NONCE_BYTES];
        Backend::fill_random(&mut nonce).map_err(|_| StorageError::Crypto)?;
        let mut sealed = Vec::with_capacity(NONCE_BYTES + plain.len() + crypto::TAG_BYTES);
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(plain);
        let text = sealed.get_mut(NONCE_BYTES..).ok_or(StorageError::Crypto)?;
        let tag = self
            .enc
            .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), text)
            .map_err(|_| StorageError::Crypto)?;
        sealed.extend_from_slice(tag.as_ref());
        Ok(sealed)
    }

    pub fn open<'a>(&self, aad: &[u8], sealed: &[u8], plain: &'a mut Plain) -> Result<&'a [u8]> {
        let (nonce, sealed) = sealed
            .split_first_chunk::<NONCE_BYTES>()
            .ok_or(StorageError::Crypto)?;
        plain.0.clear();
        plain.0.extend_from_slice(sealed);
        self.enc
            .open_in_place(
                Nonce::assume_unique_for_key(*nonce),
                Aad::from(aad),
                &mut plain.0,
            )
            .map(|text| &*text)
            .map_err(|_| StorageError::Crypto)
    }
}

pub struct Plain(Zeroizing<Vec<u8>>);

impl Plain {
    #[must_use]
    pub fn with_room(bytes: usize) -> Self {
        Self(Zeroizing::new(Vec::with_capacity(bytes)))
    }
}

const fn kind_domain(kind: u8) -> &'static [u8] {
    match kind {
        b'w' => b"t:w:",
        b'g' => b"t:g:",
        _ => b"t:p:",
    }
}

pub struct Head<'a> {
    pub url: &'a str,
    pub source: Option<&'a str>,
    pub title: &'a str,
}

impl<'a> Head<'a> {
    #[must_use]
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::new());
        put_text(&mut out, self.url);
        put_text(&mut out, self.source.unwrap_or_default());
        put_text(&mut out, self.title);
        out
    }

    pub fn decode(mut bytes: &'a [u8]) -> Result<Self> {
        let mut next = || take_text(&mut bytes).ok_or(StorageError::Crypto);
        let (url, source, title) = (next()?, next()?, next()?);
        Ok(Self {
            url,
            source: (!source.is_empty()).then_some(source),
            title,
        })
    }
}
