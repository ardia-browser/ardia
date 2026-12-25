import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { COMPRESS_PRESETS, formatSavings, TARGET_SIZES, initialSecurityState, parsePageRange, sizeChange, targetBytes, utf8ByteLength, validateProtectForm } from "../src/security.ts";

test("formatSavings reports byte and percentage reductions accurately", () => {
  const s = formatSavings(1_048_576, 524_288);
  assert.equal(s.before, 1_048_576);
  assert.equal(s.after, 524_288);
  assert.equal(s.savedBytes, 524_288);
  assert.equal(s.savedPercent, 50);
  assert.equal(s.smaller, true);
  assert.equal(s.beforeLabel, "1 MB");
  assert.equal(s.afterLabel, "512 KB");
  assert.equal(s.savedLabel, "Saved 512 KB (50%)");
  assert.equal(s.label, "1 MB → 512 KB · Saved 512 KB (50%)");
});

test("formatSavings handles unchanged, larger, zero, and invalid inputs", () => {
  const same = formatSavings(2048, 2048);
  assert.equal(same.smaller, false);
  assert.equal(same.savedBytes, 0);
  assert.equal(same.savedPercent, 0);
  assert.equal(same.savedLabel, "Already optimal (0% change)");

  const larger = formatSavings(1000, 1250);
  assert.equal(larger.smaller, false);
  assert.equal(larger.savedBytes, -250);
  assert.equal(larger.savedPercent, -25);
  assert.equal(larger.savedLabel, "Larger by 250 B (+25%)");

  const zero = formatSavings(0, 0);
  assert.equal(zero.savedPercent, 0);
  assert.equal(zero.smaller, false);

  const bad = formatSavings(Number.NaN, -50);
  assert.equal(bad.before, 0);
  assert.equal(bad.after, 0);
  assert.equal(bad.savedBytes, 0);
});

test("validateProtectForm enforces password requirements, confirmation, and length limits", () => {
  const base = {
    allowPrint: true,
    allowCopy: true,
    allowModify: false,
    allowAnnotate: true,
  };

  const empty = validateProtectForm({ ...base, userPassword: "", ownerPassword: "" });
  assert.equal(empty.valid, false);
  assert.match(empty.error ?? "", /user password or an owner password/i);

  const mismatch = validateProtectForm({
    ...base,
    userPassword: "secret-password",
    confirmPassword: "other-password",
  });
  assert.equal(mismatch.valid, false);
  assert.match(mismatch.error ?? "", /do not match/i);

  const tooLong = validateProtectForm({
    ...base,
    userPassword: "a".repeat(128),
    confirmPassword: "a".repeat(128),
  });
  assert.equal(tooLong.valid, false);
  assert.match(tooLong.error ?? "", /127 bytes/i);

  const multiByteTooLong = validateProtectForm({
    ...base,
    userPassword: "é".repeat(64),
    confirmPassword: "é".repeat(64),
  });
  assert.equal(multiByteTooLong.valid, false);
});

test("validateProtectForm accepts valid passwords and surfaces helpful warnings", () => {
  const base = {
    allowPrint: true,
    allowCopy: false,
    allowModify: false,
    allowAnnotate: true,
  };

  const strong = validateProtectForm({
    ...base,
    userPassword: "correct-horse-battery",
    confirmPassword: "correct-horse-battery",
    ownerPassword: "separate-owner-secret",
  });
  assert.equal(strong.valid, true);
  assert.equal(strong.error, null);
  assert.deepEqual(strong.warnings, []);

  const shortSame = validateProtectForm({
    ...base,
    userPassword: "abc",
    confirmPassword: "abc",
    ownerPassword: "abc",
  });
  assert.equal(shortSame.valid, true);
  assert.equal(shortSame.warnings.length, 2);

  const ownerOnly = validateProtectForm({
    ...base,
    userPassword: "",
    confirmPassword: "",
    ownerPassword: "owner-only-secret",
  });
  assert.equal(ownerOnly.valid, true);
  assert.equal(ownerOnly.warnings.length, 1);
  assert.match(ownerOnly.warnings[0], /without a password/i);
});

