export type Spring = { value: number; velocity: number; target: number };

export const ZOOM_RESPONSE = 0.24;
export const SLIDE_RESPONSE = 0.28;
export const FRAME_MS = 8;
export const LONGEST_STEP = 0.032;
export const FAR = 0.45;

export const springAt = (value: number, target = value): Spring => ({ value, velocity: 0, target });

export function step(spring: Spring, seconds: number, response: number): Spring {
  const pace = (2 * Math.PI) / response;
  const away = spring.value - spring.target;
  const pull = spring.velocity + pace * away;
  const fade = Math.exp(-pace * seconds);
  return { target: spring.target, value: spring.target + (away + pull * seconds) * fade, velocity: (spring.velocity - pace * pull * seconds) * fade };
}

export function rests(spring: Spring, slack: number): boolean {
  return Math.abs(spring.value - spring.target) < slack && Math.abs(spring.velocity) < slack * 30;
}

export function toward(spring: Spring, target: number): Spring {
  return { ...spring, target };
}

export function nearStart(from: number, to: number, view: number): number {
  const most = view * FAR;
  return Math.abs(to - from) <= view ? from : to - Math.sign(to - from) * most;
}

export function dips(sincePress: number): number {
  const DOWN = 50;
  const UP = 130;
  if (sincePress < 0 || sincePress >= DOWN + UP) return 1;
  const depth = sincePress < DOWN ? 1 - (1 - sincePress / DOWN) ** 2 : (1 - (sincePress - DOWN) / UP) ** 3;
  return 1 - 0.12 * depth;
}
