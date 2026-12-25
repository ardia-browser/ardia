import { Icon } from "ardia/widgets";
import { bytes, middleTruncate } from "../look.ts";
import { COMPRESS_PRESETS, TARGET_SIZES, formatSavings, parsePageRange, sizeChange, targetBytes, validateProtectForm } from "../security.ts";
import type { CompressLevel, CompressResult, OcrDocumentResult, OcrDpi, OcrScope, ProtectResult, RepairResult, SecurityModalState, SecurityTab, UnlockResult } from "../security.ts";
import type { Estimate } from "../store.ts";
import { CheckRow, Chip, Field, FormRow, Group, Lead, PathPicker, RadioRow, SecretField, SegmentedControl, Sheet, TEXT, innerWidth } from "../ui/index.ts";
import type { Feedback, Room } from "../ui/index.ts";

type Patch = Partial<SecurityModalState> | ((current: SecurityModalState) => Partial<SecurityModalState>);

export type SecurityModalProps = {
  room: Room;
  docName: string;
  pageCount: number;
  currentPage: number;
  busy: boolean;
  feedback: Feedback | null;
  state: SecurityModalState;
  onStateChange: (patch: Patch) => void;
  onClose: () => void;
  onPickFile: () => Promise<string | null>;
  estimates: ReadonlyMap<CompressLevel, Estimate>;
  onNeedEstimates: () => void;
  onCompress: (choice: { level: CompressLevel; targetBytes: number | null }) => Promise<CompressResult | null>;
  onRepair: (sourcePath: string | null) => Promise<RepairResult | null>;
  onOcr: (options: { pages: number[] | null; dpi: OcrDpi; embed: boolean }) => Promise<OcrDocumentResult | null>;
  onProtect: (options: { userPassword: string; ownerPassword: string; allowPrint: boolean; allowCopy: boolean; allowModify: boolean; allowAnnotate: boolean }) => Promise<ProtectResult | null>;
  onUnlock: (options: { sourcePath: string | null; password: string }) => Promise<UnlockResult | null>;
};

const WIDTH = 520;
const TALLEST = 540;
const HEIGHT: Record<SecurityTab, number> = { compress: 440, repair: 296, ocr: 346, protect: 512, unlock: 336 };
const TABS: Array<{ id: SecurityTab; label: string }> = [
  { id: "compress", label: "Compress" },
  { id: "repair", label: "Repair" },
  { id: "ocr", label: "OCR PDF" },
  { id: "protect", label: "Protect" },
  { id: "unlock", label: "Unlock" },
];
const ACTION: Record<SecurityTab, string> = { compress: "Compress…", repair: "Repair…", ocr: "Recognize Text", protect: "Encrypt…", unlock: "Unlock…" };
const SOURCES: Array<{ id: "current" | "file"; label: string }> = [
  { id: "current", label: "This PDF" },
  { id: "file", label: "Another File" },
];
const SCOPES: Array<{ id: OcrScope; label: string }> = [
  { id: "all", label: "All" },
  { id: "current", label: "This Page" },
  { id: "range", label: "Range" },
];
const DPIS: Array<{ id: OcrDpi; label: string }> = [
  { id: 150, label: "Faster" },
  { id: 300, label: "Accurate" },
];

function plural(count: number, noun: string): string {
  return `${count.toLocaleString()} ${noun}${count === 1 ? "" : "s"}`;
}

function savedTo(path: string): string {
  return `Saved to ${middleTruncate(path, 58)}`;
}

function protectForm(state: SecurityModalState) {
  return validateProtectForm({
    userPassword: state.protectUserPassword,
    confirmPassword: state.protectConfirmPassword,
    ownerPassword: state.protectOwnerPassword,
    allowPrint: state.allowPrint,
    allowCopy: state.allowCopy,
    allowModify: state.allowModify,
    allowAnnotate: state.allowAnnotate,
  });
}

