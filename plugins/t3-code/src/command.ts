export type ProcessPort = {
  spawn: (command: string, args: string[], env: Record<string, string>) => Promise<{ id: number }>;
  closeStdin: (id: number) => unknown;
  kill: (id: number) => Promise<unknown>;
  onOutput: (listener: (event: { id: number; stream: "stdout" | "stderr"; data: string }) => void) => void;
  onExit: (listener: (event: { id: number; code: number | null }) => void) => void;
};

export type Choice = [command: string, args: string[], env?: Record<string, string>];
export type Answer = { out: string | null; why: string; started: boolean };
type Job = { out: string; err: string; code: number | null; ended: boolean; done: (() => void) | null };
const MAX_OUTPUT = 8 * 1024 * 1024;
const MAX_ERROR = 4096;

export function lastLine(text: string): string {
  const lines = text.replace(/\u001b\[[0-9;]*m/g, "").split("\n").map((one) => one.trim()).filter(Boolean);
  return (lines.at(-1) ?? "").slice(0, 200);
}

export class Commands {
  private readonly port: ProcessPort;
  private readonly jobs = new Map<number, Job>();
  private starting = 0;

  constructor(port: ProcessPort) {
    this.port = port;
    port.onOutput((event) => {
      const job = this.job(event.id);
      if (!job) return;
      if (event.stream === "stderr") job.err = (job.err + event.data).slice(-MAX_ERROR);
      else if (job.out.length < MAX_OUTPUT) job.out += event.data;
    });
    port.onExit((event) => {
      const job = this.job(event.id);
      if (!job) return;
      job.code = event.code;
      job.ended = true;
      job.done?.();
    });
  }

  private job(id: number): Job | null {
    const known = this.jobs.get(id);
    if (known || this.starting === 0) return known ?? null;
    const early: Job = { out: "", err: "", code: null, ended: false, done: null };
    this.jobs.set(id, early);
    return early;
  }

  async run(command: string, args: string[], timeoutMs = 8000): Promise<string | null> {
    return (await this.ask([command, args], timeoutMs)).out;
  }

  private async ask([command, args, env = {}]: Choice, timeoutMs: number): Promise<Answer> {
    this.starting++;
    let id: number;
    try {
      id = (await this.port.spawn(command, args, env)).id;
      this.job(id);
    } catch {
      return { out: null, why: "", started: false };
    } finally {
      this.starting--;
    }
    const job = this.jobs.get(id);
    if (!job) return { out: null, why: "", started: true };
    try {
      this.port.closeStdin(id);
    } catch {}
    if (!job.ended) {
      await new Promise<void>((resolve) => {
        const timer = setTimeout(() => {
          void this.port.kill(id).catch(() => {});
          resolve();
        }, timeoutMs);
        job.done = () => {
          clearTimeout(timer);
          resolve();
        };
      });
    }
    this.jobs.delete(id);
    if (!job.ended) return { out: null, why: "It took too long to answer.", started: true };
    return { out: job.code === 0 ? job.out : null, why: lastLine(job.err), started: true };
  }

  async first(choices: Choice[], timeoutMs = 8000): Promise<Answer> {
    let answer: Answer = { out: null, why: "", started: false };
    for (const choice of choices) {
      const next = await this.ask(choice, timeoutMs);
      if (next.out !== null) return next;
      if (next.started) answer = next;
    }
    return answer;
  }
}
