export type Place = { page: number; down: number; left: number };
export type Reason = "jump" | "find";

const MOST = 50;

export class Trail {
  private readonly behind: Place[] = [];
  private readonly ahead: Place[] = [];
  private reason: Reason | null = null;

  get back(): Place | null {
    return this.behind.at(-1) ?? null;
  }

  get forward(): Place | null {
    return this.ahead.at(-1) ?? null;
  }

  get empty(): boolean {
    return !this.behind.length && !this.ahead.length;
  }

  left(from: Place, reason: Reason): void {
    this.ahead.length = 0;
    if (reason === "find" && this.reason === "find") return;
    this.reason = reason;
    this.behind.push(from);
    if (this.behind.length > MOST) this.behind.shift();
  }

  go(direction: -1 | 1, from: Place): Place | null {
    const [taken, given] = direction < 0 ? [this.behind, this.ahead] : [this.ahead, this.behind];
    const to = taken.pop();
    if (!to) return null;
    this.reason = null;
    given.push(from);
    return to;
  }

  moved(): void {
    this.reason = null;
  }

  clear(): void {
    this.behind.length = this.ahead.length = 0;
    this.reason = null;
  }
}
