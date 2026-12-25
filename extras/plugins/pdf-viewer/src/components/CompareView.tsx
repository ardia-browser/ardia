import { ScrollView } from "ardia/widgets";
import { comparePageLabel, filterCompareChanges, formatDiffRatio, nextChangedPageIndex, summarizeCompareResult } from "../compare.ts";
import type { CompareFilterKind, CompareMode, ComparePageResult, CompareResult, CompareTextChange, CompareViewState } from "../compare.ts";
import { imageSrc, middleTruncate, px } from "../look.ts";
import { Button, CONTAIN, Card, Chip, Divider, EmptyNote, GlassBar, SegmentedControl, TEXT, ToolbarButton } from "../ui/index.ts";
import type { Room } from "../ui/index.ts";

export type CompareViewProps = {
  room: Room;
  nameA: string;
  result: CompareResult | null;
  loading: boolean;
  error: string | null;
  state: CompareViewState;
  onStateChange: (patch: Partial<CompareViewState>) => void;
  onPress: () => void;
  onPickOther: () => void;
  onClose: () => void;
};

const MODES: Array<{ id: CompareMode; label: string }> = [
  { id: "side-by-side", label: "Side by Side" },
  { id: "diff", label: "Overlay" },
  { id: "text", label: "Text" },
];
const FILTERS: Array<{ id: CompareFilterKind; label: string }> = [
  { id: "all", label: "All" },
  { id: "insert", label: "Added" },
  { id: "delete", label: "Removed" },
  { id: "change", label: "Changed" },
];
const KIND: Record<string, { label: string; ink: string; dot: string }> = {
  insert: { label: "Added", ink: "text-success", dot: "bg-success" },
  delete: { label: "Removed", ink: "text-danger", dot: "bg-danger" },
  move: { label: "Moved", ink: "text-accent", dot: "bg-accent" },
  change: { label: "Changed", ink: "text-warning", dot: "bg-warning" },
};
const LEGEND = [
  { color: "#e8444c", label: "Removed" },
  { color: "#22b260", label: "Added" },
  { color: "#ee9e1c", label: "Changed" },
];
const CHIP_WIDTH = 92;
const READING_WIDTH = 720;
const CHROME_HEIGHT = 176;

function ChangeRow(props: { change: CompareTextChange }) {
  const { change } = props;
  const kind = KIND[change.kind] ?? KIND.change;
  const line = (sign: string, text: string, ink: string) => (
    <div class="flex flex-row items-start gap-2.5">
      <div class={`w-2.5 shrink-0 text-center text-[13px] font-semibold leading-normal ${ink}`}>{sign}</div>
      <div class={`flex-1 min-w-0 leading-normal ${TEXT.body}`}>{text}</div>
    </div>
  );
  return (
    <Card class="gap-1.5 px-3.5 py-3">
      <div class="flex flex-row items-center gap-2">
        <div class={`size-1.5 shrink-0 rounded-full ${kind.dot}`} />
        <div class={`shrink-0 text-[11px] font-semibold ${kind.ink}`}>{kind.label}</div>
        <div class={`flex-1 min-w-0 truncate ${TEXT.caption}`}>{[change.subject, change.label].filter(Boolean).join(" · ")}</div>
      </div>
      {change.textA ? line("−", change.textA, "text-danger") : null}
      {change.textB ? line("+", change.textB, "text-success") : null}
    </Card>
  );
}

function PagePlate(props: { title: string; aside: string; src: string | null; empty: string; height: number }) {
  return (
    <div class="flex flex-col flex-1 min-w-0 gap-2">
      <div class="flex flex-row items-center justify-between gap-2 px-1">
        <div class={`flex-1 min-w-0 truncate ${TEXT.strong}`}>{props.title}</div>
        <div class={`shrink-0 whitespace-nowrap ${TEXT.quiet}`}>{props.aside}</div>
      </div>
      <Card class={`items-center justify-center p-3 h-[${px(props.height)}]`}>
        {props.src ? <img src={imageSrc(props.src)} class="size-full" /> : <EmptyNote icon="doc" title={props.empty} />}
      </Card>
    </div>
  );
}

