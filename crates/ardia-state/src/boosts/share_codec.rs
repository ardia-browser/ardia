use std::collections::HashMap;

pub const MAX_SHARE_JSON_BYTES: usize = 200_000;

const MIN_MATCH: usize = 4;
const MAX_MATCH: usize = MIN_MATCH + 127;
const MAX_LITERALS: usize = 128;
const MAX_OFFSET: usize = 0xffff;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn flush_literals(out: &mut Vec<u8>, input: &[u8], start: &mut usize, end: usize) {
    while *start < end {
        let run = MAX_LITERALS.min(end - *start);
        out.push((run - 1) as u8);
        out.extend_from_slice(&input[*start..*start + run]);
        *start += run;
    }
}

pub fn compress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut seen: HashMap<[u8; 4], usize> = HashMap::new();
    let key_at = |i: usize| [input[i], input[i + 1], input[i + 2], input[i + 3]];
    let mut literal_start = 0;
    let mut i = 0;
    while i < input.len() {
        let mut length = 0;
        let mut offset = 0;
        if i + MIN_MATCH <= input.len()
            && let Some(&earlier) = seen.get(&key_at(i))
            && i - earlier <= MAX_OFFSET
        {
            while length < MAX_MATCH
                && i + length < input.len()
                && input[earlier + length] == input[i + length]
            {
                length += 1;
            }
            offset = i - earlier;
        }
        let step = if length >= MIN_MATCH { length } else { 1 };
        if step > 1 {
            flush_literals(&mut out, input, &mut literal_start, i);
            out.push(0x80 | (length - MIN_MATCH) as u8);
            out.push((offset >> 8) as u8);
            out.push((offset & 0xff) as u8);
            literal_start = i + length;
        }
        for k in i..i + step {
            if k + MIN_MATCH <= input.len() {
                seen.insert(key_at(k), k);
            }
        }
        i += step;
    }
    flush_literals(&mut out, input, &mut literal_start, input.len());
    out
}

pub fn decompress(input: &[u8]) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < input.len() {
        let token = input[i];
        i += 1;
        if token < 0x80 {
            let run = usize::from(token) + 1;
            if i + run > input.len() || out.len() + run > MAX_SHARE_JSON_BYTES {
                return None;
            }
            out.extend_from_slice(&input[i..i + run]);
            i += run;
        } else {
            let length = usize::from(token & 0x7f) + MIN_MATCH;
            if i + 2 > input.len() || out.len() + length > MAX_SHARE_JSON_BYTES {
                return None;
            }
            let offset = (usize::from(input[i]) << 8) | usize::from(input[i + 1]);
            i += 2;
            if offset < 1 || offset > out.len() {
                return None;
            }
            for _ in 0..length {
                out.push(out[out.len() - offset]);
            }
        }
    }
    Some(out)
}

pub fn to_base64_url(bytes: &[u8]) -> String {
    let mut text = String::new();
    for start in (0..bytes.len()).step_by(3) {
        let at = |k: usize| u32::from(bytes.get(start + k).copied().unwrap_or(0));
        let chunk = (at(0) << 16) | (at(1) << 8) | at(2);
        let chars = 4.min(bytes.len() - start + 1);
        for k in 0..chars {
            text.push(char::from(
                ALPHABET[((chunk >> (18 - 6 * k)) & 63) as usize],
            ));
        }
    }
    text
}

pub fn from_base64_url(text: &str) -> Option<Vec<u8>> {
    let symbols = text.as_bytes();
    if symbols.len() % 4 == 1 || !symbols.iter().all(|b| ALPHABET.contains(b)) {
        return None;
    }
    let value = |b: u8| ALPHABET.iter().position(|a| *a == b).unwrap_or(0) as u32;
    let mut bytes = Vec::new();
    for start in (0..symbols.len()).step_by(4) {
        let chars = 4.min(symbols.len() - start);
        let mut chunk = 0u32;
        for k in 0..4 {
            let six = if k < chars {
                value(symbols[start + k])
            } else {
                0
            };
            chunk = (chunk << 6) | six;
        }
        for k in 0..chars - 1 {
            bytes.push(((chunk >> (16 - 8 * k)) & 0xff) as u8);
        }
    }
    Some(bytes)
}
