import { ScrollView } from "ardia/widgets";
import { CONVERT_IMAGE_DPIS, CONVERT_QUALITY_PRESETS, IMAGE_TO_PDF_MARGINS, IMAGE_TO_PDF_SIZES, marginPoints, moveImageItem, parseConvertPageRange, suggestedExportName } from "../convert.ts";
import type { ConvertDocumentResult, ConvertImagesResult, ConvertModalState, ConvertPdfAResult, ConvertSectionId, ImageToPdfPageSize, PdfALevel, PdfImageFormat, PdfImageMode } from "../convert.ts";
import { bytes, middleTruncate } from "../look.ts";
import { Button, CARD, EmptyNote, Field, FileRow, FormRow, Group, Lead, SegmentedControl, Sheet, TEXT, innerWidth } from "../ui/index.ts";
import type { Feedback, Room } from "../ui/index.ts";

type Patch = Partial<ConvertModalState> | ((current: ConvertModalState) => Partial<ConvertModalState>);

export type ConvertModalProps = {
  room: Room;
  docName: string;
  pageCount: number;
  busy: boolean;
  feedback: Feedback | null;
  state: ConvertModalState;
  setState: (patch: Patch) => void;
  pdfaResult: ConvertPdfAResult | null;
  documentResult: ConvertDocumentResult | null;
  imagesResult: ConvertImagesResult | null;
  onClose: () => void;
  onPickImages: () => void;
  onExportImages: (params: { format: PdfImageFormat; dpi: number; quality: number; mode: PdfImageMode; pages?: number[] }) => void;
  onExportDocument: (params: { format: "docx" | "xlsx" | "markdown" | "text"; pages?: number[] }) => void;
  onConvertPdfA: (params: { level: PdfALevel }) => void;
  onImagesToPdf: (params: { paths: string[]; pageSize: ImageToPdfPageSize; marginPt: number; landscape: boolean }) => void;
};

const WIDTH = 580;
const TALLEST = 440;
const CONTROL = 246;
const FROM_IMAGES = "fromImages";
const TABS: Array<{ id: ConvertSectionId | typeof FROM_IMAGES; label: string }> = [
  { id: "images", label: "Images" },
  { id: "docx", label: "Word" },
  { id: "xlsx", label: "Excel" },
  { id: "pdfa", label: "PDF/A" },
  { id: "markdown", label: "Markdown" },
  { id: "text", label: "Text" },
  { id: FROM_IMAGES, label: "From Images" },
];
const ABOUT: Record<ConvertSectionId, string> = {
  images: "Turns pages into pictures, or pulls out the pictures already inside.",
  docx: "An editable document with headings, lists, tables and figures.",
  xlsx: "Every table found in the PDF, each on its own worksheet.",
  pdfa: "An archival PDF/A-2b copy with scripts and attachments removed.",
  markdown: "Structured Markdown with headings, tables and footnotes.",
  text: "Plain text in reading order.",
};
const FROM_HEIGHT: Record<ConvertSectionId, number> = { images: 424, docx: 248, xlsx: 248, pdfa: 208, markdown: 248, text: 248 };

function resultOf(props: ConvertModalProps): Feedback | null {
  const { state, pdfaResult, documentResult, imagesResult } = props;
  if (state.tab === "toPdf") return null;
  if (state.section === "images") return imagesResult ? { tone: "success", title: `Saved ${imagesResult.count} ${imagesResult.count === 1 ? "image" : "images"} (${bytes(imagesResult.bytes)})`, detail: middleTruncate(imagesResult.path, 62) } : null;
  if (state.section === "pdfa") {
    if (!pdfaResult) return null;
    const title = pdfaResult.conformant ? `Saved as PDF/A-${pdfaResult.level} (${bytes(pdfaResult.bytes)})` : `Saved, with ${pdfaResult.warnings.length || "some"} PDF/A ${pdfaResult.warnings.length === 1 ? "warning" : "warnings"}`;
    return { tone: pdfaResult.conformant ? "success" : "info", title, detail: middleTruncate(pdfaResult.path, 62) };
  }
  if (!documentResult || documentResult.format !== state.section) return null;
  const report = documentResult.report;
  const counts = report ? ` · ${(report.words ?? 0).toLocaleString()} words, ${report.tableCount ?? 0} tables` : "";
  return { tone: "success", title: `Saved ${bytes(documentResult.bytes)}${counts}`, detail: middleTruncate(documentResult.path, 62) };
}

