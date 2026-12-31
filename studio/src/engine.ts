// The compiler, as seen from JavaScript. It runs in workers and in the tests alike.

export type Unit = { label: string; factor: number; offset: number };
export type Shape =
  | { k: "circle" | "rect" | "line" | "box" | "sphere" | "point"; v: number[] }
  | { k: "any" | "both"; a: Shape; b: Shape }
  | { k: "outside"; a: Shape };
export type Region = { role: "let" | "fill" | "wall" | "hold" | "watch"; name: string; shape: Shape; at: { file: number; from: number; to: number; line: number } };
export type Problem = { message: string; hint: string | null; severity: "error" | "warning"; file: number | null; from: number | null; to: number | null };
export type Param = { name: string; unit: Unit; value: number; lo: number; hi: number; sigma: number | null; file: number; from: number; to: number };
export type Watch = { name: string; unit: Unit; tally: boolean; from: number; to: number };
export type Show = { text: string; palette: string; field: number | null; vector: boolean; unit: Unit | null };
export type World = {
  ok: true; name: string; dims: number; n: number[]; h: number; size: number[]; wrap: boolean[]; count: number;
  problems: Problem[]; cells: [number, number][][] | null;
  fields: { name: string; unit: Unit | null; vector: boolean }[];
  params: Param[]; watches: Watch[]; shows: Show[];
  data: { watch: string; points: [number, number][] }[];
  scenarios: string[]; questions: { text: string; line: number; from: number; to: number }[];
  duration: number; steady: boolean; time: Unit; kernels: number;
  open: [number, number][]; regions: Region[]; values: number[]; walls: number[];
  /** What it is drawn as, and what everything is made of unless said otherwise. */
  model: string | null; base: string | null;
};
export type Bar = { label: string; line: number; file: number | null; from: number | null; to: number | null; value: number; change: number; share: number; text: string };
export type Part =
  | { kind: "text"; text: string }
  | { kind: "warning"; text: string }
  | { kind: "bars"; title: string; base: number; unit: string; bars: Bar[] }
  | { kind: "table"; title: string; head: string[]; rows: string[][] }
  | { kind: "curve"; title: string; x: string; y: string; limit: number | null; series: { name: string; dots: boolean; points: [number, number][] }[] };
export type Placed = { field: string; value: string; to: number; cells: number[] };
export type Fate = "held" | "close" | "mended" | "broke" | "open";
export type Trial = { fate: Fate; text: string; checks: { name: string; fate: Fate; text: string }[] };
export type Answer = {
  trial: Trial | null;
  question: string; headline: string; parts: Part[]; ok: boolean | null; runs: number; plain: string;
  changes: { name: string; value: number; text: string }[]; place: Placed | null; trail: number;
};
export type Moment = { t: number; end: number; steps: number; steady: boolean; implicit: boolean; precise: boolean };
export type Failure = { ok: false; problems: Problem[] };

type Raw = Record<string, (...a: number[]) => number> & { memory: WebAssembly.Memory; __indirect_function_table: WebAssembly.Table };

const MATHS = ["exp", "log", "sin", "cos", "tan", "tanh", "pow", "noise"];

export class Engine {
  private x!: Raw;
  /** Called while a question is being worked on, from 0 to 1. */
  progress: (note: string, done: number) => void = () => {};
  /** Set when the compiler itself broke; it can't be used after that. */
  broken: string | null = null;

  static async load(module: WebAssembly.Module): Promise<Engine> {
    const e = new Engine();
    const inst = await WebAssembly.instantiate(module, {
      env: {
        mesh_link: (p: number, n: number, count: number) => e.link(p, n, count),
        mesh_progress: (p: number, n: number, done: number) => e.progress(e.read(p, n), done),
        mesh_panic: (p: number, n: number) => { e.broken = e.read(p, n); },
      },
    });
    e.x = inst.exports as unknown as Raw;
    e.x.mesh_init();
    return e;
  }

  /** Places a compiled world beside the compiler, sharing its memory. */
  private link(p: number, n: number, count: number): number {
    try {
      const table = this.x.__indirect_function_table;
      const base = table.grow(count);
      const maths = Object.fromEntries(MATHS.map((m) => [m, this.x["m_" + m]]));
      const code = new Uint8Array(this.x.memory.buffer, p, n).slice();
      new WebAssembly.Instance(new WebAssembly.Module(code), {
        mesh: { memory: this.x.memory, table, base: new WebAssembly.Global({ value: "i32" }, base), ...maths },
      });
      return base;
    } catch (err) {
      console.error(err);
      return -1;
    }
  }

