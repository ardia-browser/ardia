import { Canvas, Icon } from "ardia/widgets";
import { px } from "../look.ts";
import { buildSignature } from "../store.ts";
import type { DocumentStore, Registry } from "../store.ts";
import type { SavedSignature } from "../types.ts";
import { SIGNATURE_PAD } from "../view-state.ts";
import type { SetUi, Ui } from "../view-state.ts";
import { Button, CheckMark, Field, GlassBar, IconButton, Presence, Press, SecretField, SectionLabel, SegmentedControl, Sheet, TEXT, Toast, paneLook } from "../ui/index.ts";

type Pointer = { x: number; y: number; pressed?: boolean };

const SAVED_ROW = 44;
const SAVED_SHOWN = 3;

function ToastSpot(props: { id: string; open: boolean; doc: DocumentStore; children?: unknown }) {
  return (
    <div key={`${props.id}-spot`} class={`absolute ${props.doc.toolbarEdge === "top" ? "bottom-12" : "bottom-[108px]"} left-4 right-4 h-10`}>
      <Presence id={props.id} open={props.open} at={{ y: 0 }} away={{ y: 8 }} class="absolute left-0 right-0 flex flex-row justify-center">
        {props.children}
      </Presence>
    </div>
  );
}

export function ProblemPill(props: { doc: DocumentStore; covered: boolean }) {
  const { doc } = props;
  const problem = props.covered || doc.status === "error" ? null : doc.problem;
  return (
    <ToastSpot doc={doc} id="problem" open={!!problem}>
      {problem ? (
        <div class="max-w-[560px]" onMouseDown={() => doc.blockCanvasPointer()}>
          <Toast icon="exclamationmark.triangle" ink="danger" title={problem.title} detail={problem.message}>
            {problem.retry ? <Button id="problem-retry" label="Try Again" kind="link" small onClick={() => void doc.retry()} /> : null}
            <IconButton id="problem-close" icon="xmark" glyph={11} onClick={() => doc.dismissProblem()} />
          </Toast>
        </div>
      ) : null}
    </ToastSpot>
  );
}

export function TrailPill(props: { doc: DocumentStore; covered: boolean; left: number; lift: number }) {
  const { doc, covered, left, lift } = props;
  const open = !covered && !doc.trail.empty && doc.mode === "page";
  const go = (id: string, direction: -1 | 1) => () => {
    doc.blockCanvasPointer();
    doc.tap(id);
    doc.retrace(direction);
  };
  const width = 2 * 28 + 2 + 8;
  return (
    <div key="trail-spot" class={`absolute bottom-[${px(lift)}] left-[${px(left)}] w-[${px(width)}] h-9`}>
      <Presence id="trail" open={open} at={{ y: 0 }} away={{ y: 8 }}>
        {open ? (
          <div onMouseDown={() => doc.blockCanvasPointer()}>
            <GlassBar role="pill" width={width}>
              <IconButton instant id="trail-back" icon="chevron.left" glyph={13 * doc.tapScale("trail-back")} disabled={!doc.trail.back} onClick={go("trail-back", -1)} />
              <IconButton instant id="trail-forward" icon="chevron.right" glyph={13 * doc.tapScale("trail-forward")} disabled={!doc.trail.forward} onClick={go("trail-forward", 1)} />
            </GlassBar>
          </div>
        ) : null}
      </Presence>
    </div>
  );
}

export function StatusPill(props: { doc: DocumentStore; covered: boolean }) {
  const { doc } = props;
  const quiet = props.covered || !!doc.problem;
  const text = quiet ? null : doc.busy ?? doc.notice?.text ?? null;
  return (
    <ToastSpot doc={doc} id="status" open={!!text}>
      {text ? <Toast icon={doc.busy ? "hourglass" : "checkmark.circle.fill"} ink={doc.busy ? "muted" : "success"} title={text} /> : null}
    </ToastSpot>
  );
}