function imageRows(props: { state: ConvertModalState; setState: (patch: Patch) => void }): unknown[] {
  const { state, setState } = props;
  const rendering = state.imageMode === "pages";
  return [
    <FormRow label="Export">
      <SegmentedControl id="image-mode" value={state.imageMode} choices={[{ id: "pages", label: "Pages" }, { id: "extract", label: "Pictures Inside" }]} width={CONTROL} onSelect={(imageMode: PdfImageMode) => setState({ imageMode })} />
    </FormRow>,
    <FormRow label="Format">
      <SegmentedControl id="image-format" value={state.imageFormat} choices={[{ id: "jpg", label: "JPG" }, { id: "png", label: "PNG" }]} width={CONTROL} onSelect={(imageFormat: PdfImageFormat) => setState({ imageFormat })} />
    </FormRow>,
    rendering ? (
      <FormRow label="Resolution" hint="Dots per inch">
        <SegmentedControl id="image-dpi" value={state.imageDpi} choices={CONVERT_IMAGE_DPIS.map((dpi) => ({ id: dpi, label: `${dpi}` }))} width={CONTROL} onSelect={(imageDpi) => setState({ imageDpi })} />
      </FormRow>
    ) : null,
    rendering && state.imageFormat === "jpg" ? (
      <FormRow label="Quality">
        <SegmentedControl id="image-quality" value={state.imageQuality} choices={CONVERT_QUALITY_PRESETS.map((preset) => ({ id: preset.value, label: `${preset.value}%` }))} width={CONTROL} onSelect={(imageQuality) => setState({ imageQuality })} />
      </FormRow>
    ) : null,
  ];
}

function FromPdf(props: ConvertModalProps & { invalid: boolean; run: () => void }) {
  const { state, setState, pageCount } = props;
  const rows = [
    ...(state.section === "images" ? imageRows(props) : []),
    state.section === "pdfa" ? null : (
      <FormRow label="Pages">
        <div class="w-[246px]">
          <Field value={state.pageRange} placeholder={pageCount > 1 ? `All, or 1-3, ${pageCount}` : "All"} invalid={props.invalid} onChange={(pageRange) => setState({ pageRange })} onSubmit={props.run} />
        </div>
      </FormRow>
    ),
  ].filter(Boolean);
  return (
    <div class="flex flex-col gap-3">
      <Lead text={ABOUT[state.section]} />
      {rows.length ? <Group rows={rows} /> : null}
      {state.section === "pdfa" && props.pdfaResult?.warnings.length ? (
        <div class="flex flex-col gap-1 px-1">
          {props.pdfaResult.warnings.map((warning, index) => (
            <div key={`pdfa-warning-${index}`} class={`leading-normal ${TEXT.quiet}`}>{warning}</div>
          ))}
        </div>
      ) : null}
    </div>
  );
}