function outcome(state: SecurityModalState): Feedback | null {
  if (state.error) return { tone: "error", title: state.error };
  if (state.tab === "compress" && state.compressResult) {
    const saved = formatSavings(state.compressResult.originalBytes, state.compressResult.compressedBytes);
    const goal = state.compressResult.targetBytes;
    if (goal && state.compressResult.compressedBytes > goal) return { tone: "info", title: `${bytes(state.compressResult.compressedBytes)} is as small as it gets while staying readable`, detail: savedTo(state.compressResult.path) };
    if (goal) return { tone: "success", title: `${bytes(state.compressResult.compressedBytes)}, under your ${bytes(goal)} target`, detail: savedTo(state.compressResult.path) };
    return { tone: saved.smaller ? "success" : "info", title: saved.label, detail: savedTo(state.compressResult.path) };
  }
  if (state.tab === "repair" && state.repairResult) {
    return { tone: "success", title: `Repaired ${plural(state.repairResult.pageCount, "page")} (${bytes(state.repairResult.bytes)})`, detail: savedTo(state.repairResult.path) };
  }
  if (state.tab === "ocr" && state.ocrResult) {
    const { totalWords, pagesProcessed, embedded, failedPages } = state.ocrResult;
    const detail = failedPages.length ? `Couldn't read ${failedPages.length === 1 ? "page" : "pages"} ${failedPages.map((page) => page + 1).join(", ")}` : embedded ? "The text is in the PDF now. Save to keep it." : "Searchable until you close this PDF.";
    return { tone: failedPages.length ? "info" : "success", title: `Found ${plural(totalWords, "word")} on ${plural(pagesProcessed, "page")}`, detail };
  }
  if (state.tab === "protect" && state.protectResult) return { tone: "success", title: `Encrypted with AES-256 (${bytes(state.protectResult.bytes)})`, detail: savedTo(state.protectResult.path) };
  if (state.tab === "unlock" && state.unlockResult) return { tone: "success", title: `Unlocked (${bytes(state.unlockResult.bytes)})`, detail: savedTo(state.unlockResult.path) };
  return null;
}

function EstimateAside(props: { estimate: Estimate | undefined; dpi: string }) {
  const { estimate } = props;
  if (estimate?.state !== "ready") return <div class={`shrink-0 whitespace-nowrap ${TEXT.caption}`}>{estimate?.state === "working" ? "Estimating…" : props.dpi}</div>;
  const smaller = estimate.after < estimate.before;
  return (
    <div class="flex flex-col items-end shrink-0">
      <div class={`whitespace-nowrap ${TEXT.strong}`}>{`About ${bytes(estimate.after)}`}</div>
      <div class={`whitespace-nowrap text-[11px] ${smaller ? "text-success" : "text-muted"}`}>{sizeChange(estimate.before, estimate.after)}</div>
    </div>
  );
}

function CompressPanel(props: SecurityModalProps & { run: () => void }) {
  const { state, onStateChange, estimates } = props;
  props.onNeedEstimates();
  const known = [...estimates.values()].find((entry) => entry.state === "ready");
  const now = known && known.state === "ready" ? known.before : null;
  const aiming = state.compressMode === "target";
  const wanted = targetBytes(state);
  const custom = state.targetPreset === null;
  const pill = (id: string, label: string, active: boolean, run: () => void) => <Chip id={id} label={label} active={active} outlined onClick={run} />;
  return (
    <div class="flex flex-col gap-3">
      <div class="flex flex-row items-center justify-between gap-3">
        <Lead text="Writes a smaller copy. The PDF you have open stays as it is." />
        {now === null ? null : <div class={`shrink-0 whitespace-nowrap ${TEXT.strong}`}>{`Now ${bytes(now)}`}</div>}
      </div>
      <Group
        rows={[
          ...COMPRESS_PRESETS.map((preset) => (
            <RadioRow
              id={`compress-${preset.level}`}
              label={preset.title}
              hint={preset.level === "low" ? preset.subtitle : `${preset.subtitle} · ${preset.dpi}`}
              aside={<EstimateAside estimate={estimates.get(preset.level)} dpi={preset.dpi} />}
              checked={!aiming && state.compressLevel === preset.level}
              onSelect={() => onStateChange({ compressMode: "level", compressLevel: preset.level, error: null })}
            />
          )),
          <RadioRow id="compress-target" label="Target File Size" hint="The best quality that fits" checked={aiming} onSelect={() => onStateChange({ compressMode: "target", error: null })} />,
        ]}
      />
      {aiming ? (
        <div class="flex flex-col gap-2.5">
          <div class="flex flex-row flex-wrap items-center gap-1.5">
            {TARGET_SIZES.map((size) => pill(`target-${size.bytes}`, size.label, state.targetPreset === size.bytes, () => onStateChange({ targetPreset: size.bytes, error: null })))}
            {pill("target-custom", "Custom", custom, () => onStateChange({ targetPreset: null, error: null }))}
          </div>
          {custom ? (
            <div class="flex flex-row items-center gap-2">
              <div class="w-[110px]">
                <Field focus value={state.targetText} placeholder="1.5" invalid={!!state.targetText.trim() && wanted === null} onChange={(targetText) => onStateChange({ targetText, error: null })} onSubmit={props.run} />
              </div>
              <SegmentedControl id="target-unit" value={state.targetUnit} choices={[{ id: "KB" as const, label: "KB" }, { id: "MB" as const, label: "MB" }]} width={104} onSelect={(targetUnit) => onStateChange({ targetUnit, error: null })} />
            </div>
          ) : null}
          {wanted !== null && now !== null && now <= wanted ? <div class={TEXT.caption}>{`This PDF is already under ${bytes(wanted)}.`}</div> : null}
        </div>
      ) : null}
    </div>
  );
}

