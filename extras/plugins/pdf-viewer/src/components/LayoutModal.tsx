import { Canvas } from "ardia/widgets";
import { buildCropRequest, buildPageNumberRequest, buildRotateRequest, buildWatermarkRequest, computeCropPreview, formatPageNumberPreview, parseNonNegative, parsePageRangeInput, rotateTargetPages } from "../layout-ops.ts";
import type { CropRequest, CropUnit, LayoutModalState, LayoutTab, PageNumberPosition, PageNumberRequest, PageScope, RotateRequest, WatermarkPosition, WatermarkRequest } from "../layout-ops.ts";
import type { Size } from "../layout.ts";
import { px, withAlpha } from "../look.ts";
import { PLATE_ROOM, cropCommands, fitPlate, textLines } from "../plates.ts";
import type { PlateCommand } from "../plates.ts";
import { Field, FormRow, Group, PathPicker, Press, SegmentedControl, Sheet, Swatches, TEXT, TextArea, innerWidth } from "../ui/index.ts";
import type { Feedback, Room } from "../ui/index.ts";

export type LayoutModalProps = {
  room: Room;
  docName: string;
  state: LayoutModalState;
  onStateChange: (patch: Partial<LayoutModalState>) => void;
  currentPage: number;
  pageCount: number;
  currentPageSize: Size;
  busy: boolean;
  feedback: Feedback | null;
  onClose: () => void;
  onApplyPageNumbers: (req: PageNumberRequest) => void;
  onApplyWatermark: (req: WatermarkRequest) => void;
  onApplyCrop: (req: CropRequest) => void;
  onApplyRotate: (req: RotateRequest) => void;
  onPickImage: () => Promise<string | null>;
};

const WIDTH = 580;
const TALLEST = 560;
const CONTROL = 246;
const STACK_BELOW = 490;
const TABS: Array<{ id: LayoutTab; label: string }> = [
  { id: "numbers", label: "Numbers" },
  { id: "watermark", label: "Watermark" },
  { id: "crop", label: "Crop" },
  { id: "rotate", label: "Rotate" },
];
const FORMATS = [
  { id: "{n}", label: "1" },
  { id: "{n} / {pages}", label: "1 / N" },
  { id: "Page {n} of {pages}", label: "Page 1 of N" },
];
const COLORS = ["#6e6e78", "#1c1c24", "#2563eb", "#e5484d", "#16a34a", "#f59e0b"];
const NUMBER_ANCHORS: PageNumberPosition[] = ["top-left", "top-center", "top-right", "bottom-left", "bottom-center", "bottom-right"];
const MARK_ANCHORS: WatermarkPosition[] = ["top-left", "top-right", "center", "bottom-left", "bottom-right"];

function points(values: number[]): Array<{ id: number; label: string }> {
  return values.map((value) => ({ id: value, label: `${value} pt` }));
}

function percents(values: number[]): Array<{ id: number; label: string }> {
  return values.map((value) => ({ id: value, label: `${Math.round(value * 100)}%` }));
}

function nearest(value: number, values: number[]): number {
  return values.find((entry) => Math.abs(entry - value) < 0.02) ?? value;
}

function Studio(props: { room: Room; plate: unknown; caption: string; children?: unknown }) {
  const stacked = innerWidth(WIDTH, props.room) < STACK_BELOW;
  return (
    <div class={`flex gap-4 ${stacked ? "flex-col" : "flex-row items-start"}`}>
      <div class={`flex flex-col items-center gap-2 pt-1 shrink-0 ${stacked ? "w-full" : `w-[${px(PLATE_ROOM.w + 12)}]`}`}>
        <div class={`flex flex-row items-center justify-center w-full h-[${px(PLATE_ROOM.h)}]`}>{props.plate}</div>
        <div class={`text-center ${TEXT.caption}`}>{props.caption}</div>
      </div>
      <div class={`flex flex-col gap-3 ${stacked ? "w-full" : "flex-1 min-w-0"}`}>{props.children}</div>
    </div>
  );
}

