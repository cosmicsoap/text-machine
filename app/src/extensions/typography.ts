// Typographie automatique : pendant la frappe, les guillemets droits
// deviennent de vrais guillemets, l'apostrophe droite une apostrophe courbe,
// « -- » un tiret et « ... » des points de suspension.
//
// Le signe est d'abord écrit tel quel, puis remplacé dans une étape à part :
// ⌘Z (ou Retour arrière juste après) rend le signe d'origine. Rien ne change
// dans le code, ni dans un texte collé ou dicté.

import { Extension } from "@tiptap/core";
import { closeHistory } from "@tiptap/pm/history";
import type { ResolvedPos } from "@tiptap/pm/model";
import { Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

const NBSP = "\u00a0";

/** Guillemets ouvrant et fermant, avec leurs espaces insécables. */
export const QUOTE_STYLES = {
  french: ["«" + NBSP, NBSP + "»"],
  english: ["“", "”"],
  german: ["„", "“"],
  tight: ["«", "»"],
} as const;
export type QuoteStyle = keyof typeof QUOTE_STYLES;

/** Guillemets d'usage dans une langue de l'interface. */
export function defaultQuotes(lang: string): QuoteStyle {
  if (lang.startsWith("fr")) return "french";
  if (lang.startsWith("de")) return "german";
  if (lang.startsWith("ru")) return "tight";
  return "english";
}

export interface TypographyOptions {
  isOn: () => boolean;
  quotes: () => QuoteStyle;
}

/** Un remplacement : `remove` signes avant le curseur deviennent `text`. */
export interface Replacement {
  remove: number;
  text: string;
}

/** Que devient le dernier signe tapé ? `before` finit par ce signe. */
export function typographyFor(before: string, style: QuoteStyle): Replacement | null {
  const typed = before.slice(-1);
  const rest = before.slice(0, -1);
  const previous = rest.slice(-1);
  const [open, close] = QUOTE_STYLES[style];

  if (typed === '"') {
    const opened = rest.lastIndexOf(open[0]) > rest.lastIndexOf(close.slice(-1));
    // Rien entre les guillemets : on les ferme.
    if (opened && rest.endsWith(open)) return { remove: 1, text: close.trimStart() };
    const opens = !previous || /[\s([{/«“„‘\ufffc]/.test(previous) || (!opened && /[’'—–-]/.test(previous));
    // « bonjour " : en français, l'espace est déjà tapée avant de fermer.
    if (style === "french" && opened && /\s/.test(previous)) return { remove: 2, text: close };
    return { remove: 1, text: opens ? open : close };
  }
  if (typed === "'") {
    const opening = !previous || /[\s([{/—–\-«“„]/.test(previous);
    return { remove: 1, text: opening && style === "english" ? "‘" : "’" };
  }
  if (typed === "-") {
    // Au début d'un paragraphe : tiret long de dialogue (un troisième trait
    // en fait toujours une ligne horizontale).
    if (rest === "-") return { remove: 2, text: "—" };
    if (previous === "-" && !rest.endsWith("--")) return { remove: 2, text: "–" };
    if (previous === "–") return { remove: 2, text: "—" };
    return null;
  }
  if (typed === ".") return /(^|[^.])\.\.$/.test(rest) ? { remove: 3, text: "…" } : null;
  // Espace tapée par habitude après « : l'insécable y est déjà.
  if (typed === " " && style === "french" && rest.endsWith(open)) return { remove: 1, text: "" };
  return null;
}

interface Last {
  from: number;
  to: number;
  original: string;
}
const key = new PluginKey<Last | null>("typography");
const TYPED = /^["'\-. ]$/;

const inCode = ($pos: ResolvedPos) =>
  !!$pos.parent.type.spec.code || $pos.marks().some((mark) => mark.type.name === "code");

/** Remplace, s'il y a lieu, le signe qui vient d'être écrit avant le curseur. */
function convert(view: EditorView, style: QuoteStyle) {
  const { state } = view;
  const { $from, empty } = state.selection;
  if (!empty || !$from.parent.isTextblock || inCode($from)) return;
  const before = $from.parent.textBetween(0, $from.parentOffset, undefined, "\ufffc");
  const change = typographyFor(before, style);
  if (!change) return;
  const from = $from.pos - change.remove;
  const tr = closeHistory(state.tr);
  if (change.text) tr.insertText(change.text, from, $from.pos);
  else tr.delete(from, $from.pos);
  const original = before.slice(-change.remove);
  tr.setSelection(TextSelection.create(tr.doc, from + change.text.length));
  // L'espace avalée après « ne se rend pas : Retour arrière efface.
  if (change.text) tr.setMeta(key, { from, to: from + change.text.length, original });
  view.dispatch(tr.scrollIntoView());
}

export const Typography = Extension.create<TypographyOptions>({
  name: "typography",
  // Avant les règles de saisie de TipTap, qui voient ainsi le signe remplacé.
  priority: 1000,

  addOptions() {
    return { isOn: () => false, quotes: () => "french" };
  },

  addProseMirrorPlugins() {
    const { isOn, quotes } = this.options;
    return [
      new Plugin<Last | null>({
        key,
        state: {
          init: () => null,
          apply(tr, last) {
            const set = tr.getMeta(key) as Last | undefined;
            if (set) return set;
            return tr.docChanged || tr.selectionSet ? null : last;
          },
        },
        props: {
          handleTextInput(view, from, to, text) {
            if (!isOn() || view.composing || !TYPED.test(text)) return false;
            const { state } = view;
            const $from = state.doc.resolve(from);
            if (inCode($from)) return false;
            const before = $from.parent.textBetween(0, $from.parentOffset, undefined, "\ufffc") + text;
            // Rien à remplacer : frappe ordinaire (listes, ligne horizontale…).
            if (!typographyFor(before, quotes())) return false;
            view.dispatch(state.tr.insertText(text, from, to).scrollIntoView());
            convert(view, quotes());
            return true;
          },
          handleKeyDown(view, event) {
            if (event.key !== "Backspace" || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return false;
            const last = key.getState(view.state);
            const { selection } = view.state;
            if (!last || !selection.empty || selection.from !== last.to) return false;
            view.dispatch(view.state.tr.insertText(last.original, last.from, last.to).scrollIntoView());
            return true;
          },
          handleDOMEvents: {
            // Claviers à touches mortes : le guillemet arrive en deux temps.
            compositionend(view, event) {
              if (isOn() && /^["']$/.test(event.data)) {
                setTimeout(() => {
                  if (!view.isDestroyed && !view.composing) convert(view, quotes());
                });
              }
              return false;
            },
          },
        },
      }),
    ];
  },
});
