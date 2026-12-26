import { spawnSync } from "node:child_process";
import { deflateSync, crc32 } from "node:zlib";

export function run(command, args, options = {}) {
  const result = spawnSync(command, args, { encoding: "utf8", timeout: 20_000, ...options });
  if (result.error || result.status !== 0) throw new Error(`${command} ${args.join(" ")}: ${result.error?.message ?? String(result.stderr).slice(-400)}`);
  return result.stdout;
}

export function solidPng([r, g, b], size = 64) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const raw = Buffer.alloc((size * 3 + 1) * size);
  for (let y = 0; y < size; y += 1) for (let x = 0; x < size; x += 1) raw.set([r, g, b], y * (size * 3 + 1) + 1 + x * 3);
  const head = Buffer.alloc(13);
  head.writeUInt32BE(size, 0);
  head.writeUInt32BE(size, 4);
  head[8] = 8;
  head[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", head), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

export function grab(display, area) {
  const result = spawnSync("ffmpeg", ["-v", "error", "-f", "x11grab", "-draw_mouse", "0", "-video_size", `${area.width}x${area.height}`,
    "-i", `${display}+${area.x},${area.y}`, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], { timeout: 15_000, maxBuffer: 1 << 26 });
  if (result.status !== 0 || result.stdout.length !== area.width * area.height * 3) throw new Error(`no screenshot of ${JSON.stringify(area)}: ${String(result.stderr).slice(-300)}`);
  return { ...area, pixels: result.stdout };
}

export function savePng(display, area, path) {
  run("ffmpeg", ["-v", "error", "-y", "-f", "x11grab", "-draw_mouse", "1", "-video_size", `${area.width}x${area.height}`, "-i", `${display}+${area.x},${area.y}`, "-frames:v", "1", path]);
}

function hueOf(r, g, b) {
  const max = Math.max(r, g, b);
  const spread = max - Math.min(r, g, b);
  if (!spread) return { hue: 0, spread };
  const turn = max === r ? ((g - b) / spread + 6) % 6 : max === g ? (b - r) / spread + 2 : (r - g) / spread + 4;
  return { hue: turn * 60, spread };
}

export function colourBlobs(shot, colour, { spread = 60, hueSlack = 12, minPixels = 60, gap = 6 } = {}) {
  const want = hueOf(...colour).hue;
  const rows = [];
  for (let y = 0; y < shot.height; y += 1) {
    for (let x = 0; x < shot.width; x += 1) {
      const at = (y * shot.width + x) * 3;
      const seen = hueOf(shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2]);
      const off = Math.abs(((seen.hue - want + 540) % 360) - 180);
      if (seen.spread >= spread && off <= hueSlack) rows.push([x, y]);
    }
  }
  const blobs = [];
  for (const [x, y] of rows) {
    const near = blobs.filter((b) => x >= b.x0 - gap && x <= b.x1 + gap && y >= b.y0 - gap && y <= b.y1 + gap);
    const blob = near[0] ?? { x0: x, x1: x, y0: y, y1: y, count: 0 };
    if (!near.length) blobs.push(blob);
    for (const other of near.slice(1)) {
      Object.assign(blob, { x0: Math.min(blob.x0, other.x0), x1: Math.max(blob.x1, other.x1), y0: Math.min(blob.y0, other.y0), y1: Math.max(blob.y1, other.y1), count: blob.count + other.count });
      blobs.splice(blobs.indexOf(other), 1);
    }
    Object.assign(blob, { x0: Math.min(blob.x0, x), x1: Math.max(blob.x1, x), y0: Math.min(blob.y0, y), y1: Math.max(blob.y1, y), count: blob.count + 1 });
  }
  return blobs.filter((b) => b.count >= minPixels).map((b) => ({ x: shot.x + Math.round((b.x0 + b.x1) / 2), y: shot.y + Math.round((b.y0 + b.y1) / 2), width: b.x1 - b.x0 + 1, height: b.y1 - b.y0 + 1, count: b.count }));
}

export function rightmostLabel(before, after, { change = 60, dark = 130, wordGap = 12 } = {}) {
  const inked = [];
  for (let y = 0; y < after.height; y += 1) {
    for (let x = 0; x < after.width; x += 1) {
      const at = (y * after.width + x) * 3;
      const luma = (p) => 0.3 * p[at] + 0.59 * p[at + 1] + 0.11 * p[at + 2];
      if (luma(after.pixels) < dark && Math.abs(luma(after.pixels) - luma(before.pixels)) > change) inked.push([x, y]);
    }
  }
  if (inked.length < 20) return null;
  const columns = [...new Set(inked.map(([x]) => x))].sort((a, b) => a - b);
  let start = columns.length - 1;
  while (start > 0 && columns[start] - columns[start - 1] <= wordGap) start -= 1;
  const part = inked.filter(([x]) => x >= columns[start]);
  const ys = part.map(([, y]) => y);
  return { x: after.x + Math.round((columns[start] + columns.at(-1)) / 2), y: after.y + Math.round((Math.min(...ys) + Math.max(...ys)) / 2), width: columns.at(-1) - columns[start] + 1 };
}

export function childWindows(listing) {
  return listing.split("\n").flatMap((line) => {
    const m = /^\s+(0x[0-9a-f]+) .*?\s(\d+)x(\d+)[+-]-?\d+[+-]-?\d+\s+\+(-?\d+)\+(-?\d+)\s*$/.exec(line);
    return m ? [{ id: String(Number(m[1])), x: Number(m[4]), y: Number(m[5]), width: Number(m[2]), height: Number(m[3]) }] : [];
  });
}
