// Talks to the workers.

import type { Answer, Placed, Problem, Region, World, Moment, Failure } from "./engine.ts";

let program: Promise<WebAssembly.Module> | null = null;
const compiler = () =>
  (program ??= WebAssembly.compileStreaming(fetch(new URL("mesh.wasm", document.baseURI))).catch(async () =>
    // Some servers don't say that this is WebAssembly.
    WebAssembly.compile(await (await fetch(new URL("mesh.wasm", document.baseURI))).arrayBuffer())));

export type Event =
  | { on: "shape"; run: number; regions: Region[]; walls: number[] }
  | { on: "frame"; run: number; t: number; end: number; layers: Float32Array[]; flow: Float32Array | null; readings: Float64Array }
  | { on: "failed"; run: number; problems: Problem[] }
  | { on: "done"; run: number; now: Moment; took: number }
  | { on: "progress"; note: string; done: number };

export class Job {
  private worker = new Worker(new URL("worker.js", document.baseURI), { type: "module" });
  private waiting = new Map<number, [(v: never) => void, (e: Error) => void]>();
  private next = 1;
  private ready: Promise<void>;
  on: (e: Event) => void = () => {};
  dead = false;

  constructor() {
    this.ready = new Promise((ok, no) => {
      this.worker.onmessage = (e) => {
        const m = e.data;
        if (m.on === "ready") ok();
        else if (m.on === "reply") { this.waiting.get(m.id)?.[0](m.value as never); this.waiting.delete(m.id); }
        else if (m.on === "broken") {
          this.dead = true;
          console.error(m.message);
          for (const w of this.waiting.values()) w[1](new Error(m.message));
          this.waiting.clear();
          this.on({ on: "failed", run: -1, problems: [{ message: "MESH itself broke on this program. That is a bug in MESH, not in your program.", hint: m.message.slice(0, 300), severity: "error", file: null, from: null, to: null }] });
        } else this.on(m);
      };
      this.worker.onerror = (e) => { this.dead = true; no(new Error(e.message)); };
      compiler().then((module) => this.worker.postMessage({ do: "load", module }), no);
    });
  }
  async send(m: Record<string, unknown>) {
    await this.ready;
    this.worker.postMessage(m);
  }
  async request<T>(m: Record<string, unknown>): Promise<T> {
    await this.ready;
    const id = this.next++;
    return new Promise<T>((ok, no) => {
      this.waiting.set(id, [ok as never, no]);
      this.worker.postMessage({ ...m, id });
    });
  }
  open(text: string) { return this.request<World | Failure>({ do: "open", text }); }
  ask(text: string, values: number[], question: string) {
    return this.request<{ answer: Answer; trail: Float32Array | null } | { error: Problem }>({ do: "ask", text, values, question });
  }
  challenge(all: boolean) { return this.request<Answer | null>({ do: "challenge", all }); }
  run(run: number, values: number[], place: Placed | null) { return this.send({ do: "run", run, values, place }); }
  end() {
    this.dead = true;
    this.worker.terminate();
    for (const w of this.waiting.values()) w[1](new Error("stopped"));
    this.waiting.clear();
  }
}

/** Offsets come as bytes; the page counts UTF-16 units. */
export function offsets(text: string): { toPage: (b: number) => number; toBytes: (i: number) => number } {
  if (/^[\x00-\x7f]*$/.test(text)) return { toPage: (b) => b, toBytes: (i) => i };
  const at: number[] = [];
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    at.push(bytes);
    const c = text.charCodeAt(i);
    bytes += c < 0x80 ? 1 : c < 0x800 ? 2 : c >= 0xd800 && c < 0xdc00 ? 4 : c >= 0xdc00 && c < 0xe000 ? 0 : 3;
  }
  at.push(bytes);
  return {
    toBytes: (i) => at[Math.max(0, Math.min(text.length, i))],
    toPage: (b) => { let lo = 0, hi = at.length - 1; while (lo < hi) { const m = (lo + hi) >> 1; if (at[m] < b) lo = m + 1; else hi = m; } return lo; },
  };
}