test("compression presets describe all three levels cleanly", () => {
  assert.deepEqual(
    COMPRESS_PRESETS.map((p) => p.level),
    ["low", "recommended", "extreme"],
  );
  for (const preset of COMPRESS_PRESETS) {
    assert.ok(preset.title.length > 0);
    assert.ok(preset.subtitle.length > 0);
    assert.ok(preset.detail.length > 0);
    assert.ok(preset.dpi.length > 0);
  }
  assert.match(COMPRESS_PRESETS[0].detail, /lossless|without re-encoding/i);
  assert.match(COMPRESS_PRESETS[1].dpi, /150/);
  assert.match(COMPRESS_PRESETS[2].dpi, /72/);
});

test("parsePageRange parses 1-based ranges into deduplicated 0-based page indices", () => {
  assert.deepEqual(parsePageRange("1-3, 5, 2-4", 10), [0, 1, 2, 3, 4]);
  assert.deepEqual(parsePageRange(" 7 ", 10), [6]);
  assert.equal(parsePageRange("", 10), null);
  assert.equal(parsePageRange("0-2", 10), null);
  assert.equal(parsePageRange("5-3", 10), null);
  assert.equal(parsePageRange("1-11", 10), null);
  assert.equal(parsePageRange("1, a", 10), null);
  assert.equal(parsePageRange("1", 0), null);
});

test("initialSecurityState defaults cleanly and SecurityModal exposes all five tabs", () => {
  const state = initialSecurityState();
  assert.equal(state.tab, "compress");
  assert.equal(state.compressLevel, "recommended");
  assert.equal(state.ocrDpi, 300);
  assert.equal(state.ocrEmbed, true);
  assert.equal(state.allowPrint, true);
  assert.equal(state.allowCopy, true);
  assert.equal(state.allowModify, false);
  assert.equal(state.allowAnnotate, true);

  const repairState = initialSecurityState("repair");
  assert.equal(repairState.tab, "repair");

  const source = readFileSync(new URL("../src/components/SecurityModal.tsx", import.meta.url), "utf8");
  for (const label of ["Compress", "Repair", "OCR PDF", "Protect", "Unlock"]) {
    assert.ok(source.includes(`label: "${label}"`), `SecurityModal must define ${label} tab`);
  }
  assert.ok(source.includes("export function SecurityModal("));
});

test("password length counts UTF-8 bytes without TextEncoder", () => {
  const encoder = new TextEncoder();
  for (const text of ["", "secret", "pässwörd", "密码", "🔐key", "\u07ff\u0800\uffff", "\ud800", "a\udc00b"]) assert.equal(utf8ByteLength(text), encoder.encode(text).length, JSON.stringify(text));
  const form = { allowPrint: true, allowCopy: true, allowModify: false, allowAnnotate: true };
  assert.equal(validateProtectForm({ ...form, userPassword: "é".repeat(63) }).valid, true);
  assert.equal(validateProtectForm({ ...form, userPassword: "é".repeat(64) }).valid, false);
});

test("target sizes come from the pills or a typed size, and nonsense is refused", () => {
  assert.deepEqual(TARGET_SIZES.map((size) => size.label), ["500 KB", "1 MB", "2 MB", "5 MB", "10 MB", "25 MB"]);
  const typed = (targetText: string, targetUnit: "KB" | "MB" = "MB") => targetBytes({ targetPreset: null, targetText, targetUnit });
  assert.equal(targetBytes({ targetPreset: 512000, targetText: "9", targetUnit: "MB" }), 512000);
  assert.equal(typed("1.5"), 1572864);
  assert.equal(typed("1,5"), 1572864);
  assert.equal(typed("750", "KB"), 768000);
  for (const text of ["", "0", "-2", "abc", "1e9", "1.2.3", "99999"]) assert.equal(typed(text), null, text);
  assert.equal(typed("3", "KB"), null, "too small to hold a PDF");
});

test("a size change reads as a percentage", () => {
  assert.equal(sizeChange(1000, 250), "−75%");
  assert.equal(sizeChange(1000, 999), "−<1%");
  assert.equal(sizeChange(1000, 1000), "No smaller");
  assert.equal(sizeChange(0, 10), "No smaller");
});
