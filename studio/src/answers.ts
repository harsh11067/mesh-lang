// Answers, drawn. Every number here came out of a run of the world.

import { curve } from "./charts.ts";
import type { Answer, Bar, Part } from "./engine.ts";
import { h, num } from "./text.ts";

export type Links = {
  line: (b: Bar | null) => void;
  use: (a: Answer) => void;
  write: (a: Answer) => void;
  place: (a: Answer) => void;
  influence: ((on: boolean) => void) | null;
};

function bars(p: Extract<Part, { kind: "bars" }>, go: Links): HTMLElement {
  const u = p.unit ? ` (${p.unit})` : "";
  return h("figure", { class: "bars" },
    h("figcaption", {}, p.title + u),
    h("p", { class: "how" }, `As it is: ${num(p.base)}. A red bar is what a cause adds; a blue bar is what it takes away.`),
    h("ol", {}, ...p.bars.map((b) => {
      const hot = b.change < 0, w = Math.max(1.5, Math.abs(b.share) * 50);
      const row = h("li", { tabindex: b.from !== null ? "0" : null, title: `Without it, ${b.text}${p.unit ? " " + p.unit : ""}` },
        h("code", {}, b.label),
        h("div", { class: "bar" }, h("i", { class: hot ? "hot" : "cold", style: hot ? `left:50%;width:${w}%` : `right:50%;width:${w}%` })),
        h("span", { class: "without" }, h("small", {}, `line ${b.line}, without it `), b.text));
      if (b.from !== null && b.file === 0) {
        for (const e of ["pointerenter", "focus"]) row.addEventListener(e, () => go.line(b));
        for (const e of ["pointerleave", "blur"]) row.addEventListener(e, () => go.line(null));
      }
      return row;
    })));
}
function table(p: Extract<Part, { kind: "table" }>): HTMLElement {
  return h("figure", { class: "table" }, h("figcaption", {}, p.title), h("div", { class: "scroll" }, h("table", {},
    h("thead", {}, h("tr", {}, ...p.head.map((c) => h("th", { scope: "col" }, c)))),
    h("tbody", {}, ...p.rows.map((r) => h("tr", {}, ...r.map((c, i) => h(i ? "td" : "th", i ? {} : { scope: "row" }, c))))))));
}

export function answer(a: Answer, go: Links): HTMLElement {
  const e = h("div", { class: "answer" }, h("p", { class: "headline" }, a.headline));
  const acts = h("div", { class: "acts" });
  if (a.changes.length) acts.append(h("button", { class: "small main", onclick: () => go.use(a) }, "Try it"), h("button", { class: "small", onclick: () => go.write(a) }, "Write it into the program"));
  if (a.place) acts.append(h("button", { class: "small main", onclick: () => go.place(a) }, "Try it in the world"));
  if (go.influence) {
    const b = h("button", { class: "small", "aria-pressed": "false" }, "Show where it came from");
    b.addEventListener("click", () => {
      const on = b.getAttribute("aria-pressed") !== "true";
      b.setAttribute("aria-pressed", String(on));
      go.influence!(on);
    });
    acts.append(b);
  }
  if (acts.childElementCount) e.append(acts);
  for (const p of a.parts) {
    if (p.kind === "text") e.append(h("p", {}, p.text));
    else if (p.kind === "warning") e.append(h("p", { class: "warning" }, p.text));
    else if (p.kind === "bars") e.append(bars(p, go));
    else if (p.kind === "table") e.append(table(p));
    else e.append(curve(p));
  }
  const copy = h("button", { class: "plain" }, "Copy as text");
  copy.addEventListener("click", async () => {
    await navigator.clipboard.writeText(`> ${a.question}\n${a.plain}`);
    copy.textContent = "Copied";
    setTimeout(() => (copy.textContent = "Copy as text"), 1500);
  });
  e.append(h("footer", {}, a.runs > 0 ? `Checked with ${a.runs} run${a.runs === 1 ? "" : "s"} of the world.` : "", copy));
  return e;
}