function PagePlate(props: { size: Size; commands: PlateCommand[]; children?: unknown }) {
  const plate = fitPlate(props.size);
  return (
    <div class={`relative shrink-0 border border-border bg-white shadow-md w-[${px(plate.w + 2)}] h-[${px(plate.h + 2)}]`}>
      <Canvas class="absolute inset-0" commands={props.commands} />
      {props.children ?? null}
    </div>
  );
}

function anchorPlace(anchor: string): string {
  const row = anchor.startsWith("top") ? "top-0" : anchor.startsWith("bottom") ? "bottom-0" : "top-[38%]";
  const column = anchor.endsWith("left") ? "left-0 justify-start" : anchor.endsWith("right") ? "right-0 justify-end" : "left-[33%] justify-center";
  return `${row} ${column}`;
}

function Anchors<T extends string>(props: { id: string; anchors: T[]; value: string; sample: unknown; onSelect: (anchor: T) => void }) {
  return (
    <div class="absolute inset-0">
      {props.anchors.map((anchor) => (
        <Press id={`${props.id}-${anchor}`} class={`absolute flex flex-row items-center w-[34%] h-[24%] px-1.5 ${anchorPlace(anchor)}`} onPress={() => props.onSelect(anchor)}>
          {props.value === anchor ? props.sample : <div class="size-1.5 rounded-full bg-[#00000030]" />}
        </Press>
      ))}
    </div>
  );
}

function NumbersTab(props: LayoutModalProps) {
  const { state, onStateChange, currentPage, pageCount } = props;
  const start = Math.max(1, Number.parseInt(state.numberStart, 10) || 1);
  const sample = formatPageNumberPreview(state.numberFormat, start, currentPage, pageCount);
  const plate = (
    <PagePlate size={props.currentPageSize} commands={textLines(fitPlate(props.currentPageSize))}>
      <Anchors id="number" anchors={NUMBER_ANCHORS} value={state.numberPosition} sample={<div class={`text-[8px] font-semibold whitespace-nowrap text-[${state.numberColor}]`}>{sample}</div>} onSelect={(numberPosition) => onStateChange({ numberPosition })} />
    </PagePlate>
  );
  return (
    <Studio room={props.room} plate={plate} caption="Click where the number goes">
      <Group
        rows={[
          <FormRow label="Style">
            <SegmentedControl id="number-style" value={state.numberFormat} choices={FORMATS} width={CONTROL} onSelect={(numberFormat) => onStateChange({ numberFormat })} />
          </FormRow>,
          <FormRow label="Custom">
            <div class="w-[246px]">
              <Field value={state.numberFormat} placeholder="{n} / {pages}" onChange={(numberFormat) => onStateChange({ numberFormat })} />
            </div>
          </FormRow>,
          <FormRow label="Start at">
            <div class="w-[72px]">
              <Field value={state.numberStart} placeholder="1" onChange={(numberStart) => onStateChange({ numberStart })} />
            </div>
          </FormRow>,
          <FormRow label="Text size">
            <SegmentedControl id="number-size" value={state.numberFontSize} choices={points([9, 10.5, 13])} width={CONTROL} onSelect={(numberFontSize) => onStateChange({ numberFontSize })} />
          </FormRow>,
          <FormRow label="Margin">
            <SegmentedControl id="number-margin" value={state.numberMarginPt} choices={points([18, 28, 36])} width={CONTROL} onSelect={(numberMarginPt) => onStateChange({ numberMarginPt })} />
          </FormRow>,
          <FormRow label="Color">
            <Swatches id="number-color" colors={["#3a3a44", ...COLORS.slice(1)]} value={state.numberColor} onSelect={(numberColor) => onStateChange({ numberColor })} />
          </FormRow>,
          <FormRow label="Pages">
            <SegmentedControl id="number-scope" value={state.numberScope} choices={[{ id: "all", label: "All" }, { id: "current", label: "This Page" }, { id: "range", label: "Range" }]} width={CONTROL} onSelect={(numberScope: "all" | "current" | "range") => onStateChange({ numberScope })} />
          </FormRow>,
          state.numberScope === "range" ? (
            <FormRow label="Range">
              <div class="w-[246px]">
                <Field value={state.numberRange} placeholder={`1-3, ${pageCount}`} onChange={(numberRange) => onStateChange({ numberRange })} />
              </div>
            </FormRow>
          ) : null,
        ]}
      />
    </Studio>
  );
}