  private read(p: number, n: number): string {
    return new TextDecoder().decode(new Uint8Array(this.x.memory.buffer, p, n));
  }
  private out(): Uint8Array {
    return new Uint8Array(this.x.memory.buffer, this.x.mesh_out(), this.x.mesh_len()).slice();
  }
  private json<T>(): T {
    return JSON.parse(new TextDecoder().decode(this.out()));
  }
  /** Calls a function that takes text (and maybe a number), and tidies up after it. */
  private give(name: string, s: string, ...rest: number[]): number {
    const b = new TextEncoder().encode(s);
    const p = this.x.mesh_alloc(b.length);
    new Uint8Array(this.x.memory.buffer, p, b.length).set(b);
    try {
      return this.x[name](p, b.length, ...rest);
    } finally {
      if (!this.broken) this.x.mesh_free(p, b.length);
    }
  }

  words(): { version: string; words: Record<string, string[]>; functions: string[]; help: { name: string; about: string; example: string }[]; library: { name: string; text: string }[] } {
    this.x.mesh_words();
    return this.json();
  }
  lint(text: string): { problems: Problem[]; symbols: { kind: string; name: string; at: { from: number; to: number; line: number } }[] | null } {
    this.give("mesh_lint", text);
    return this.json();
  }
  hover(text: string, at: number): { from: number; to: number; title: string; about: string } | null {
    this.give("mesh_hover", text, at);
    return this.json();
  }
  complete(text: string, at: number): { label: string; kind: string; detail: string }[] {
    this.give("mesh_complete", text, at);
    return this.json();
  }
  open(text: string): World | Failure {
    this.give("mesh_open", text);
    return this.json();
  }
  set(values: number[]): { regions: Region[]; walls: number[] } {
    const p = this.x.mesh_alloc(values.length * 8);
    new Uint8Array(this.x.memory.buffer, p, values.length * 8).set(new Uint8Array(new Float64Array(values).buffer));
    this.x.mesh_set(p, values.length);
    this.x.mesh_free(p, values.length * 8);
    return this.json();
  }
  scenario(name: string): number[] {
    this.give("mesh_scenario", name);
    return this.json();
  }
  place(p: Placed | null) {
    this.give("mesh_place", JSON.stringify(p));
  }
  start(): Failure | null {
    return this.x.mesh_start() ? null : this.json();
  }
  /** Goes on to the next moment worth showing. */
  advance(): { more: boolean; now: Moment } | Failure {
    const r = this.x.mesh_advance();
    return r < 0 ? this.json<Failure>() : { more: r > 0, now: this.json<Moment>() };
  }
  frame(show: number): Float32Array | Failure {
    return this.x.mesh_frame(show) ? new Float32Array(this.out().buffer) : this.json<Failure>();
  }
  vector(field: number): Float32Array {
    this.x.mesh_vector(field);
    return new Float32Array(this.out().buffer);
  }
  readings(): Float64Array {
    this.x.mesh_readings();
    return new Float64Array(this.out().buffer);
  }
  palette(name: string): Uint8Array {
    this.give("mesh_palette", name);
    return this.out();
  }
  ask(q: string): { answer: Answer; trail: Float32Array | null } | { error: Problem } {
    this.give("mesh_ask", q);
    const a = this.json<Answer & { error?: Problem }>();
    if (a.error) return { error: a.error };
    return { answer: a, trail: a.trail ? new Float32Array(this.x.memory.buffer, this.x.mesh_trail(), a.trail).slice() : null };
  }
  /** Tries to break the latest answer; `all` spares no cost. */
  challenge(all: boolean): Answer | null {
    this.x.mesh_challenge(all ? 1 : 0);
    const a = this.json<(Answer & { error?: Problem }) | null>();
    return a && !a.error ? a : null;
  }
  code(kind: "ir" | "adjoint" | "llvm" | "wasm"): Uint8Array {
    this.give("mesh_code", kind);
    return this.out();
  }
}
