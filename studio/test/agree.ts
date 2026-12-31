// Final watched-value parity: when a run has ended, every watched value in the browser must be
// the command line's value, to twelve digits. Only those final values are compared here, not
// the fields or the moments in between.
// Usage: node test/agree.ts [file.mesh ...]
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { Engine } from "../src/engine.ts";

const root = fileURLToPath(new URL("../../", import.meta.url));
const target = process.env.CARGO_TARGET_DIR ?? root + "target";
const wasm = process.env.MESH_WASM ?? target + "/wasm32-unknown-unknown/web/mesh_web.wasm";
const mesh = process.env.MESH ?? ["release", "quick"].map((p) => `${target}/${p}/mesh${process.platform === "win32" ? ".exe" : ""}`).find(existsSync)!;
const module = new WebAssembly.Module(readFileSync(wasm));
const files = process.argv.length > 2 ? process.argv.slice(2) : readdirSync(root + "examples").filter((f) => f.endsWith(".mesh")).map((f) => root + "examples/" + f);

const tmp = `${tmpdir()}/mesh-agree-${process.pid}.json`;
const LIMIT = 1e-12;
let bad = 0, worst = 0;
for (const f of files) {
  const e = await Engine.load(module);
  const w = e.open(readFileSync(f, "utf8"));
  if (!w.ok) { console.log("FAILED", f, w.problems); bad++; continue; }
  const t0 = performance.now();
  const s = e.start();
  if (s) { console.log("FAILED", f, s.problems); bad++; continue; }
  let r;
  do r = e.advance(); while ("more" in r && r.more);
  if (!("more" in r)) { console.log("FAILED", f, r.problems); bad++; continue; }
  const took = performance.now() - t0;
  const here = [...e.readings()].map((v, i) => (v - w.watches[i].unit.offset) / w.watches[i].unit.factor);

  execFileSync(mesh, ["run", "--quiet", "--no-ask", "--save", tmp, f]);

  const native = JSON.parse(readFileSync(tmp, "utf8")).watches.map((x: { values: number[] }) => x.values.at(-1));
  const off = Math.max(0, ...here.map((v, i) => Math.abs(v - native[i]) / Math.max(1e-9, Math.abs(native[i]))));
  const ok = off <= LIMIT;
  worst = Math.max(worst, off);
  if (!ok) bad++;
  console.log(ok ? "ok    " : "FAILED", f.replace(root, ""), `${r.now.steps} steps, ${(took / 1000).toFixed(2)} s, largest difference ${off.toExponential(1)}`, ok ? "" : [here, native]);
}
console.log(`${files.length - bad} of ${files.length} worlds agree to ${LIMIT}. The largest relative difference in a final watched value is ${worst.toExponential(1)} (${process.platform}, ${process.arch}).`);
process.exit(bad ? 1 : 0);