function WatermarkTab(props: LayoutModalProps & { pick: (apply: (path: string) => Partial<LayoutModalState>) => () => void }) {
  const { state, onStateChange } = props;
  const text = state.watermarkMode === "text";
  const tiled = state.watermarkPosition === "tile";
  const label = text ? state.watermarkText.trim().slice(0, 12) || "Text" : "Image";
  const ink = text ? state.watermarkColor : "#6e6e78";
  const sample = <div class={`text-[9px] font-bold whitespace-nowrap text-[${withAlpha(ink, Math.max(0.35, state.watermarkOpacity + 0.2))}]`}>{label}</div>;
  const plate = (
    <PagePlate size={props.currentPageSize} commands={textLines(fitPlate(props.currentPageSize))}>
      {tiled ? (
        <div class="absolute inset-0 flex flex-col justify-around overflow-hidden">
          {[0, 1, 2, 3].map((row) => (
            <div key={`tile-${row}`} class="flex flex-row justify-around">
              {sample}
              {sample}
            </div>
          ))}
        </div>
      ) : (
        <Anchors id="mark" anchors={MARK_ANCHORS} value={state.watermarkPosition} sample={sample} onSelect={(watermarkPosition) => onStateChange({ watermarkPosition })} />
      )}
    </PagePlate>
  );
  return (
    <Studio room={props.room} plate={plate} caption={tiled ? "Repeats across the page" : "Click where it goes"}>
      <Group
        rows={[
          <FormRow label="Mark">
            <SegmentedControl id="mark-kind" value={state.watermarkMode} choices={[{ id: "text", label: "Text" }, { id: "image", label: "Image" }]} width={CONTROL} onSelect={(watermarkMode: "text" | "image") => onStateChange({ watermarkMode })} />
          </FormRow>,
          text ? (
            <FormRow label="Text">
              <div class="w-[246px]">
                <TextArea rows={1} maxRows={4} value={state.watermarkText} placeholder="CONFIDENTIAL" onChange={(watermarkText) => onStateChange({ watermarkText })} />
              </div>
            </FormRow>
          ) : (
            <FormRow label="Image">
              <PathPicker id="mark-image" path={state.watermarkImagePath} empty="PNG or JPG" room={22} onPick={props.pick((watermarkImagePath) => ({ watermarkImagePath }))} />
            </FormRow>
          ),
          text ? (
            <FormRow label="Color">
              <Swatches id="mark-color" colors={COLORS} value={state.watermarkColor} onSelect={(watermarkColor) => onStateChange({ watermarkColor })} />
            </FormRow>
          ) : null,
          text ? (
            <FormRow label="Text size">
              <SegmentedControl id="mark-size" value={state.watermarkFontSize} choices={points([36, 54, 72])} width={CONTROL} onSelect={(watermarkFontSize) => onStateChange({ watermarkFontSize })} />
            </FormRow>
          ) : null,
          <FormRow label="Opacity">
            <SegmentedControl id="mark-opacity" value={nearest(state.watermarkOpacity, [0.15, 0.3, 0.5])} choices={percents([0.15, 0.3, 0.5])} width={CONTROL} onSelect={(watermarkOpacity) => onStateChange({ watermarkOpacity })} />
          </FormRow>,
          <FormRow label="Angle">
            <SegmentedControl id="mark-angle" value={state.watermarkRotation} choices={[{ id: -45, label: "−45°" }, { id: 0, label: "0°" }, { id: 45, label: "45°" }]} width={CONTROL} onSelect={(watermarkRotation) => onStateChange({ watermarkRotation })} />
          </FormRow>,
          <FormRow label="Repeat">
            <SegmentedControl id="mark-tile" value={tiled ? "tile" : "once"} choices={[{ id: "once", label: "Once" }, { id: "tile", label: "Tiled" }]} width={CONTROL} onSelect={(repeat) => onStateChange({ watermarkPosition: repeat === "tile" ? "tile" : tiled ? "center" : state.watermarkPosition })} />
          </FormRow>,
          <FormRow label="Layer">
            <SegmentedControl id="mark-layer" value={state.watermarkBehind ? "behind" : "above"} choices={[{ id: "above", label: "Above Page" }, { id: "behind", label: "Behind Page" }]} width={CONTROL} onSelect={(layer) => onStateChange({ watermarkBehind: layer === "behind" })} />
          </FormRow>,
          <FormRow label="Pages">
            <SegmentedControl id="mark-scope" value={state.watermarkScope} choices={[{ id: "all", label: "All" }, { id: "current", label: "This Page" }]} width={CONTROL} onSelect={(watermarkScope: "all" | "current") => onStateChange({ watermarkScope })} />
          </FormRow>,
        ]}
      />
    </Studio>
  );
}

