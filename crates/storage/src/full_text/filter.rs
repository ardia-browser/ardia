const LINE_BYTES: usize = 64;
const LINE_BITS: u64 = 512;
const PROBES: u32 = 6;
const BITS_PER_KEY: usize = 14;
const MAX_LINES: usize = 1024;

pub struct TokenFilter {
    lines: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    line: u32,
    bits: u64,
}

impl Probe {
    #[must_use]
    pub const fn from_tag(tag: [u8; 16]) -> Self {
        let [a, b, c, d, e, f, g, h, i, j, k, l, ..] = tag;
        Self {
            line: u32::from_le_bytes([a, b, c, d]),
            bits: u64::from_le_bytes([e, f, g, h, i, j, k, l]),
        }
    }

    const fn line_of(self, lines: usize) -> usize {
        ((self.line as u64 * lines as u64) >> 32) as usize
    }

    fn mask(self) -> [u64; LINE_BYTES / 8] {
        let mut mask = [0u64; LINE_BYTES / 8];
        let mut bits = self.bits;
        for _ in 0..PROBES {
            let at = bits % LINE_BITS;
            bits >>= 9;
            if let Some(word) = mask.get_mut((at / 64) as usize) {
                *word |= 1 << (at % 64);
            }
        }
        mask
    }
}

impl TokenFilter {
    #[must_use]
    pub fn for_keys(keys: usize) -> Self {
        let lines = keys
            .saturating_mul(BITS_PER_KEY)
            .div_ceil(LINE_BYTES * 8)
            .clamp(1, MAX_LINES);
        Self {
            lines: vec![0; lines * LINE_BYTES],
        }
    }

    #[must_use]
    pub fn matching_everything() -> Self {
        Self {
            lines: vec![u8::MAX; LINE_BYTES],
        }
    }

    pub fn insert(&mut self, probe: Probe) {
        let start = probe.line_of(self.lines.len() / LINE_BYTES) * LINE_BYTES;
        let Some(line) = self.lines.get_mut(start..start + LINE_BYTES) else {
            return;
        };
        for (bytes, wanted) in line.as_chunks_mut::<8>().0.iter_mut().zip(probe.mask()) {
            for (byte, bit) in bytes.iter_mut().zip(wanted.to_le_bytes()) {
                *byte |= bit;
            }
        }
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.lines
    }
}

#[must_use]
pub fn may_contain(filter: &[u8], probe: Probe) -> bool {
    let start = probe.line_of(filter.len() / LINE_BYTES) * LINE_BYTES;
    filter.get(start..start + LINE_BYTES).is_none_or(|line| {
        line.as_chunks::<8>()
            .0
            .iter()
            .zip(probe.mask())
            .all(|(have, wanted)| u64::from_le_bytes(*have) & wanted == wanted)
    })
}
