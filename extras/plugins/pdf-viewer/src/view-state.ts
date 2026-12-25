import { initialCompareViewState } from "./compare.ts";
import type { CompareResult, CompareViewState } from "./compare.ts";
import { initialConvertState } from "./convert.ts";
import type { ConvertDocumentResult, ConvertImagesResult, ConvertModalState, ConvertPdfAResult } from "./convert.ts";
import { initialLayoutModalState } from "./layout-ops.ts";
import type { LayoutModalState } from "./layout-ops.ts";
import { initialOrganizeState } from "./organize.ts";
import type { OrganizeState } from "./organize.ts";
import { initialSecurityState } from "./security.ts";
import type { SecurityModalState } from "./security.ts";

export type ToolSheet = "organize" | "security" | "convert" | "layout" | "compare" | "shortcuts";
export type Hint = { text: string; x: number; bar: string };
export type SignatureMode = "draw" | "type";

export type Ui = {
  menu: boolean;
  grabs: number;
  toolsHub: boolean;
  hubTool: string | null;
  sheet: ToolSheet | null;
  styling: boolean;
  recording: string | null;
  conflict: string | null;
  jump: boolean;
  jumpText: string;
  hint: Hint | null;
  password: string;
  hoveredThumb: number | null;
  thumbScroll: number;
  thumbHeight: number;
  outlineScroll: number;
  notesScroll: number;
  outlineOpen: Record<string, boolean>;
  signatureMode: SignatureMode;
  signatureStrokes: Array<Array<[number, number]>>;
  signatureDrawing: boolean;
  signatureText: string;
  signatureRemember: boolean;
  organize: OrganizeState;
  security: SecurityModalState;
  convert: ConvertModalState;
  convertPdfa: ConvertPdfAResult | null;
  convertDoc: ConvertDocumentResult | null;
  convertImages: ConvertImagesResult | null;
  layout: LayoutModalState;
  compareLoading: boolean;
  compareError: string | null;
  compareResult: CompareResult | null;
  compare: CompareViewState;
};

export const SIGNATURE_PAD = { width: 360, height: 140 };

export function initialUi(): Ui {
  return {
    menu: false,
    grabs: 0,
    toolsHub: false,
    hubTool: null,
    sheet: null,
    styling: false,
    recording: null,
    conflict: null,
    jump: false,
    jumpText: "",
    hint: null,
    password: "",
    hoveredThumb: null,
    thumbScroll: 0,
    thumbHeight: 600,
    outlineScroll: 0,
    notesScroll: 0,
    outlineOpen: {},
    signatureMode: "draw",
    signatureStrokes: [],
    signatureDrawing: false,
    signatureText: "",
    signatureRemember: true,
    organize: initialOrganizeState({ pageCount: 0 }),
    security: initialSecurityState("compress"),
    convert: initialConvertState(),
    convertPdfa: null,
    convertDoc: null,
    convertImages: null,
    layout: initialLayoutModalState("numbers"),
    compareLoading: false,
    compareError: null,
    compareResult: null,
    compare: initialCompareViewState(null),
  };
}

export type SetUi = (patch: Partial<Ui> | ((current: Ui) => Partial<Ui>)) => void;