function sourceRows(props: { id: string; docName: string; mode: "current" | "file"; path: string; onMode: (mode: "current" | "file") => void; onPick: () => void }): unknown[] {
  return [
    <FormRow label="Source">
      <SegmentedControl id={`${props.id}-source`} value={props.mode} choices={SOURCES} width={200} onSelect={props.onMode} />
    </FormRow>,
    <FormRow label="File">
      {props.mode === "file" ? <PathPicker id={`${props.id}-file`} path={props.path} empty="No file chosen" onPick={props.onPick} /> : <div class={`truncate pr-1.5 ${TEXT.quiet}`}>{middleTruncate(props.docName, 44)}</div>}
    </FormRow>,
  ];
}

function RepairPanel(props: SecurityModalProps & { pick: () => void }) {
  const { state, onStateChange } = props;
  const found = state.repairResult?.repairs ?? [];
  return (
    <div class="flex flex-col gap-3">
      <Lead text="Rebuilds a damaged file's structure and writes a clean copy you can open anywhere." />
      <Group rows={sourceRows({ id: "repair", docName: props.docName, mode: state.repairMode, path: state.repairSourcePath, onMode: (repairMode) => onStateChange({ repairMode, error: null }), onPick: props.pick })} />
      {state.repairResult ? (
        <div class="flex flex-col gap-1 px-1">
          <div class={`leading-normal ${TEXT.body}`}>{state.repairResult.summary}</div>
          {found.map((issue, index) => (
            <div key={`repair-${index}`} class={`leading-normal ${TEXT.quiet}`}>{issue.description}</div>
          ))}
        </div>
      ) : null}
    </div>
  );
}

function OcrPanel(props: SecurityModalProps & { run: () => void }) {
  const { state, onStateChange, pageCount } = props;
  const invalid = !!state.ocrRange.trim() && !parsePageRange(state.ocrRange, pageCount);
  return (
    <div class="flex flex-col gap-3">
      <Lead text="Reads scanned pages on this computer so you can search, select and copy them." />
      <Group
        rows={[
          <FormRow label="Pages">
            <SegmentedControl id="ocr-scope" value={state.ocrScope} choices={SCOPES} width={246} onSelect={(ocrScope) => onStateChange({ ocrScope, error: null })} />
          </FormRow>,
          state.ocrScope === "range" ? (
            <FormRow label="Range">
              <div class="w-[246px]">
                <Field value={state.ocrRange} placeholder={`1-3, 5 (of ${pageCount})`} invalid={invalid} onChange={(ocrRange) => onStateChange({ ocrRange, error: null })} onSubmit={props.run} />
              </div>
            </FormRow>
          ) : null,
          <FormRow label="Quality" hint={`${state.ocrDpi} DPI`}>
            <SegmentedControl id="ocr-dpi" value={state.ocrDpi} choices={DPIS} width={186} onSelect={(ocrDpi) => onStateChange({ ocrDpi })} />
          </FormRow>,
          <CheckRow id="ocr-embed" label="Add the text to the PDF" hint="Any viewer can then search it" checked={state.ocrEmbed} onToggle={() => onStateChange({ ocrEmbed: !state.ocrEmbed })} />,
        ]}
      />
    </div>
  );
}

