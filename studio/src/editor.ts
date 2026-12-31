// The source editor: colours, mistakes, meanings, completions, and causes drawn on the lines
// they come from.

import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap, type CompletionContext } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, HighlightStyle, StreamLanguage, syntaxHighlighting } from "@codemirror/language";
import { lintGutter, lintKeymap, setDiagnostics, type Diagnostic } from "@codemirror/lint";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { EditorState, Prec, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, drawSelection, EditorView, highlightActiveLine, highlightActiveLineGutter, hoverTooltip, keymap, lineNumbers, WidgetType } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import type { Problem } from "./engine.ts";

const STATEMENTS = new Set("world space field vector flow param let table material fill start wall hold open slip watch tally data scenario show model run solver unit use".split(" "));
const QUESTIONS = new Set("why find budget when how compare expect".split(" "));
const WORDS = new Set("in at as so on from to when else and or not until steady within size grid cells wrap where not fits sure minimize maximize average total highest lowest outside tolerance step per any with".split(" "));
const FUNCTIONS = new Set("sin cos tan exp log sqrt abs tanh floor step min max clamp mod noise lap spread carry grad div curl speed dot pressure".split(" "));
const SHAPES = new Set("circle rect line box sphere".split(" "));

const language = StreamLanguage.define<{ first: boolean; unit: boolean; number: boolean }>({
  name: "mesh",
  startState: () => ({ first: true, unit: false, number: false }),
  token(s, st) {
    if (s.sol()) { st.first = true; st.unit = false; st.number = false; }
    if (s.eatSpace()) return null;
    if (s.match(/^#.*/)) return "comment";
    const first = st.first, after = st.number;
    st.first = false;
    st.number = false;
    if (s.match(/^"[^"]*"?/)) return "string";
    if (s.match(/^(\d+\.?\d*|\.\d+)(e[+-]?\d+)?/i)) { st.number = true; return "number"; }
    if (s.eat("[")) { st.unit = true; return "bracket"; }
    if (s.eat("]")) { st.unit = false; return "bracket"; }
    if (s.match(/^[\p{L}_][\p{L}\p{N}_]*/u)) {
      const w = s.current();
      if (st.unit) return "unit";
      if (first && QUESTIONS.has(w)) return "controlKeyword";
      if (first && STATEMENTS.has(w)) return "keyword";
      if (first && s.peek() === "'") return "definition";
      if (FUNCTIONS.has(w) && s.peek() === "(") return "function";
      if (SHAPES.has(w) && s.peek() === "(") return "typeName";
      if (after && !WORDS.has(w)) { s.match(/^(\^-?\d+)?([*/][A-Za-z]+(\^-?\d+)?)*/); return "unit"; }
      if (WORDS.has(w)) return "operatorKeyword";
      return "variableName";
    }
    s.next();
    return "operator";
  },
  tokenTable: { unit: t.unit, function: t.function(t.variableName), definition: t.definition(t.variableName) },
  languageData: { commentTokens: { line: "#" } },
});

const colours = HighlightStyle.define([
  { tag: t.comment, color: "#6b868b" },
  { tag: t.keyword, color: "#00707f", fontWeight: "600" },
  { tag: t.controlKeyword, color: "#b32a10", fontWeight: "600" },
  { tag: t.operatorKeyword, color: "#00707f" },
  { tag: [t.number, t.string], color: "#1f3fae" },
  { tag: t.unit, color: "#5d7ac0" },
  { tag: t.typeName, color: "#8a5a00" },
  { tag: t.function(t.variableName), color: "#8a5a00" },
  { tag: t.definition(t.variableName), color: "#10343a", fontWeight: "700" },
  { tag: t.variableName, color: "#10343a" },
  { tag: [t.operator, t.bracket], color: "#4b6a70" },
]);

export type Cause = { from: number; to: number; share: number; note: string };
const setCauses = StateEffect.define<Cause[]>();
const setGlow = StateEffect.define<[number, number] | null>();

class Note extends WidgetType {
  constructor(readonly text: string, readonly hot: boolean) { super(); }
  eq(o: Note) { return o.text === this.text && o.hot === this.hot; }
  toDOM() {
    const e = document.createElement("span");
    e.className = "cause-note " + (this.hot ? "hot" : "cold");
    e.textContent = this.text;
    return e;
  }
}
const causes = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(d, tr) {
    // An answer is about the program as it was; once that changes, so might the causes.
    if (tr.docChanged) d = Decoration.none;
    for (const e of tr.effects) if (e.is(setCauses)) {
      const out = e.value.filter((c) => c.to <= tr.state.doc.length && c.from < c.to).flatMap((c) => {
        const hot = c.share < 0, end = tr.state.doc.lineAt(c.to).to;
        return [
          Decoration.mark({ class: "cause " + (hot ? "hot" : "cold"), attributes: { style: `--share:${Math.max(0.12, Math.abs(c.share)).toFixed(2)}` } }).range(c.from, c.to),
          Decoration.widget({ widget: new Note(c.note, hot), side: 1 }).range(end),
        ];
      });
      d = Decoration.set(out, true);
    }
    return d;
  },
  provide: (f) => EditorView.decorations.from(f),
});
const glow = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(d, tr) {
    d = d.map(tr.changes);
    for (const e of tr.effects) if (e.is(setGlow)) d = e.value && e.value[0] < e.value[1] ? Decoration.set([Decoration.mark({ class: "glow" }).range(...e.value)]) : Decoration.none;
    return d;
  },
  provide: (f) => EditorView.decorations.from(f),
});

