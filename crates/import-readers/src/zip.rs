use std::io::Read;

const MAX_ENTRIES: usize = 10_000;
const MAX_ENTRY_SIZE: usize = 1 << 30;
const MAX_EXPANDED: usize = 4 << 30;
const MAX_RATIO: usize = 200;
const RATIO_FLOOR: usize = 4 << 20;
const UNIX_HOST: u16 = 3;
const FILE_TYPE_MASK: u32 = 0o170000;
const SYMBOLIC_LINK: u32 = 0o120000;
const EOCD: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
const MIN_EOCD: usize = 22;
const ZIP64_LOCATOR: [u8; 4] = [0x50, 0x4B, 0x06, 0x07];
const ZIP64_LOCATOR_LEN: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    method: u16,
    compressed: usize,
    pub size: usize,
    crc: u32,
    data_offset: usize,
}

pub struct Archive<'a> {
    data: &'a [u8],
    pub entries: Vec<Entry>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn inflates_too_far(compressed: usize, size: usize) -> bool {
    size >= RATIO_FLOOR && size / compressed.max(1) > MAX_RATIO
}

pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.split('/').any(|part| part == "..")
}

fn has_directory(data: &[u8], eocd: usize) -> bool {
    let Some(((count, size), offset)) = u16_at(data, eocd + 10)
        .zip(u32_at(data, eocd + 12))
        .zip(u32_at(data, eocd + 16))
    else {
        return false;
    };
    let zip64 = count == 0xFFFF || size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF;
    let starts_before = (offset as usize) < eocd;
    zip64 || (count > 0 && starts_before && u32_at(data, offset as usize) == Some(0x0201_4B50))
}

fn local_data_offset(data: &[u8], local: usize) -> Result<usize, String> {
    let damaged = || "Damaged zip entry".to_owned();
    if local.checked_add(30).is_none_or(|end| end > data.len())
        || u32_at(data, local) != Some(0x0403_4B50)
    {
        return Err(damaged());
    }
    let name = usize::from(u16_at(data, local + 26).ok_or_else(damaged)?);
    let extra = usize::from(u16_at(data, local + 28).ok_or_else(damaged)?);
    Ok(local + 30 + name + extra)
}

fn end_record(data: &[u8]) -> Result<usize, String> {
    let not_zip = || "Not a zip file".to_owned();
    if data.len() < MIN_EOCD {
        return Err(not_zip());
    }
    let floor = data.len().saturating_sub(MIN_EOCD + 0xFFFF);
    let mut tails = (floor..=data.len() - MIN_EOCD).rev().filter(|&i| {
        data[i..i + 4] == EOCD
            && u16_at(data, i + 20).is_some_and(|len| usize::from(len) == data.len() - i - MIN_EOCD)
    });
    let last = tails.next().ok_or_else(not_zip)?;
    Ok(std::iter::once(last)
        .chain(tails)
        .find(|&i| has_directory(data, i))
        .unwrap_or(last))
}

fn is_only_reading(data: &[u8], eocd: usize) -> bool {
    let last = data.windows(EOCD.len()).rposition(|bytes| bytes == EOCD);
    let directory_end = u32_at(data, eocd + 12)
        .zip(u32_at(data, eocd + 16))
        .and_then(|(size, offset)| (size as usize).checked_add(offset as usize));
    last == Some(eocd) && directory_end == Some(eocd)
}

fn has_zip64_locator(file: &[u8], eocd: usize) -> bool {
    eocd.checked_sub(ZIP64_LOCATOR_LEN)
        .and_then(|at| file.get(at..at + ZIP64_LOCATOR.len()))
        == Some(ZIP64_LOCATOR.as_slice())
}