function CropTab(props: LayoutModalProps) {
  const { state, onStateChange, currentPageSize } = props;
  const margins = { top: parseNonNegative(state.cropTop), right: parseNonNegative(state.cropRight), bottom: parseNonNegative(state.cropBottom), left: parseNonNegative(state.cropLeft) };
  const kept = computeCropPreview(currentPageSize, margins, state.cropUnit);
  const even = state.cropUnit === "pt" && [state.cropRight, state.cropBottom, state.cropLeft].every((value) => value === state.cropTop) ? Number(state.cropTop) : -1;
  const side = (label: string, key: "cropTop" | "cropRight" | "cropBottom" | "cropLeft") => (
    <FormRow label={label}>
      <div class="w-[72px]">
        <Field value={state[key]} placeholder="0" onChange={(value) => onStateChange({ [key]: value })} />
      </div>
      <div class={`w-5 ${TEXT.quiet}`}>{state.cropUnit === "pt" ? "pt" : "%"}</div>
    </FormRow>
  );
  return (
    <Studio room={props.room} plate={<PagePlate size={currentPageSize} commands={cropCommands(state, currentPageSize)} />} caption={`${Math.round(kept.width)} × ${Math.round(kept.height)} pt${kept.clamped ? ", the smallest" : ""}`}>
      <Group
        rows={[
          <FormRow label="Trim evenly">
            <SegmentedControl
              id="crop-even"
              value={even}
              choices={points([18, 36, 72])}
              width={CONTROL}
              onSelect={(pt) => {
                const value = `${pt}`;
                onStateChange({ cropUnit: "pt", cropTop: value, cropRight: value, cropBottom: value, cropLeft: value });
              }}
            />
          </FormRow>,
          <FormRow label="Measure in">
            <SegmentedControl id="crop-unit" value={state.cropUnit} choices={[{ id: "pt", label: "Points" }, { id: "percent", label: "Percent" }]} width={CONTROL} onSelect={(cropUnit: CropUnit) => onStateChange({ cropUnit })} />
          </FormRow>,
          side("Top", "cropTop"),
          side("Bottom", "cropBottom"),
          side("Left", "cropLeft"),
          side("Right", "cropRight"),
          <FormRow label="Pages">
            <SegmentedControl id="crop-scope" value={state.cropScope} choices={[{ id: "all", label: "All" }, { id: "current", label: "This Page" }]} width={CONTROL} onSelect={(cropScope: "all" | "current") => onStateChange({ cropScope })} />
          </FormRow>,
        ]}
      />
    </Studio>
  );
}

