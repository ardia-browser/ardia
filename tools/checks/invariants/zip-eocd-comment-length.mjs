import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const ZIP_SOURCE = "crates/import-readers/src/zip.rs";
const ACCESS_SOURCE = "crates/app/src/plugins/v3/extension_access.rs";

function zipEocdViolations(source) {
  const code = production(source);
  const violations = [];
  const endRecord = functionBody(code, "end_record");
  if (!endRecord) {
    violations.push("missing end_record");
  } else {
    if (!/u16_at\(data,\s*i\s*\+\s*20\)\s*\.is_some_and\(\|len\|\s*usize::from\(len\)\s*==\s*data\.len\(\)\s*-\s*i\s*-\s*MIN_EOCD\)/.test(endRecord)) {
      violations.push("end_record must validate EOCD comment length against data tail");
    }
    if (!/\.find\(\|&i\|\s*has_directory\(data,\s*i\)\)/.test(endRecord)) {
      violations.push("end_record must prefer a candidate with has_directory");
    }
  }
  const hasDirectory = functionBody(code, "has_directory");
  if (!hasDirectory) {
    violations.push("missing has_directory");
  } else {
    if (!/0xFFFF/.test(hasDirectory) || !/0xFFFF_FFFF/.test(hasDirectory)) {
      violations.push("has_directory must treat ZIP64 sentinels as directory candidates");
    }
    if (!/\(offset as usize\)\s*<\s*eocd/.test(hasDirectory) || !/0x0201_4B50/.test(hasDirectory)) {
      violations.push("has_directory must verify central directory signature before eocd");
    }
  }
  const open = functionBody(code, "open");
  if (!open || !/end_record\(data\)/.test(open)) {
    violations.push("Archive::open must select EOCD via end_record(data)");
  }
  const openUnambiguous = functionBody(code, "open_unambiguous");
  if (!openUnambiguous) {
    violations.push("missing open_unambiguous");
  } else {
    if (!/has_zip64_locator\(file,\s*start\s*\+\s*eocd\)/.test(openUnambiguous)) {
      violations.push("open_unambiguous must check has_zip64_locator(file, start + eocd)");
    }
    if (!/!is_only_reading\(data,\s*eocd\)/.test(openUnambiguous)) {
      violations.push("open_unambiguous must check !is_only_reading(data, eocd)");
    }
  }
  const isOnlyReading = functionBody(code, "is_only_reading");
  if (!isOnlyReading) {
    violations.push("missing is_only_reading");
  } else {
    if (!/\.rposition\([\s\S]*==\s*EOCD\)/.test(isOnlyReading) || !/last\s*==\s*Some\(eocd\)/.test(isOnlyReading)) {
      violations.push("is_only_reading must verify selected EOCD is the last signature");
    }
    if (!/u32_at\(data,\s*eocd\s*\+\s*12\)\s*\.zip\(u32_at\(data,\s*eocd\s*\+\s*16\)\)\s*\.and_then\([\s\S]*checked_add/.test(isOnlyReading) || !/directory_end\s*==\s*Some\(eocd\)/.test(isOnlyReading)) {
      violations.push("is_only_reading must verify central directory ends at eocd with checked_add");
    }
  }
  const hasZip64Locator = functionBody(code, "has_zip64_locator");
  if (!hasZip64Locator) {
    violations.push("missing has_zip64_locator");
  } else {
    if (/\.windows\(/.test(hasZip64Locator)) {
      violations.push("has_zip64_locator must not scan the tail with windows()");
    }
    if (!/eocd\.checked_sub\(ZIP64_LOCATOR_LEN\)/.test(hasZip64Locator)) {
      violations.push("has_zip64_locator must check only the fixed slot before eocd");
    }
  }
  return violations;
}

function extensionAccessViolations(source) {
  const code = production(source);
  const violations = [];
  const permissions = functionBody(code, "permissions");
  if (!permissions) {
    violations.push("missing permissions");
    return violations;
  }
  if (/Archive::open\s*\(/.test(permissions)) {
    violations.push("permissions must not call Archive::open");
  }
  if (!/Archive::open_unambiguous\(\s*&bytes,\s*12\s*\+\s*length\s*\)/.test(permissions)) {
    violations.push("permissions must call Archive::open_unambiguous(&bytes, 12 + length)");
  }
  return violations;
}

const GOOD_ZIP = `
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
}
`;

const GOOD_ACCESS = `
pub fn permissions(path: &Path, crx: bool) -> Result<Vec<String>, String> {
    let text = if crx {
        let archive = crate::import_readers::zip::Archive::open_unambiguous(&bytes, 12 + length)?;
        String::from_utf8(archive.extract(entries[0])?).map_err(|error| error.to_string())?
    } else {
        super::staging::read_plugin_file(path, "manifest.json", MAX_MANIFEST_BYTES)?
    };
    Ok(vec![text])
}
`;

test("the ZIP EOCD invariant rejects missing comment-length, ambiguity, and CRX checks", () => {
  assert.deepEqual(zipEocdViolations(GOOD_ZIP), []);
  assert.deepEqual(extensionAccessViolations(GOOD_ACCESS), []);
  for (const [label, from, to, expected] of [
    [
      "missing comment-length check",
      "&& u16_at(data, i + 20).is_some_and(|len| usize::from(len) == data.len() - i - MIN_EOCD)",
      "",
      "end_record must validate EOCD comment length against data tail",
    ],
    [
      "missing has_directory preference",
      ".find(|&i| has_directory(data, i))",
      ".find(|_| false)",
      "end_record must prefer a candidate with has_directory",
    ],
    [
      "missing has_zip64_locator guard",
      "if has_zip64_locator(file, start + eocd) || !is_only_reading(data, eocd)",
      "if !is_only_reading(data, eocd)",
      "open_unambiguous must check has_zip64_locator(file, start + eocd)",
    ],
    [
      "missing is_only_reading guard",
      "if has_zip64_locator(file, start + eocd) || !is_only_reading(data, eocd)",
      "if has_zip64_locator(file, start + eocd)",
      "open_unambiguous must check !is_only_reading(data, eocd)",
    ],
    [
      "missing rposition check",
      "let last = data.windows(EOCD.len()).rposition(|bytes| bytes == EOCD);",
      "let last = Some(eocd);",
      "is_only_reading must verify selected EOCD is the last signature",
    ],
    [
      "missing directory_end check",
      "last == Some(eocd) && directory_end == Some(eocd)",
      "last == Some(eocd)",
      "is_only_reading must verify central directory ends at eocd with checked_add",
    ],
    [
      "tail scan with windows() in has_zip64_locator",
      "eocd.checked_sub(ZIP64_LOCATOR_LEN)\n        .and_then(|at| file.get(at..at + ZIP64_LOCATOR.len()))",
      "file.windows(ZIP64_LOCATOR.len()).find(|w| *w == ZIP64_LOCATOR)",
      "has_zip64_locator must not scan the tail with windows()",
    ],
    [
      "Archive::open bypassing end_record",
      "Self::read(data, end_record(data)?)",
      "Self::read(data, 0)",
      "Archive::open must select EOCD via end_record(data)",
    ],
  ]) {
    const mutated = GOOD_ZIP.replace(from, to);
    assert.notEqual(mutated, GOOD_ZIP, label);
    assert.ok(zipEocdViolations(mutated).includes(expected), `${label}: ${JSON.stringify(zipEocdViolations(mutated))}`);
  }
  const directOpen = GOOD_ACCESS.replace(
    "Archive::open_unambiguous(&bytes, 12 + length)",
    "Archive::open(&bytes[12 + length..])",
  );
  assert.ok(extensionAccessViolations(directOpen).includes("permissions must not call Archive::open"));
  const slicedHeader = GOOD_ACCESS.replace(
    "Archive::open_unambiguous(&bytes, 12 + length)",
    "Archive::open_unambiguous(&bytes[12 + length..], 0)",
  );
  assert.ok(
    extensionAccessViolations(slicedHeader).includes("permissions must call Archive::open_unambiguous(&bytes, 12 + length)"),
  );
});

test("zip::Archive validates EOCD comment lengths and CRX permission discovery uses open_unambiguous (#20262)", () => {
  assert.deepEqual(zipEocdViolations(read(ZIP_SOURCE)), []);
  assert.deepEqual(extensionAccessViolations(read(ACCESS_SOURCE)), []);
});
