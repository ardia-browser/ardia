export const DONE = "[DONE]";

export class SseReader {
  private buffer = "";
  private lines: string[] = [];

  push(chunk: string): string[] {
    this.buffer += chunk;
    const parts = this.buffer.split("\n");
    this.buffer = parts.pop() ?? "";
    const payloads: string[] = [];
    for (const part of parts) {
      const payload = this.feed(part);
      if (payload !== null) payloads.push(payload);
    }
    return payloads;
  }

  finish(): string[] {
    const payloads: string[] = [];
    if (this.buffer) {
      const payload = this.feed(this.buffer);
      this.buffer = "";
      if (payload !== null) payloads.push(payload);
    }
    const payload = this.feed("");
    if (payload !== null) payloads.push(payload);
    return payloads;
  }

  private feed(line: string): string | null {
    const text = line.endsWith("\r") ? line.slice(0, -1) : line;
    if (text === "") {
      if (this.lines.length === 0) return null;
      const payload = this.lines.join("\n");
      this.lines = [];
      return payload;
    }
    if (text.startsWith(":")) return null;
    if (!text.startsWith("data:")) return null;
    let value = text.slice(5);
    if (value.startsWith(" ")) value = value.slice(1);
    this.lines.push(value);
    return null;
  }
}
