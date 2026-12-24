export const STROKE_CORNERS = 8;

const fract = (value: number) => value - Math.floor(value);

function hash12(x: number, y: number) {
  const ax = fract(x * 0.1031);
  const ay = fract(y * 0.1031);
  const lift = ax * (ay + 33.33) + ay * (ax + 33.33) + ax * (ax + 33.33);
  return fract((ax + ay + 2 * lift) * (ax + lift));
}

export function strokeOrder(columns: number, rows: number, origin: number) {
  const count = columns * rows;
  const order = new Float32Array(count);
  for (let slot = 0; slot < count; slot++) {
    order[slot] = hash12((slot % columns) + origin + 7.13, Math.floor(slot / columns) + origin + 7.13);
  }
  const topFirst = new Uint32Array(count).map((_, slot) => slot).sort((a, b) => order[b] - order[a]);
  const slots = new Uint16Array(count * 2);
  topFirst.forEach((slot, i) => {
    slots[i * 2] = slot % columns;
    slots[i * 2 + 1] = Math.floor(slot / columns);
  });
  return slots;
}