export function PasswordSheet(props: { doc: DocumentStore; ui: Ui; setUi: SetUi; onClose: () => void }) {
  const { doc, ui, setUi } = props;
  const submit = () => {
    if (!ui.password) return;
    const secret = ui.password;
    setUi({ password: "" });
    void doc.submitPassword(secret);
  };
  return (
    <Sheet
      id="password"
      title="This PDF Is Locked"
      width={380}
      height={190}
      room={doc.viewport}
      feedback={doc.passwordWrong ? { tone: "error", title: "That password didn't work. Try again." } : null}
      primary={{ label: "Open", disabled: !ui.password, onPress: submit }}
      onClose={props.onClose}
      fill
    >
      <div class={`shrink-0 truncate ${TEXT.quiet}`}>{`Enter the password for ${doc.name}.`}</div>
      <SecretField focus value={ui.password} placeholder="Password" invalid={doc.passwordWrong} onChange={(password) => setUi({ password })} onSubmit={submit} />
    </Sheet>
  );
}

function SavedRow(props: { signature: SavedSignature; onPlace: () => void; onRemove: () => void }) {
  const { signature } = props;
  const scale = Math.min(140 / Math.max(1, signature.width), 28 / Math.max(1, signature.height));
  return (
    <Press id={`saved-${signature.id}`} class="flex flex-row items-center gap-2 h-10 pl-2.5 pr-1.5 rounded-lg border border-border" yields onPress={props.onPlace}>
      {signature.text ? (
        <div class="flex-1 min-w-0 truncate text-[17px] text-foreground">{signature.text}</div>
      ) : (
        <Canvas class="flex-1 min-w-0 h-8" commands={signature.strokes.map((stroke) => ({ type: "polyline", points: stroke.map(([x, y]) => [x * scale + 2, y * scale + 2]), stroke: "foreground", width: 1.5 }))} />
      )}
      <IconButton
        id={`saved-remove-${signature.id}`}
        icon="trash"
        size="s"
        claims
        onClick={props.onRemove}
      />
    </Press>
  );
}