function TextChanges(props: { page: ComparePageResult; kind: CompareFilterKind; onKind: (kind: CompareFilterKind) => void }) {
  const { page } = props;
  const visible = filterCompareChanges(page.textChanges, props.kind);
  return (
    <div class={`flex flex-col gap-2.5 w-full max-w-[${px(READING_WIDTH)}]`}>
      <div class="flex flex-row items-center justify-between gap-3 px-1">
        <div class={TEXT.strong}>{`${page.textChanges.length} text ${page.textChanges.length === 1 ? "change" : "changes"}`}</div>
        {page.textChanges.length ? <SegmentedControl id="compare-filter" value={props.kind} choices={FILTERS} width={286} onSelect={props.onKind} /> : null}
      </div>
      {visible.map((change, index) => (
        <ChangeRow key={`change-${index}`} change={change} />
      ))}
      {!visible.length && page.textChanges.length ? <EmptyNote icon="text.alignleft" title="Nothing matches this filter" /> : null}
    </div>
  );
}

function PageChips(props: { room: Room; pages: ComparePageResult[]; changed: number[]; current: number; onPick: (index: number) => void }) {
  const fits = Math.max(3, Math.floor(((props.room.width || 900) - 80) / CHIP_WIDTH));
  const at = Math.max(0, props.changed.indexOf(props.current));
  const start = Math.max(0, Math.min(props.changed.length - fits, at - Math.floor(fits / 2)));
  const more = props.changed.length - Math.min(props.changed.length, fits);
  return (
    <div class="flex flex-row items-center justify-center gap-1 h-7 shrink-0">
      {props.changed.slice(start, start + fits).map((index) => {
        const active = index === props.current;
        const entry = props.pages[index];
        return (
          <Chip id={`chip-${index}`} label={entry ? comparePageLabel(entry) : `Page ${index + 1}`} active={active} onClick={() => props.onPick(index)} />
        );
      })}
      {more > 0 ? <div class={`pl-1 whitespace-nowrap ${TEXT.caption}`}>{`+${more} more`}</div> : null}
    </div>
  );
}

function Results(props: CompareViewProps & { result: CompareResult; page: ComparePageResult; index: number }) {
  const { room, result, page, state, onStateChange } = props;
  const changed = result.changedPages;
  const height = Math.max(260, (room.height || 720) - CHROME_HEIGHT);
  const summary = summarizeCompareResult(result);
  const text = <TextChanges page={page} kind={state.filterKind} onKind={(filterKind) => onStateChange({ filterKind })} />;
  return (
    <div class="flex flex-col flex-1 min-h-0">
      {changed.length > 1 ? <PageChips room={room} pages={result.pages} changed={changed} current={props.index} onPick={(pageIndex) => onStateChange({ pageIndex })} /> : null}
      <ScrollView key={`compare-${state.mode}`} direction="vertical" class="flex-1 min-h-0">
        <div class="flex flex-col items-center gap-5 px-6 pt-2 pb-8">
          {summary.identical ? <EmptyNote icon="checkmark.seal.fill" title="These PDFs Match" detail="No text or visual differences were found on any page." /> : null}
          {!summary.identical && state.mode === "side-by-side" ? (
            <div class="flex flex-row gap-4 w-full">
              <PagePlate title={props.nameA} aside={typeof page.pageA === "number" ? `Page ${page.pageA + 1}` : ""} src={page.imageA} empty={typeof page.pageA === "number" ? "No changes on this page" : "Not in this PDF"} height={height} />
              <PagePlate title={result.otherName} aside={typeof page.pageB === "number" ? `Page ${page.pageB + 1}` : ""} src={page.imageB} empty={typeof page.pageB === "number" ? "No changes on this page" : "Not in this PDF"} height={height} />
            </div>
          ) : null}
          {!summary.identical && state.mode === "diff" ? (
            <div class="flex flex-col gap-3 w-full">
              <PagePlate title={comparePageLabel(page)} aside={`${formatDiffRatio(page.visualDiffRatio)} of the page changed`} src={page.imageDiff} empty="No visual changes on this page" height={height - 28} />
              <div class="flex flex-row items-center justify-center gap-4">
                {LEGEND.map((entry) => (
                  <div key={`legend-${entry.label}`} class="flex flex-row items-center gap-1.5">
                    <div class={`size-2 rounded-full bg-[${entry.color}]`} />
                    <div class={TEXT.quiet}>{entry.label}</div>
                  </div>
                ))}
              </div>
            </div>
          ) : null}
          {!summary.identical && (state.mode === "text" || (state.mode === "side-by-side" && page.textChanges.length)) ? text : null}
        </div>
      </ScrollView>
    </div>
  );
}

