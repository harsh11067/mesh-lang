import type { Unit } from "./engine.ts";

/** Four digits, as the command line writes them. */
export function num(v: number): string {
  if (v === 0 || !Number.isFinite(v)) return Number.isNaN(v) ? "?" : v === 0 ? "0" : v > 0 ? "infinite" : "-infinite";
  const a = Math.abs(v);
  if (a >= 1e6 || a < 1e-3) return v.toExponential(3).replace(/\.?0+e/, "e").replace("e+", "e");
  const s = v.toPrecision(4);
  return s.includes("e") ? String(Math.round(v)) : s.includes(".") ? s.replace(/\.?0+$/, "") : s;
}
export const shown = (si: number, u: Unit | null) => (u ? (si - u.offset) / u.factor : si);
export const inside = (v: number, u: Unit | null) => (u ? v * u.factor + u.offset : v);
export function say(si: number, u: Unit | null): string {
  const n = num(shown(si, u)), l = u?.label ?? "";
  return !l ? n : l.startsWith("1/") ? `${n} per ${l.slice(2)}` : `${n} ${l}`;
}

type Child = Node | string | null | false | undefined;
type Props = Record<string, unknown>;
/** Makes an element. `on...` are listeners, the rest attributes. */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props = {}, ...kids: Child[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v as EventListener);
    else e.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of kids) if (c !== null && c !== undefined && c !== false) e.append(c);
  return e;
}
export function svg(tag: string, props: Props = {}, ...kids: Child[]): SVGElement {
  const e = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(props)) if (v !== null && v !== undefined && v !== false) e.setAttribute(k, String(v));
  for (const c of kids) if (c) e.append(c);
  return e;
}