function ProtectPanel(props: SecurityModalProps & { run: () => void }) {
  const { state, onStateChange } = props;
  const warnings = protectForm(state).warnings;
  const mismatch = !!state.protectConfirmPassword && state.protectConfirmPassword !== state.protectUserPassword;
  const secret = (label: string, placeholder: string, value: string, invalid: boolean, onChange: (value: string) => void) => (
    <FormRow label={label}>
      <div class="w-[280px]">
        <SecretField value={value} placeholder={placeholder} invalid={invalid} onChange={onChange} onSubmit={props.run} />
      </div>
    </FormRow>
  );
  return (
    <div class="flex flex-col gap-3">
      <Group
        rows={[
          secret("Password", "Needed to open the PDF", state.protectUserPassword, false, (protectUserPassword) => onStateChange({ protectUserPassword, error: null })),
          secret("Confirm", "Enter it again", state.protectConfirmPassword, mismatch, (protectConfirmPassword) => onStateChange({ protectConfirmPassword, error: null })),
          secret("Owner password", "Optional, lifts the limits below", state.protectOwnerPassword, false, (protectOwnerPassword) => onStateChange({ protectOwnerPassword, error: null })),
        ]}
      />
      <Group
        title="People who open it can"
        rows={[
          <CheckRow id="allow-print" label="Print" checked={state.allowPrint} onToggle={() => onStateChange({ allowPrint: !state.allowPrint })} />,
          <CheckRow id="allow-copy" label="Copy text and images" checked={state.allowCopy} onToggle={() => onStateChange({ allowCopy: !state.allowCopy })} />,
          <CheckRow id="allow-modify" label="Change and rearrange pages" checked={state.allowModify} onToggle={() => onStateChange({ allowModify: !state.allowModify })} />,
          <CheckRow id="allow-annotate" label="Add notes and fill in forms" checked={state.allowAnnotate} onToggle={() => onStateChange({ allowAnnotate: !state.allowAnnotate })} />,
        ]}
      />
      {warnings.map((warning, index) => (
        <div key={`protect-warning-${index}`} class="flex flex-row items-start gap-2 px-1">
          <div class="pt-px">
            <Icon name="exclamationmark.triangle" size={12} color="warning" />
          </div>
          <div class={`flex-1 min-w-0 leading-normal ${TEXT.quiet}`}>{warning}</div>
        </div>
      ))}
    </div>
  );
}

function UnlockPanel(props: SecurityModalProps & { pick: () => void; run: () => void }) {
  const { state, onStateChange } = props;
  return (
    <div class="flex flex-col gap-3">
      <Lead text="Writes a copy without the password or its limits." />
      <Group
        rows={[
          ...sourceRows({ id: "unlock", docName: props.docName, mode: state.unlockMode, path: state.unlockSourcePath, onMode: (unlockMode) => onStateChange({ unlockMode, error: null }), onPick: props.pick }),
          <FormRow label="Password">
            <div class="w-[280px]">
              <SecretField value={state.unlockPassword} placeholder={state.unlockMode === "file" ? "The file's password" : "Only if it's still locked"} onChange={(unlockPassword) => onStateChange({ unlockPassword, error: null })} onSubmit={props.run} />
            </div>
          </FormRow>,
        ]}
      />
    </div>
  );
}