export function CompareView(props: CompareViewProps) {
  const { room, nameA, result, loading, error, state, onStateChange } = props;
  const pages = result?.pages ?? [];
  const index = pages.length ? Math.max(0, Math.min(pages.length - 1, state.pageIndex)) : 0;
  const page = pages[index] ?? null;
  const changed = result?.changedPages ?? [];
  const step = (delta: 1 | -1) => {
    const next = nextChangedPageIndex(changed, index, delta);
    if (next !== null) onStateChange({ pageIndex: next });
  };
  const showing = !!result && !!page && !loading && !error;
  const names = room.width === 0 || room.width >= 860;
  const summary = result ? summarizeCompareResult(result) : null;
  const body = loading ? (
    <EmptyNote icon="hourglass" title="Comparing PDFs…" detail="Lining up the text and drawing the visual changes on this computer." />
  ) : error ? (
    <EmptyNote icon="exclamationmark.triangle" title="Couldn't Compare PDFs" detail={error}>
      <Button id="compare-again" label="Choose Another PDF…" kind="primary" onClick={props.onPickOther} />
    </EmptyNote>
  ) : result && page ? (
    <Results {...props} result={result} page={page} index={index} />
  ) : (
    <EmptyNote icon="doc.on.doc" title="Compare with Another PDF" detail="Pick a second PDF to see what changed, page by page.">
      <Button id="compare-choose" label="Choose PDF…" kind="primary" onClick={props.onPickOther} />
    </EmptyNote>
  );
  return (
    <div class={`absolute inset-0 flex flex-col bg-background text-foreground ${CONTAIN}`} onMouseDown={props.onPress}>
      <div class="flex flex-row justify-center px-4 pt-3 pb-2 shrink-0">
        <GlassBar>
          {names ? <div class={`pl-2.5 pr-1 whitespace-nowrap ${TEXT.strong}`}>{result && showing ? `${middleTruncate(nameA, 20)}  ⇄  ${middleTruncate(result.otherName, 20)}` : middleTruncate(nameA, 32)}</div> : null}
          {showing ? (
            <div class="flex flex-row items-center gap-0.5">
              {names ? <Divider /> : null}
              <SegmentedControl id="compare-mode" size="bar" value={state.mode} choices={MODES} width={264} onSelect={(mode) => onStateChange({ mode })} />
              <Divider />
              {changed.length ? (
                <div class="flex flex-row items-center gap-0.5">
                  <ToolbarButton id="compare-previous" icon="chevron.left" glyph={12} disabled={changed.length < 2} onClick={() => step(-1)} />
                  <div class={`w-[76px] truncate text-center ${TEXT.label}`}>{page ? comparePageLabel(page) : ""}</div>
                  <ToolbarButton id="compare-next" icon="chevron.right" glyph={12} disabled={changed.length < 2} onClick={() => step(1)} />
                  <Divider />
                </div>
              ) : null}
              <ToolbarButton id="compare-other" icon="folder" glyph={14} onClick={props.onPickOther} />
            </div>
          ) : null}
          <ToolbarButton id="compare-close" icon="xmark" glyph={12} onClick={props.onClose} />
        </GlassBar>
      </div>
      {showing && summary && !summary.identical ? <div class={`pb-1.5 text-center shrink-0 ${TEXT.caption}`}>{summary.badgeText}</div> : null}
      {body}
    </div>
  );
}