export function SignatureSheet(props: { doc: DocumentStore; registry: Registry; ui: Ui; setUi: SetUi; now: () => number; onClose: () => void }) {
  const { doc, registry, ui, setUi } = props;
  const drawing = ui.signatureMode === "draw";
  const saved = registry.signatures;
  const shown = Math.min(SAVED_SHOWN, saved.length);
  const ready = drawing ? ui.signatureStrokes.some((stroke) => stroke.length > 1) : ui.signatureText.trim().length > 0;
  const place = (signature: SavedSignature, remember: boolean) => {
    setUi({ signatureStrokes: [], signatureText: "", signatureDrawing: false });
    void doc.placeSignature(signature, remember);
  };
  const confirm = () => {
    const signature = buildSignature(`sig-${props.now().toString(36)}`, drawing ? ui.signatureStrokes : [], drawing ? null : ui.signatureText);
    if (signature) place(signature, ui.signatureRemember);
  };
  return (
    <Sheet
      id="signature"
      title="Sign"
      subtitle="Drag it anywhere once it's placed"
      width={SIGNATURE_PAD.width + 42}
      height={304 + (shown ? shown * SAVED_ROW + 26 : 0)}
      room={doc.viewport}
      tabs={
        <SegmentedControl
          id="signature-mode"
          value={ui.signatureMode}
          choices={[
            { id: "draw", label: "Draw" },
            { id: "type", label: "Type" },
          ]}
          width={SIGNATURE_PAD.width}
          onSelect={(signatureMode) => setUi({ signatureMode })}
        />
      }
      extra={
        <Press id="signature-remember" class="flex flex-row items-center gap-2" wash="none" onPress={() => setUi({ signatureRemember: !ui.signatureRemember })}>
          <CheckMark checked={ui.signatureRemember} />
          <div class={TEXT.quiet}>Remember</div>
        </Press>
      }
      primary={{ label: "Place", disabled: !ready, onPress: confirm }}
      onClose={props.onClose}
    >
      {drawing ? (
        <div class={`relative w-[${px(SIGNATURE_PAD.width)}] h-[${px(SIGNATURE_PAD.height)}] rounded-xl border border-border bg-white`}>
          <div class="absolute left-5 right-5 bottom-9 h-px bg-[#d9d9e0]" />
          <Canvas
            class="absolute inset-0 cursor-crosshair"
            commands={ui.signatureStrokes.filter((stroke) => stroke.length > 1).map((stroke) => ({ type: "polyline", points: stroke, stroke: "#1c1c24", width: 2 }))}
            onPointerDown={(event: Pointer) => setUi((current) => ({ signatureDrawing: true, signatureStrokes: [...current.signatureStrokes, [[event.x, event.y]]] }))}
            onPointerMove={(event: Pointer) => {
              if (event.pressed === false) return;
              setUi((current) => {
                if (!current.signatureDrawing || !current.signatureStrokes.length) return {};
                const strokes = current.signatureStrokes.slice();
                strokes[strokes.length - 1] = [...strokes[strokes.length - 1], [event.x, event.y]];
                return { signatureStrokes: strokes };
              });
            }}
            onPointerUp={() => setUi({ signatureDrawing: false })}
          />
          {ui.signatureStrokes.length ? (
            <div key="signature-clear-spot" class="absolute top-1.5 right-1.5">
              <Button id="signature-clear" label="Clear" kind="link" small onClick={() => setUi({ signatureStrokes: [], signatureDrawing: false })} />
            </div>
          ) : (
            <div class="absolute left-0 right-0 bottom-3 flex flex-row justify-center">
              <div class="text-[11px] text-[#8a8a96]">Sign above the line</div>
            </div>
          )}
        </div>
      ) : (
        <div class="flex flex-col gap-3">
          <Field focus value={ui.signatureText} placeholder="Your name" onChange={(signatureText) => setUi({ signatureText })} onSubmit={confirm} />
          <div class="flex flex-row items-center justify-center h-24 px-4 rounded-xl border border-border bg-white">
            <div class="truncate text-[26px] text-[#1c1c24]">{ui.signatureText || " "}</div>
          </div>
        </div>
      )}
      {saved.length ? (
        <div class="flex flex-col gap-1">
          <SectionLabel text="Saved" />
          {saved.map((signature) => (
            <SavedRow key={`saved-row-${signature.id}`} signature={signature} onPlace={() => place(signature, false)} onRemove={() => void registry.removeSignature(signature.id)} />
          ))}
        </div>
      ) : null}
    </Sheet>
  );
}

export function EmptyState(props: { pane: ReturnType<typeof paneLook>; onOpen: () => void; onNew: () => void }) {
  return (
    <div class={`flex flex-col items-center justify-center size-full px-6 text-foreground ${props.pane.corners} ${props.pane.ground}`}>
      <div class="flex flex-row items-center justify-center size-16 rounded-2xl border border-border bg-subtle">
        <Icon name="doc.text" size={28} color="accent" />
      </div>
      <div class={`pt-5 ${TEXT.display}`}>Open a PDF</div>
      <div class="max-w-[360px] pt-1.5 pb-5 text-center text-[13px] leading-normal text-muted">Read, search, mark up, convert and sign. Everything runs on this computer and nothing is uploaded.</div>
      <div class="flex flex-row items-center gap-2">
        <Button id="empty-new" label="New Blank PDF" onClick={() => props.onNew()} />
        <Button id="empty-open" label="Open PDF…" kind="primary" onClick={() => props.onOpen()} />
      </div>
      <div class={`pt-4 ${TEXT.caption}`}>PDF links you open in Ardia show up here too.</div>
    </div>
  );
}
