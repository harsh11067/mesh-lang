// Answers, drawn. Every number here came out of a run of the world.

import { curve } from "./charts.ts";
import type { Answer, Bar, Fate, Part } from "./engine.ts";
import { h, num } from "./text.ts";

export type Links = {
  line: (b: Bar | null) => void;
  use: (a: Answer) => void;
  write: (a: Answer) => void;
  place: (a: Answer) => void;
  influence: ((on: boolean) => void) | null;
  /** Does everything there is to break the answer. */
  challenge: () => void;
};

/** A drawn answer, and ways to add to it what came of trying to break it. */
export type Drawn = { el: HTMLElement; trying: (note: string, done: number) => void; tried: (a: Answer | null) => void };

// A ring for each attempt: whole, nearly closed, broken, patched, or only dotted when it was never decided.
const RINGS: Record<Fate, string> = {
  held: '<circle cx="8" cy="8" r="5.5"/>',
  // Nearly: a sliver is missing.
  close: '<path d="M12.5 4.9A5.5 5.5 0 1 1 9.6 2.7"/>',
  broke: '<path d="M10.6 3.1A5.5 5.5 0 1 0 13.4 7M10.6 3.1l1.7-2M13.4 7l2.2-.9"/>',
  mended: '<circle cx="8" cy="8" r="5.5"/><path d="M9.5 1.2l3.8 3M12.3 2.6l-1.6 2.6"/>',
  open: '<circle cx="8" cy="8" r="5.5" stroke-dasharray="1.5 3"/>',
};
function ring(f: Fate): HTMLElement {
  const e = h("span", { class: `ring ${f}`, "aria-hidden": "true" });
  e.innerHTML = `<svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">${RINGS[f]}</svg>`;
  return e;
}
function trial(a: Answer, go: Links): HTMLElement | null {
  const t = a.trial;
  if (!t) return null;
  const more = t.checks.some((c) => c.fate === "open") || !t.checks.some((c) => c.name.startsWith("How fast"));
  return h("details", { class: `trial ${t.fate}`, open: t.fate !== "held" ? "" : null },
    h("summary", {}, h("span", { class: "rings" }, ...t.checks.map((c) => ring(c.fate))), h("span", {}, t.text)),
    h("ul", {}, ...t.checks.map((c) => h("li", {}, ring(c.fate), h("div", {}, h("strong", {}, `${c.name}: ${c.fate === "open" ? "not decided" : c.fate}`), h("p", {}, c.text))))),
    more ? h("button", { class: "small", onclick: () => go.challenge() }, "Try everything to break it") : "");
}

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

export function answer(a: Answer, go: Links): Drawn {
  const test = h("div", { class: "test" });
  const e = h("div", { class: "answer" }, h("p", { class: "headline" }, a.headline), test);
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
  const cost = h("span", {});
  e.append(h("footer", {}, cost, copy));
  const settle = () => {
    cost.textContent = a.runs > 0 ? `Checked with ${a.runs} run${a.runs === 1 ? "" : "s"} of the world.` : "";
    test.replaceChildren(...[trial(a, go)].filter((x) => x !== null));
  };
  settle();
  const bar = h("progress", { max: 1, "aria-label": "Trying to break this answer" }), note = h("span", { class: "note" });
  return {
    el: e,
    trying: (n, done) => {
      if (!bar.isConnected) test.replaceChildren(h("div", { class: "working" }, bar, h("span", { class: "note" }, "Trying to break this answer. ", note)));
      bar.value = done;
      note.textContent = n;
    },
    tried: (b) => {
      if (b) { a.trial = b.trial; a.runs = b.runs; a.plain = b.plain; }
      settle();
    },
  };
}