export function SecurityModal(props: SecurityModalProps) {
  const { state, onStateChange, pageCount } = props;
  const attempt = async <T,>(work: () => Promise<T | null>, done: (result: T) => Partial<SecurityModalState>) => {
    if (props.busy) return;
    onStateChange({ error: null });
    try {
      const result = await work();
      if (result) onStateChange(done(result));
    } catch (error) {
      onStateChange({ error: error instanceof Error ? error.message : String(error) });
    }
  };
  const pick = (apply: (path: string) => Partial<SecurityModalState>) => () => {
    void props.onPickFile().then((path) => {
      if (path) onStateChange({ ...apply(path), error: null });
    });
  };
  const missingFile = (state.tab === "repair" && state.repairMode === "file" && !state.repairSourcePath) || (state.tab === "unlock" && state.unlockMode === "file" && !state.unlockSourcePath);
  const run = () => {
    if (missingFile) return onStateChange({ error: "Choose a PDF first." });
    if (state.tab === "compress") {
      const goal = state.compressMode === "target" ? targetBytes(state) : null;
      if (state.compressMode === "target" && goal === null) return onStateChange({ error: "Enter a size, like 1.5 MB." });
      return void attempt(() => props.onCompress({ level: state.compressLevel, targetBytes: goal }), (compressResult) => ({ compressResult: goal === null ? compressResult : { ...compressResult, targetBytes: goal } }));
    }
    if (state.tab === "repair") return void attempt(() => props.onRepair(state.repairMode === "file" ? state.repairSourcePath : null), (repairResult) => ({ repairResult }));
    if (state.tab === "unlock") return void attempt(() => props.onUnlock({ sourcePath: state.unlockMode === "file" ? state.unlockSourcePath : null, password: state.unlockPassword }), (unlockResult) => ({ unlockResult, unlockPassword: "" }));
    if (state.tab === "ocr") {
      const pages = state.ocrScope === "all" ? null : state.ocrScope === "current" ? [props.currentPage] : parsePageRange(state.ocrRange, pageCount);
      if (state.ocrScope === "range" && !pages?.length) return onStateChange({ error: `Enter pages between 1 and ${pageCount}, like 1-3, 5.` });
      return void attempt(() => props.onOcr({ pages, dpi: state.ocrDpi, embed: state.ocrEmbed }), (ocrResult) => ({ ocrResult }));
    }
    const form = protectForm(state);
    if (!form.valid) return onStateChange({ error: form.error });
    void attempt(
      () => props.onProtect({ userPassword: state.protectUserPassword, ownerPassword: state.protectOwnerPassword, allowPrint: state.allowPrint, allowCopy: state.allowCopy, allowModify: state.allowModify, allowAnnotate: state.allowAnnotate }),
      (protectResult) => ({ protectResult, protectUserPassword: "", protectConfirmPassword: "", protectOwnerPassword: "" }),
    );
  };
  const missingSecret = state.tab === "protect" && !state.protectUserPassword && !state.protectOwnerPassword;
  const extraHeight = state.tab === "compress" ? (state.compressMode === "target" ? (state.targetPreset === null ? 92 : 58) : 0) : state.tab === "ocr" && state.ocrScope === "range" ? 43 : state.tab === "repair" && state.repairResult ? 60 : 0;
  return (
    <Sheet
      id="security"
      title="Optimize & Protect"
      subtitle={props.docName}
      width={WIDTH}
      height={HEIGHT[state.tab] + extraHeight}
      tallest={TALLEST}
      room={props.room}
      feedback={props.feedback ?? outcome(state)}
      tabs={<SegmentedControl id="security-tabs" value={state.tab} choices={TABS} width={innerWidth(WIDTH, props.room)} onSelect={(tab) => onStateChange({ tab, error: null })} />}
      primary={{ label: ACTION[state.tab], disabled: props.busy || missingFile || missingSecret, onPress: run }}
      cancel="Close"
      onClose={props.onClose}
    >
      {state.tab === "compress" ? <CompressPanel {...props} run={run} /> : null}
      {state.tab === "repair" ? <RepairPanel {...props} pick={pick((repairSourcePath) => ({ repairSourcePath }))} /> : null}
      {state.tab === "ocr" ? <OcrPanel {...props} run={run} /> : null}
      {state.tab === "protect" ? <ProtectPanel {...props} run={run} /> : null}
      {state.tab === "unlock" ? <UnlockPanel {...props} run={run} pick={pick((unlockSourcePath) => ({ unlockSourcePath }))} /> : null}
    </Sheet>
  );
}
