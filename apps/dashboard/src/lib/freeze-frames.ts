import { imageUuids, nativeFrame, type NativeFrame } from "./native-frames.ts";

const OWN_IMAGE = /^(Ardia|Chromium Framework|hermes)/;
const SYSTEM_IMAGE = "system";
const SIGNATURE_LEAF_FRAMES = 8;

const isOwn = (f: NativeFrame) => OWN_IMAGE.test(f.image || f.raw);

function leafFirstFrames(framesJson: string, imagesJson: string): NativeFrame[] {
  const frames = JSON.parse(framesJson) as { function?: unknown; module?: unknown; image_offset?: unknown }[];
  if (!Array.isArray(frames)) return [];
  const images = imageUuids(imagesJson);
  return frames
    .slice()
    .reverse()
    .map((f) => nativeFrame(f, images));
}

export function topOwnFrames(framesJson: string, imagesJson = "", limit = 3): NativeFrame[] {
  try {
    return leafFirstFrames(framesJson, imagesJson).filter(isOwn).slice(0, limit);
  } catch {
    return [];
  }
}

export function signatureFrames(framesJson: string, imagesJson = "", limit = 3): NativeFrame[] {
  try {
    const frames = leafFirstFrames(framesJson, imagesJson);
    const leaf = frames.slice(0, SIGNATURE_LEAF_FRAMES);
    const stalledInSystemCode =
      leaf.length === SIGNATURE_LEAF_FRAMES && leaf.some((f) => f.image === SYSTEM_IMAGE) && !leaf.some(isOwn);
    return stalledInSystemCode ? leaf : topOwnFrames(framesJson, imagesJson, limit);
  } catch {
    return [];
  }
}