function RotateTab(props: LayoutModalProps) {
  const { state, onStateChange, currentPage, pageCount, currentPageSize } = props;
  const count = rotateTargetPages(state.rotateScope, currentPage, pageCount, state.rotateRange).length;
  const quarter = Math.abs(state.rotateDegrees % 180) === 90;
  const size = quarter ? { w: currentPageSize.h, h: currentPageSize.w } : currentPageSize;
  const scopes: Array<{ id: PageScope; label: string }> = [
    { id: "current", label: "This" },
    { id: "all", label: "All" },
    { id: "odd", label: "Odd" },
    { id: "even", label: "Even" },
    { id: "range", label: "Range" },
  ];
  return (
    <Studio room={props.room} plate={<PagePlate size={size} commands={textLines(fitPlate(size), state.rotateDegrees)} />} caption={count === 1 ? "Turns 1 page" : `Turns ${count} pages`}>
      <Group
        rows={[
          <FormRow label="Turn">
            <SegmentedControl id="rotate-by" value={state.rotateDegrees} choices={[{ id: -90, label: "Left" }, { id: 90, label: "Right" }, { id: 180, label: "180°" }]} width={CONTROL} onSelect={(rotateDegrees) => onStateChange({ rotateDegrees })} />
          </FormRow>,
          <FormRow label="Pages">
            <SegmentedControl id="rotate-scope" value={state.rotateScope} choices={scopes} width={CONTROL} onSelect={(rotateScope) => onStateChange({ rotateScope })} />
          </FormRow>,
          state.rotateScope === "range" ? (
            <FormRow label="Range">
              <div class="w-[246px]">
                <Field value={state.rotateRange} placeholder={`1-3, 5 (of ${pageCount})`} onChange={(rotateRange) => onStateChange({ rotateRange })} />
              </div>
            </FormRow>
          ) : null,
        ]}
      />
    </Studio>
  );
}

function heightOf(state: LayoutModalState, room: Room): number {
  const rows = {
    numbers: state.numberScope === "range" ? 8 : 7,
    watermark: state.watermarkMode === "text" ? 9 : 7,
    crop: 7,
    rotate: 3,
  }[state.tab];
  const stack = innerWidth(WIDTH, room) < STACK_BELOW ? PLATE_ROOM.h + 48 : 0;
  return Math.max(376, 164 + rows * 45 + stack);
}

export function LayoutModal(props: LayoutModalProps) {
  const { state, onStateChange, currentPage, pageCount } = props;
  const pick = (apply: (path: string) => Partial<LayoutModalState>) => () => {
    void props.onPickImage().then((path) => {
      if (path) onStateChange(apply(path));
    });
  };
  const mark = buildWatermarkRequest(state, currentPage, pageCount);
  const turn = buildRotateRequest(state, currentPage, pageCount);
  const actions: Record<LayoutTab, { label: string; ready: boolean; run: () => void }> = {
    numbers: { label: "Add Numbers", ready: state.numberScope !== "range" || parsePageRangeInput(state.numberRange, pageCount).length > 0, run: () => props.onApplyPageNumbers(buildPageNumberRequest(state, currentPage, pageCount)) },
    watermark: { label: "Add Watermark", ready: !!mark, run: () => mark && props.onApplyWatermark(mark) },
    crop: { label: "Crop", ready: true, run: () => props.onApplyCrop(buildCropRequest(state, currentPage, pageCount)) },
    rotate: { label: "Rotate", ready: !!turn, run: () => turn && props.onApplyRotate(turn) },
  };
  const action = actions[state.tab];
  return (
    <Sheet
      id="layout"
      title="Edit & Layout"
      subtitle={props.docName}
      width={WIDTH}
      height={heightOf(state, props.room)}
      tallest={TALLEST}
      room={props.room}
      feedback={props.feedback}
      tabs={<SegmentedControl id="layout-tabs" value={state.tab} choices={TABS} width={innerWidth(WIDTH, props.room)} onSelect={(tab) => onStateChange({ tab })} />}
      extra={<div class={`truncate ${TEXT.quiet}`}>You can undo this</div>}
      primary={{ label: action.label, disabled: props.busy || !action.ready, onPress: action.run }}
      onClose={props.onClose}
    >
      {state.tab === "numbers" ? <NumbersTab {...props} /> : null}
      {state.tab === "watermark" ? <WatermarkTab {...props} pick={pick} /> : null}
      {state.tab === "crop" ? <CropTab {...props} /> : null}
      {state.tab === "rotate" ? <RotateTab {...props} /> : null}
    </Sheet>
  );
}