impl<'a> Archive<'a> {
    pub fn open(data: &'a [u8]) -> Result<Archive<'a>, String> {
        Self::read(data, end_record(data)?)
    }

    pub fn open_unambiguous(file: &'a [u8], start: usize) -> Result<Archive<'a>, String> {
        let data = file.get(start..).ok_or("Not a zip file")?;
        let eocd = end_record(data)?;
        if has_zip64_locator(file, start + eocd) || !is_only_reading(data, eocd) {
            return Err("The zip file can be read in more than one way".into());
        }
        Self::read(data, eocd)
    }

    fn read(data: &'a [u8], eocd: usize) -> Result<Archive<'a>, String> {
        let count = u16_at(data, eocd + 10).ok_or("Damaged zip file")?;
        let dir_size = u32_at(data, eocd + 12).ok_or("Damaged zip file")?;
        let dir_offset = u32_at(data, eocd + 16).ok_or("Damaged zip file")?;
        if count == 0xFFFF || dir_size == 0xFFFF_FFFF || dir_offset == 0xFFFF_FFFF {
            return Err("ZIP64 archives aren't supported".into());
        }
        if usize::from(count) > MAX_ENTRIES {
            return Err(format!("The zip file has more than {MAX_ENTRIES} entries"));
        }
        let mut entries = Vec::new();
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let mut expanded = 0usize;
        let mut offset = dir_offset as usize;
        let damaged_dir = || "Damaged zip directory".to_owned();
        for _ in 0..count {
            if offset.checked_add(46).is_none_or(|end| end > data.len())
                || u32_at(data, offset) != Some(0x0201_4B50)
            {
                return Err(damaged_dir());
            }
            let made_by = u16_at(data, offset + 4).ok_or_else(damaged_dir)?;
            let flags = u16_at(data, offset + 8).ok_or_else(damaged_dir)?;
            let method = u16_at(data, offset + 10).ok_or_else(damaged_dir)?;
            let crc = u32_at(data, offset + 16).ok_or_else(damaged_dir)?;
            let compressed = u32_at(data, offset + 20).ok_or_else(damaged_dir)? as usize;
            let size = u32_at(data, offset + 24).ok_or_else(damaged_dir)? as usize;
            let name_len = usize::from(u16_at(data, offset + 28).ok_or_else(damaged_dir)?);
            let extra_len = usize::from(u16_at(data, offset + 30).ok_or_else(damaged_dir)?);
            let comment_len = usize::from(u16_at(data, offset + 32).ok_or_else(damaged_dir)?);
            let external = u32_at(data, offset + 38).ok_or_else(damaged_dir)?;
            let local = u32_at(data, offset + 42).ok_or_else(damaged_dir)? as usize;
            let raw_name = data
                .get(offset + 46..offset + 46 + name_len)
                .ok_or_else(damaged_dir)?;
            let name = if flags & 0x800 != 0 {
                String::from_utf8_lossy(raw_name).into_owned()
            } else {
                raw_name.iter().map(|b| char::from(*b)).collect()
            };
            offset += 46 + name_len + extra_len + comment_len;
            let is_link =
                made_by >> 8 == UNIX_HOST && (external >> 16) & FILE_TYPE_MASK == SYMBOLIC_LINK;
            if flags & 0x1 != 0 || is_link || !is_safe_name(&name) {
                continue;
            }
            if size > MAX_ENTRY_SIZE || compressed > MAX_ENTRY_SIZE {
                return Err(format!(
                    "{name} in the zip file is over {} MB",
                    MAX_ENTRY_SIZE >> 20
                ));
            }
            if inflates_too_far(compressed, size) {
                return Err(format!(
                    "{name} in the zip file unpacks to more than {MAX_RATIO} times its size"
                ));
            }
            if method == 0 && compressed != size {
                return Err("Damaged zip entry".into());
            }
            expanded += size;
            if expanded > MAX_EXPANDED {
                return Err(format!(
                    "The zip file unpacks to more than {} MB",
                    MAX_EXPANDED >> 20
                ));
            }
            let start = local_data_offset(data, local)?;
            if start > data.len().saturating_sub(compressed) {
                return Err("Damaged zip entry".into());
            }
            ranges.push((local, start + compressed));
            entries.push(Entry {
                name,
                method,
                compressed,
                size,
                crc,
                data_offset: start,
            });
        }
        ranges.sort_unstable();
        if ranges.windows(2).any(|pair| pair[1].0 < pair[0].1) {
            return Err("Damaged zip file: its entries overlap".into());
        }
        Ok(Archive { data, entries })
    }

    pub fn extract(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        let body = self
            .data
            .get(entry.data_offset..entry.data_offset + entry.compressed)
            .ok_or("Damaged zip entry")?;
        let out = match entry.method {
            0 => body.to_vec(),
            8 => {
                let mut out = Vec::with_capacity(entry.size);
                flate2::read::DeflateDecoder::new(body)
                    .take(entry.size as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|_| format!("Couldn't inflate {}", entry.name))?;
                if out.len() != entry.size {
                    return Err(format!("Couldn't inflate {}", entry.name));
                }
                out
            }
            other => return Err(format!("Unsupported zip compression method {other}")),
        };
        let mut crc = flate2::Crc::new();
        crc.update(&out);
        if crc.sum() != entry.crc {
            return Err(format!("{} is damaged", entry.name));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    #[test]
    fn the_safari_export_zip_lists_and_extracts_its_files() {
        let data = std::fs::read(fixture("safari/Safari Export.zip")).unwrap();
        let archive = Archive::open(&data).unwrap();
        let names: Vec<&str> = archive.entries.iter().map(|e| e.name.as_str()).collect();
        assert!(
            names.iter().any(|n| n.ends_with("Bookmarks.html")),
            "{names:?}"
        );
        let html = archive
            .entries
            .iter()
            .find(|e| e.name.ends_with("Bookmarks.html"))
            .unwrap();
        let text = String::from_utf8(archive.extract(html).unwrap()).unwrap();
        assert!(text.contains("NETSCAPE-Bookmark-file"));
        let empty = std::fs::read(fixture("safari/not-an-export.zip")).unwrap();
        assert!(Archive::open(&empty).unwrap().entries.is_empty());
        assert_eq!(
            Archive::open(b"plain text, not a zip").err().as_deref(),
            Some("Not a zip file")
        );
    }

    #[test]
    fn names_cannot_escape_the_archive() {
        assert!(is_safe_name("Safari Export/History.json"));
        assert!(!is_safe_name("Safari Export/../../escape.csv"));
        assert!(!is_safe_name("/etc/passwd"));
        assert!(!is_safe_name("Safari Export\\..\\escape.csv"));
        assert!(!is_safe_name(""));
    }

    const DEFLATED: u16 = 8;
    const LINK_MODE: u32 = (SYMBOLIC_LINK | 0o777) << 16;

    #[derive(Clone)]
    struct Claim {
        name: String,
        host: u16,
        flags: u16,
        method: u16,
        crc: u32,
        compressed: usize,
        size: usize,
        mode: u32,
        local: usize,
    }

    fn claim(name: &str, compressed: usize, size: usize) -> Claim {
        Claim {
            name: name.into(),
            host: UNIX_HOST,
            flags: 0,
            method: DEFLATED,
            crc: 0,
            compressed,
            size,
            mode: 0,
            local: 0,
        }
    }

    fn put16(out: &mut Vec<u8>, value: usize) {
        out.extend(u16::try_from(value).unwrap().to_le_bytes());
    }

    fn put32(out: &mut Vec<u8>, value: usize) {
        out.extend(u32::try_from(value).unwrap().to_le_bytes());
    }

    fn local_entry(out: &mut Vec<u8>, body: &[u8]) -> usize {
        let at = out.len();
        put32(out, 0x0403_4B50);
        out.extend([0; 26]);
        out.extend(body);
        at
    }

    fn with_directory(mut out: Vec<u8>, claims: &[Claim]) -> Vec<u8> {
        let directory = out.len();
        for claim in claims {
            put32(&mut out, 0x0201_4B50);
            put16(&mut out, usize::from(claim.host << 8));
            put16(&mut out, 20);
            put16(&mut out, usize::from(claim.flags));
            put16(&mut out, usize::from(claim.method));
            put32(&mut out, 0);
            out.extend(claim.crc.to_le_bytes());
            put32(&mut out, claim.compressed);
            put32(&mut out, claim.size);
            put16(&mut out, claim.name.len());
            out.extend([0; 8]);
            out.extend(claim.mode.to_le_bytes());
            put32(&mut out, claim.local);
            out.extend(claim.name.as_bytes());
        }
        let size = out.len() - directory;
        put32(&mut out, 0x0605_4B50);
        out.extend([0; 6]);
        put16(&mut out, claims.len());
        put32(&mut out, size);
        put32(&mut out, directory);
        put16(&mut out, 0);
        out
    }

    fn sharing_one_body(body: usize, claims: &[Claim]) -> Vec<u8> {
        let mut out = Vec::new();
        local_entry(&mut out, &vec![0; body]);
        with_directory(out, claims)
    }

    fn refusal(data: &[u8]) -> Option<String> {
        Archive::open(data).err()
    }

    #[test]
    fn a_zip_holds_at_most_ten_thousand_entries() {
        let mut out = Vec::new();
        let mut claims: Vec<Claim> = (0..=MAX_ENTRIES)
            .map(|index| Claim {
                local: local_entry(&mut out, &[]),
                ..claim(&format!("{index}"), 0, 0)
            })
            .collect();
        assert_eq!(
            refusal(&with_directory(out.clone(), &claims)).as_deref(),
            Some("The zip file has more than 10000 entries")
        );
        claims.pop();
        let data = with_directory(out, &claims);
        assert_eq!(Archive::open(&data).unwrap().entries.len(), MAX_ENTRIES);
    }

    #[test]
    fn an_entry_over_a_gigabyte_is_refused_before_its_body_is_read() {
        for (compressed, size) in [
            (MAX_ENTRY_SIZE, MAX_ENTRY_SIZE + 1),
            (MAX_ENTRY_SIZE + 1, MAX_ENTRY_SIZE),
        ] {
            assert_eq!(
                refusal(&sharing_one_body(0, &[claim("big", compressed, size)])).as_deref(),
                Some("big in the zip file is over 1024 MB")
            );
        }
        let largest = claim("big", MAX_ENTRY_SIZE, MAX_ENTRY_SIZE);
        assert_eq!(
            refusal(&sharing_one_body(0, &[largest])).as_deref(),
            Some("Damaged zip entry")
        );
    }

    #[test]
    fn entries_that_together_unpack_past_four_gigabytes_are_refused() {
        let body = MAX_ENTRY_SIZE.div_ceil(MAX_RATIO);
        let mut claims = vec![claim("part", body, MAX_ENTRY_SIZE); MAX_EXPANDED / MAX_ENTRY_SIZE];
        assert_eq!(
            refusal(&sharing_one_body(body, &claims)).as_deref(),
            Some("Damaged zip file: its entries overlap")
        );
        claims.push(claim("last", 1, 1));
        assert_eq!(
            refusal(&sharing_one_body(body, &claims)).as_deref(),
            Some("The zip file unpacks to more than 4096 MB")
        );
    }

    #[test]
    fn an_entry_that_inflates_past_the_ratio_is_refused() {
        let least = RATIO_FLOOR.div_ceil(MAX_RATIO + 1);
        let at_the_limit = sharing_one_body(least, &[claim("bomb", least, RATIO_FLOOR)]);
        assert_eq!(Archive::open(&at_the_limit).unwrap().entries.len(), 1);
        for compressed in [0, 1, least - 1] {
            assert_eq!(
                refusal(&sharing_one_body(
                    least,
                    &[claim("bomb", compressed, RATIO_FLOOR)]
                ))
                .as_deref(),
                Some("bomb in the zip file unpacks to more than 200 times its size")
            );
        }
        let small = sharing_one_body(1, &[claim("small", 1, RATIO_FLOOR - 1)]);
        assert_eq!(Archive::open(&small).unwrap().entries.len(), 1);
    }

    #[test]
    fn links_encrypted_entries_and_unsafe_names_are_left_out() {
        let mut out = Vec::new();
        let claims = [
            Claim {
                mode: LINK_MODE,
                ..claim("link", 0, 0)
            },
            Claim {
                flags: 1,
                ..claim("encrypted", 0, 0)
            },
            claim("../escape", 0, 0),
            Claim {
                mode: LINK_MODE,
                host: 0,
                ..claim("dos", 0, 0)
            },
            claim("kept", 0, 0),
        ]
        .map(|claim| Claim {
            local: local_entry(&mut out, &[]),
            ..claim
        });
        let data = with_directory(out, &claims);
        let archive = Archive::open(&data).unwrap();
        let names: Vec<&str> = archive.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["dos", "kept"]);
    }

    #[test]
    fn eocd_comment_length_must_match_the_archive_tail() {
        let mut out = Vec::new();
        let body = b"ok";
        let mut crc = flate2::Crc::new();
        crc.update(body);
        let entry = Claim {
            local: local_entry(&mut out, body),
            method: 0,
            crc: crc.sum(),
            ..claim("note.txt", body.len(), body.len())
        };
        let base = with_directory(out, &[entry]);

        let with_comment = |comment: &[u8]| {
            let mut data = base.clone();
            let len_at = data.len() - 2;
            data[len_at..].copy_from_slice(&u16::try_from(comment.len()).unwrap().to_le_bytes());
            data.extend_from_slice(comment);
            data
        };

        let mut decoy_eocd = vec![0x50, 0x4B, 0x05, 0x06];
        decoy_eocd.extend_from_slice(&[0; 16]);
        decoy_eocd.extend_from_slice(&99u16.to_le_bytes());

        let empty_zip = with_directory(Vec::new(), &[]);
        assert!(Archive::open(&empty_zip).unwrap().entries.is_empty());
        let mut ends_in_empty_zip = b"comment ".to_vec();
        ends_in_empty_zip.extend_from_slice(&empty_zip);

        for comment in [
            b"plain archive comment".as_slice(),
            b"prefix PK\x05\x06 suffix".as_slice(),
            decoy_eocd.as_slice(),
            empty_zip.as_slice(),
            ends_in_empty_zip.as_slice(),
        ] {
            let data = with_comment(comment);
            let archive = Archive::open(&data).unwrap();
            assert_eq!(archive.entries.len(), 1);
            assert_eq!(archive.entries[0].name, "note.txt");
            assert_eq!(archive.extract(&archive.entries[0]), Ok(body.to_vec()));
        }

        let mut zip64_with_empty_comment = base.clone();
        let eocd_at = zip64_with_empty_comment.len() - MIN_EOCD;
        zip64_with_empty_comment[eocd_at + 12..eocd_at + 16]
            .copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        zip64_with_empty_comment[eocd_at + 20..]
            .copy_from_slice(&u16::try_from(empty_zip.len()).unwrap().to_le_bytes());
        zip64_with_empty_comment.extend_from_slice(&empty_zip);
        assert_eq!(
            refusal(&zip64_with_empty_comment).as_deref(),
            Some("ZIP64 archives aren't supported")
        );

        let mut trailing_garbage = base;
        trailing_garbage.extend_from_slice(b"trailing");
        assert_eq!(
            refusal(&trailing_garbage).as_deref(),
            Some("Not a zip file")
        );
    }

    #[test]
    fn an_archive_with_a_second_directory_is_refused_when_opened_unambiguously() {
        let stored = |out: &mut Vec<u8>, body: &[u8]| {
            let mut crc = flate2::Crc::new();
            crc.update(body);
            Claim {
                local: local_entry(out, body),
                method: 0,
                crc: crc.sum(),
                ..claim("manifest.json", body.len(), body.len())
            }
        };
        let ambiguous = Some("The zip file can be read in more than one way");
        let strict = |data: &[u8]| Archive::open_unambiguous(data, 0).err();
        let outer = br#"{"permissions":[]}"#;
        let inner = br#"{"permissions":["tabs"]}"#;

        let mut out = Vec::new();
        let shown = stored(&mut out, outer);
        let plain = with_directory(out, &[shown]);
        let archive = Archive::open_unambiguous(&plain, 0).unwrap();
        assert_eq!(archive.extract(&archive.entries[0]), Ok(outer.to_vec()));

        let mut two = plain.clone();
        let hidden = stored(&mut two, inner);
        two = with_directory(two, &[hidden]);
        let end = two.len();
        two[end - 2..].copy_from_slice(&1u16.to_le_bytes());
        let comment = u16::try_from(end - plain.len()).unwrap();
        two[plain.len() - 2..plain.len()].copy_from_slice(&comment.to_le_bytes());
        let archive = Archive::open(&two).unwrap();
        assert_eq!(archive.extract(&archive.entries[0]), Ok(outer.to_vec()));
        assert_eq!(strict(&two).as_deref(), ambiguous);

        let empty_zip = with_directory(Vec::new(), &[]);
        let mut with_empty_eocd_comment = plain.clone();
        with_empty_eocd_comment[plain.len() - 2..]
            .copy_from_slice(&u16::try_from(empty_zip.len()).unwrap().to_le_bytes());
        with_empty_eocd_comment.extend_from_slice(&empty_zip);
        let archive = Archive::open(&with_empty_eocd_comment).unwrap();
        assert_eq!(archive.extract(&archive.entries[0]), Ok(outer.to_vec()));
        assert_eq!(strict(&with_empty_eocd_comment).as_deref(), ambiguous);

        let eocd = plain.len() - MIN_EOCD;
        let mut shifted = plain.clone();
        shifted[eocd + 12] -= 1;
        assert!(Archive::open(&shifted).is_ok());
        assert_eq!(strict(&shifted).as_deref(), ambiguous);

        let mut comment_with_locator = plain.clone();
        let comment = b"comment PK\x06\x07";
        let comment_len = u16::try_from(comment.len()).unwrap();
        comment_with_locator[plain.len() - 2..].copy_from_slice(&comment_len.to_le_bytes());
        comment_with_locator.extend_from_slice(comment);
        let archive = Archive::open_unambiguous(&comment_with_locator, 0).unwrap();
        assert_eq!(archive.extract(&archive.entries[0]), Ok(outer.to_vec()));

        let mut at_locator_slot = Vec::new();
        let mut fake_locator_name = stored(&mut at_locator_slot, outer);
        fake_locator_name.name = "PK\x06\x07aaaaaaaaaaaaaaaa".into();
        let with_locator_before_eocd = with_directory(at_locator_slot, &[fake_locator_name]);
        assert!(Archive::open(&with_locator_before_eocd).is_ok());
        assert_eq!(strict(&with_locator_before_eocd).as_deref(), ambiguous);

        for (header, body, expected) in [
            (b"Cr24".as_slice(), plain.as_slice(), None),
            (ZIP64_LOCATOR.as_slice(), plain.as_slice(), None),
            (
                &[ZIP64_LOCATOR.as_slice(), &[0; 16]].concat(),
                &empty_zip,
                ambiguous,
            ),
        ] {
            let file = [header, body].concat();
            assert_eq!(
                Archive::open_unambiguous(&file, header.len())
                    .err()
                    .as_deref(),
                expected
            );
        }

        assert_eq!(
            Archive::open_unambiguous(&plain, plain.len() + 1)
                .err()
                .as_deref(),
            Some("Not a zip file")
        );
    }

    #[test]
    fn an_entry_never_extracts_to_more_or_other_than_it_claimed() {
        let text = vec![b'a'; 4096];
        let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
        std::io::Write::write_all(&mut encoder, &text).unwrap();
        let body = encoder.finish().unwrap();
        let mut crc = flate2::Crc::new();
        crc.update(&text);
        let honest = Claim {
            crc: crc.sum(),
            ..claim("text", body.len(), text.len())
        };
        let extracted = |claim: Claim| {
            let mut out = Vec::new();
            local_entry(&mut out, &body);
            let data = with_directory(out, &[claim]);
            let archive = Archive::open(&data).unwrap();
            archive.extract(&archive.entries[0])
        };
        assert_eq!(extracted(honest.clone()), Ok(text.clone()));
        for size in [text.len() - 1, text.len() + 1] {
            assert_eq!(
                extracted(Claim {
                    size,
                    ..honest.clone()
                }),
                Err("Couldn't inflate text".into())
            );
        }
        assert_eq!(
            extracted(Claim {
                crc: !honest.crc,
                ..honest
            }),
            Err("text is damaged".into())
        );
    }
}
