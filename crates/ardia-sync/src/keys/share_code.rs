use ardia_state::sync_engine::sync_core::{SyncKeys, base32_encode, phrase};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const SECRET_BYTES: usize = 16;
const CHECK_BYTES: usize = 4;
const CODE_CHARS: usize = (SECRET_BYTES + CHECK_BYTES) * 8 / 5;
const LONGEST_PASTE: usize = 256;
const PURPOSE: &[u8] = b"ardia-share/v1";

pub struct ShareKey(Zeroizing<[u8; SECRET_BYTES]>);

fn checksum(secret: &[u8]) -> [u8; CHECK_BYTES] {
    let digest = Sha256::new()
        .chain_update(PURPOSE)
        .chain_update(secret)
        .finalize();
    let mut check = [0; CHECK_BYTES];
    check.copy_from_slice(&digest[..CHECK_BYTES]);
    check
}

fn base32_value(c: char) -> Option<u64> {
    match c {
        'a'..='z' => Some(u64::from(c) - u64::from('a')),
        '2'..='7' => Some(u64::from(c) - u64::from('2') + 26),
        _ => None,
    }
}

impl ShareKey {
    pub fn from_secret(secret: &[u8]) -> Option<ShareKey> {
        let secret: [u8; SECRET_BYTES] = secret.try_into().ok()?;
        Some(ShareKey(Zeroizing::new(secret)))
    }

    pub fn random() -> Option<ShareKey> {
        ShareKey::from_secret(phrase::generate_entropy().ok()?.get(..SECRET_BYTES)?)
    }

    pub fn secret(&self) -> &[u8] {
        &self.0[..]
    }

    pub fn code(&self) -> Zeroizing<String> {
        let mut bytes = Zeroizing::new(self.0.to_vec());
        bytes.extend(checksum(&self.0[..]));
        let plain = Zeroizing::new(base32_encode(&bytes));
        let mut code = Zeroizing::new(String::with_capacity(CODE_CHARS + CODE_CHARS / 4));
        for (at, c) in plain.chars().enumerate() {
            if at > 0 && at.is_multiple_of(4) {
                code.push('-');
            }
            code.push(c);
        }
        code
    }

    pub fn parse(text: &str) -> Option<ShareKey> {
        if text.len() > LONGEST_PASTE {
            return None;
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(SECRET_BYTES + CHECK_BYTES));
        let (mut held, mut bits, mut seen) = (0u64, 0u32, 0usize);
        for c in text.chars().filter(|c| *c != '-' && !c.is_whitespace()) {
            held = (held << 5) | base32_value(c.to_ascii_lowercase())?;
            bits += 5;
            seen += 1;
            if bits >= 8 {
                bits -= 8;
                bytes.push(u8::try_from((held >> bits) & 0xff).ok()?);
                held &= (1 << bits) - 1;
            }
        }
        if seen != CODE_CHARS {
            return None;
        }
        let (secret, check) = bytes.split_at_checked(SECRET_BYTES)?;
        (check == checksum(secret)).then(|| ShareKey::from_secret(secret))?
    }

    pub fn keys(&self) -> SyncKeys {
        let mut entropy = Zeroizing::new(PURPOSE.to_vec());
        entropy.extend_from_slice(&self.0[..]);
        SyncKeys::new(&entropy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_survives_how_people_send_it_and_no_single_slip() {
        for seed in 0..64u8 {
            let key = ShareKey::from_secret(&[seed.wrapping_mul(37); SECRET_BYTES]).unwrap();
            let code = key.code();
            assert_eq!(code.len(), CODE_CHARS + CODE_CHARS / 4 - 1);
            let same =
                |text: &str| ShareKey::parse(text).is_some_and(|k| k.secret() == key.secret());
            assert!(same(&code) && same(&code.to_uppercase()));
            assert!(
                same(&code.replace('-', "")) && same(&format!("  {}\n", code.replace('-', " ")))
            );
            let plain: Vec<char> = code.chars().filter(|c| *c != '-').collect();
            for at in 0..plain.len() {
                let mut slip = plain.clone();
                slip[at] = if slip[at] == 'a' { 'b' } else { 'a' };
                assert!(ShareKey::parse(&slip.iter().collect::<String>()).is_none());
                let short: String = plain
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != at)
                    .map(|(_, c)| c)
                    .collect();
                assert!(ShareKey::parse(&short).is_none());
            }
        }
        for text in [
            "",
            "hello",
            "https://example.com/",
            "1111-1111",
            &"a".repeat(5000),
        ] {
            assert!(ShareKey::parse(text).is_none());
        }
    }

    #[test]
    fn a_share_never_uses_a_sync_chain() {
        let secret = [7; SECRET_BYTES];
        let share = ShareKey::from_secret(&secret).unwrap().keys();
        assert_ne!(share.chain_tag(), SyncKeys::new(&secret).chain_tag());
        let (one, two) = (ShareKey::random().unwrap(), ShareKey::random().unwrap());
        assert_ne!(one.secret(), two.secret());
    }
}
