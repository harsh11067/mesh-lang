// Everything heavy happens here, away from the page. The same file serves three jobs: reading
// source as it is typed, running the world, and answering questions.

import { Engine, type Placed, type World } from "./engine.ts";

export type Ask =
  | { do: "load"; module: WebAssembly.Module }
  | { do: "words"; id: number }
  | { do: "lint" | "open"; id: number; text: string }
  | { do: "hover" | "complete"; id: number; text: string; at: number }
  | { do: "scenario"; id: number; name: string }
  | { do: "code"; id: number; kind: "ir" | "adjoint" | "llvm" | "wasm" }
  | { do: "palette"; id: number; name: string }
  | { do: "run"; run: number; values: number[]; place: Placed | null }
  | { do: "stop" }
  | { do: "challenge"; id: number; all: boolean }
  | { do: "ask"; id: number; text: string; values: number[]; question: string };

let engine: Engine;
let world: World | null = null;
let current = 0;
const say = (m: unknown, move: Transferable[] = []) => postMessage(m, { transfer: move });
const breathe = (() => {
  const c = new MessageChannel(), waiting: (() => void)[] = [];
  c.port1.onmessage = () => waiting.shift()?.();
  return () => new Promise<void>((ok) => { waiting.push(ok); c.port2.postMessage(0); });
})();

async function run(id: number, values: number[], place: Placed | null) {
  const w = world!;
  const { regions, walls } = engine.set(values);
  engine.place(place);
  say({ on: "shape", run: id, regions, walls });
  const bad = engine.start();
  if (bad) return say({ on: "failed", run: id, problems: bad.problems });
  const flow = w.fields.findIndex((f) => f.vector);
  const started = performance.now();
  let breath = started, now = { t: 0, end: w.duration, steps: 0, steady: false, implicit: false, precise: false }, more = true, first = true;
  while (more || first) {
    if (!first) {
      const r = engine.advance();
      if ("problems" in r) return say({ on: "failed", run: id, problems: r.problems });
      [more, now] = [r.more, r.now];
    }
    first = false;
    const layers: Float32Array[] = [];
    for (let k = 0; k < w.shows.length; k++) {
      const f = engine.frame(k);
      if (!(f instanceof Float32Array)) return say({ on: "failed", run: id, problems: f.problems });
      layers.push(f);
    }
    const v = flow >= 0 ? engine.vector(flow) : null, readings = engine.readings();
    say({ on: "frame", run: id, t: now.t, end: now.end, layers, flow: v, readings }, [...layers.map((l) => l.buffer), readings.buffer, ...(v ? [v.buffer] : [])] as Transferable[]);
    if (performance.now() - breath > 12) {
      await breathe();
      breath = performance.now();
      if (current !== id) return;
    }
  }
  say({ on: "done", run: id, now, took: performance.now() - started });
}

onmessage = async (e: MessageEvent<Ask>) => {
  const m = e.data;
  if (m.do === "load") {
    engine = await Engine.load(m.module);
    engine.progress = (note, done) => say({ on: "progress", note, done });
    return say({ on: "ready" });
  }
  try {
    switch (m.do) {
      case "words": return say({ on: "reply", id: m.id, value: engine.words() });
      case "lint": return say({ on: "reply", id: m.id, value: engine.lint(m.text) });
      case "hover": return say({ on: "reply", id: m.id, value: engine.hover(m.text, m.at) });
      case "complete": return say({ on: "reply", id: m.id, value: engine.complete(m.text, m.at) });
      case "scenario": return say({ on: "reply", id: m.id, value: engine.scenario(m.name) });
      case "code": return say({ on: "reply", id: m.id, value: engine.code(m.kind) });
      case "palette": return say({ on: "reply", id: m.id, value: engine.palette(m.name) });
      case "open": {
        current = 0;
        const w = engine.open(m.text);
        world = w.ok ? w : null;
        return say({ on: "reply", id: m.id, value: w });
      }
      case "stop": current = 0; return;
      case "run": {
        current = m.run;
        // Let a run that is going notice it has been replaced before this one starts.
        await breathe();
        if (current === m.run) await run(m.run, m.values, m.place);
        return;
      }
      case "challenge": return say({ on: "reply", id: m.id, value: engine.challenge(m.all) });
      case "ask": {
        const w = engine.open(m.text);
        if (!w.ok) return say({ on: "reply", id: m.id, value: { error: w.problems[0] } });
        engine.set(m.values);
        const r = engine.ask(m.question);
        return say({ on: "reply", id: m.id, value: r }, "trail" in r && r.trail ? [r.trail.buffer as ArrayBuffer] : []);
      }
    }
  } catch (err) {
    say({ on: "broken", id: "id" in m ? m.id : 0, message: engine.broken ?? String(err) });
  }
};