function ToPdf(props: ConvertModalProps) {
  const { state, setState } = props;
  const count = state.imagePaths.length;
  const fitted = state.pageSize === "fit";
  return (
    <div class="flex flex-col flex-1 min-h-0 gap-3">
      <div class="flex flex-row items-center justify-between h-7 shrink-0">
        <div class={`px-1 ${TEXT.quiet}`}>{count ? `${count} ${count === 1 ? "image" : "images"}, one per page` : "One image per page"}</div>
        <Button id="convert-add" label="Add Images…" icon="plus" kind="link" small onClick={props.onPickImages} />
      </div>
      {count ? (
        <ScrollView key="convert-images" direction="vertical" class={`flex-1 min-h-0 ${CARD}`}>
          <div class="flex flex-col p-1">
            {state.imagePaths.map((path, index) => (
              <FileRow
                id={`image-${index}`}
                index={index}
                name={path.split(/[\\/]/).pop() ?? path}
                icon="photo"
                first={index === 0}
                last={index === count - 1}
                onMove={(delta) => setState((current) => ({ imagePaths: moveImageItem(current.imagePaths, index, delta) }))}
                onRemove={() => setState((current) => ({ imagePaths: current.imagePaths.filter((_, at) => at !== index) }))}
              />
            ))}
          </div>
        </ScrollView>
      ) : (
        <div class={`flex flex-col flex-1 min-h-0 ${CARD}`}>
          <EmptyNote icon="photo" title="Add JPG or PNG Images" />
        </div>
      )}
      <Group
        rows={[
          <FormRow label="Page size">
            <SegmentedControl id="page-size" value={state.pageSize} choices={IMAGE_TO_PDF_SIZES} width={CONTROL} onSelect={(pageSize) => setState({ pageSize })} />
          </FormRow>,
          fitted ? null : (
            <FormRow label="Orientation">
              <SegmentedControl id="page-turn" value={state.landscape ? "landscape" : "portrait"} choices={[{ id: "portrait", label: "Portrait" }, { id: "landscape", label: "Landscape" }]} width={CONTROL} onSelect={(turn) => setState({ landscape: turn === "landscape" })} />
            </FormRow>
          ),
          fitted ? null : (
            <FormRow label="Margins">
              <SegmentedControl id="page-margin" value={state.margin} choices={IMAGE_TO_PDF_MARGINS} width={CONTROL} onSelect={(margin) => setState({ margin })} />
            </FormRow>
          ),
        ]}
      />
    </div>
  );
}

export function ConvertModal(props: ConvertModalProps) {
  const { state, setState, pageCount } = props;
  const toPdf = state.tab === "toPdf";
  const pages = parseConvertPageRange(state.pageRange, pageCount);
  const invalid = pages !== null && pages.length === 0;
  const count = pages ? pages.length : pageCount;
  const name = toPdf ? "" : state.section === "images" ? suggestedExportName(props.docName, state.imageFormat, { multiPage: count > 1, mode: state.imageMode }) : suggestedExportName(props.docName, state.section);
  const run = () => {
    if (props.busy) return;
    if (toPdf) {
      const fitted = state.pageSize === "fit";
      if (state.imagePaths.length) props.onImagesToPdf({ paths: state.imagePaths, pageSize: state.pageSize, marginPt: fitted ? 0 : marginPoints(state.margin), landscape: !fitted && state.landscape });
      return;
    }
    if (state.section === "pdfa") {
      props.onConvertPdfA({ level: state.pdfaLevel });
      return;
    }
    if (invalid) return;
    const chosen = pages ? { pages } : {};
    if (state.section === "images") props.onExportImages({ format: state.imageFormat, dpi: state.imageDpi, quality: state.imageQuality, mode: state.imageMode, ...chosen });
    else props.onExportDocument({ format: state.section, ...chosen });
  };
  const short = state.imageMode === "extract" ? 86 : state.imageFormat === "png" ? 43 : 0;
  const height = toPdf ? TALLEST : FROM_HEIGHT[state.section] - (state.section === "images" ? short : 0);
  return (
    <Sheet
      id="convert"
      title="Convert"
      subtitle={props.docName}
      width={WIDTH}
      height={height}
      tallest={TALLEST}
      room={props.room}
      fill={toPdf}
      feedback={props.feedback ?? (invalid && !toPdf && state.section !== "pdfa" ? { tone: "error", title: `Enter pages between 1 and ${pageCount}.` } : resultOf(props))}
      tabs={<SegmentedControl id="convert-tabs" value={toPdf ? FROM_IMAGES : state.section} choices={TABS} width={innerWidth(WIDTH, props.room)} onSelect={(id) => setState(id === FROM_IMAGES ? { tab: "toPdf" } : { tab: "fromPdf", section: id })} />}
      extra={name ? <div class={`truncate ${TEXT.quiet}`}>{middleTruncate(name, 36)}</div> : null}
      primary={{ label: toPdf ? "Create PDF…" : "Export…", disabled: props.busy || (toPdf ? !state.imagePaths.length : invalid && state.section !== "pdfa"), onPress: run }}
      cancel="Close"
      onClose={props.onClose}
    >
      {toPdf ? <ToPdf {...props} /> : <FromPdf {...props} invalid={invalid} run={run} />}
    </Sheet>
  );
}