type Hooks = {
  changed: (text: string) => void;
  hover: (text: string, at: number) => Promise<{ from: number; to: number; title: string; about: string } | null>;
  complete: (text: string, at: number) => Promise<{ label: string; kind: string; detail: string }[]>;
  run: () => void;
};
const KINDS: Record<string, string> = { keyword: "keyword", function: "function", field: "variable", param: "property", let: "variable", watch: "interface", unit: "constant", shape: "type", material: "class", library: "namespace", palette: "enum", word: "keyword", property: "property", side: "enum", scenario: "enum" };

export class Editor {
  view: EditorView;
  constructor(parent: HTMLElement, text: string, hooks: Hooks) {
    this.view = new EditorView({
      parent,
      state: EditorState.create({
        doc: text,
        extensions: [
          Prec.highest(keymap.of([{ key: "Mod-Enter", run: () => (hooks.run(), true) }])),
          lineNumbers(), highlightActiveLineGutter(), history(), drawSelection(), bracketMatching(), closeBrackets(), highlightActiveLine(), highlightSelectionMatches(), lintGutter(),
          language, syntaxHighlighting(colours), causes, glow, EditorView.lineWrapping, EditorState.tabSize.of(2),
          EditorView.contentAttributes.of({ "aria-label": "Program", spellcheck: "false" }),
          autocompletion({
            override: [async (c: CompletionContext) => {
              const w = c.matchBefore(/[\p{L}_][\p{L}\p{N}_]*'?/u);
              if (!w && !c.explicit) return null;
              const list = await hooks.complete(c.state.doc.toString(), c.pos);
              return { from: w?.from ?? c.pos, options: list.map((o) => ({ label: o.label, type: KINDS[o.kind] ?? "text", detail: o.detail.length > 60 ? o.detail.slice(0, 58) + "…" : o.detail })), validFor: /^[\p{L}\p{N}_']*$/u };
            }],
          }),
          hoverTooltip(async (view, pos) => {
            const h = await hooks.hover(view.state.doc.toString(), pos);
            if (!h) return null;
            return { pos: h.from, end: h.to, above: true, create: () => {
              const dom = document.createElement("div");
              dom.className = "meaning";
              const a = document.createElement("code"), b = document.createElement("p");
              a.textContent = h.title;
              b.textContent = h.about;
              dom.append(a, ...(h.about ? [b] : []));
              return { dom };
            } };
          }),
          keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...completionKeymap, ...lintKeymap, indentWithTab]),
          EditorView.updateListener.of((u) => u.docChanged && hooks.changed(u.state.doc.toString())),
        ],
      }),
    });
  }
  get text() { return this.view.state.doc.toString(); }
  set(text: string) { this.view.dispatch({ changes: { from: 0, to: this.view.state.doc.length, insert: text }, selection: { anchor: 0 }, scrollIntoView: true }); }
  replace(from: number, to: number, insert: string) { this.view.dispatch({ changes: { from, to, insert }, userEvent: "input" }); }
  problems(list: Problem[], toPage: (b: number) => number) {
    const n = this.view.state.doc.length;
    const d: Diagnostic[] = list.map((p) => {
      const here = p.file === 0 && p.from !== null;
      const from = here ? Math.min(n, toPage(p.from!)) : 0;
      return { from, to: here ? Math.min(n, Math.max(from, toPage(p.to!))) : 0, severity: p.severity, message: p.message + (p.hint ? "\n" + p.hint : "") };
    });
    this.view.dispatch(setDiagnostics(this.view.state, d));
  }
  causes(list: Cause[]) { this.view.dispatch({ effects: setCauses.of(list) }); }
  glow(at: [number, number] | null) {
    this.view.dispatch({ effects: at ? [setGlow.of(at), EditorView.scrollIntoView(at[0], { y: "nearest", yMargin: 40 })] : [setGlow.of(null)] });
  }
}
