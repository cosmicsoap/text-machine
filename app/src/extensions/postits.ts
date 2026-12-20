// Post-it : de courtes notes de couleur, toutes du même format, rangées en
// grille dans un « onglet Post-it » (comme Google Keep, mais dans le
// document).
//
// Dans le document, c'est un bloc « postitBoard » (le tableau) qui contient
// des blocs « postit ». Un post-it n'a que du texte simple (pas de gras ni
// de couleur de texte), des retours à la ligne, et au plus MAX_POSTIT_CHARS
// signes. Un onglet Post-it ne contient que son tableau : on ne peut pas
// écrire à côté (voir le gardien plus bas).
//
// Le même modèle existe côté Rust : `crates/tm-model/src/postits.rs`.

import { Extension, Node, mergeAttributes, type Editor, type JSONContent } from "@tiptap/core";
import { Plugin, PluginKey, TextSelection, type EditorState } from "@tiptap/pm/state";
import type { Node as PMNode } from "@tiptap/pm/model";

import { t } from "../i18n";

/** Longueur maximale d'un post-it (même nombre que `MAX_POSTIT_CHARS` en Rust). */
export const MAX_POSTIT_CHARS = 200;

/** Les couleurs possibles. La première est celle des nouveaux post-it. */
export const POSTIT_COLORS = [
  { name: "jaune", label: t("Jaune"), hex: "#fff475" },
  { name: "orange", label: t("Orange"), hex: "#fbbc04" },
  { name: "rose", label: t("Rose"), hex: "#fdcfe8" },
  { name: "vert", label: t("Vert"), hex: "#ccff90" },
  { name: "bleu", label: t("Bleu"), hex: "#aecbfa" },
  { name: "violet", label: t("Violet"), hex: "#d7aefb" },
  { name: "gris", label: t("Gris"), hex: "#e8eaed" },
] as const;

const colorHex = (name: string) => (POSTIT_COLORS.find((c) => c.name === name) ?? POSTIT_COLORS[0]).hex;

/** Le contenu d'un nouvel onglet Post-it : un tableau avec un post-it vide. */
export const POSTIT_TAB_DOC: JSONContent = {
  type: "doc",
  content: [{ type: "postitBoard", content: [{ type: "postit", attrs: { color: "jaune" } }] }],
};

/** Ce document est-il celui d'un onglet Post-it (son tableau, et rien d'autre) ? */
export function isBoardDoc(doc: PMNode | JSONContent | undefined): boolean {
  if (!doc) return false;
  if ("childCount" in doc && typeof doc.childCount === "number") {
    const pm = doc as PMNode;
    return pm.childCount === 1 && pm.firstChild?.type.name === "postitBoard";
  }
  const json = doc as JSONContent;
  return json.content?.length === 1 && json.content[0].type === "postitBoard";
}

/** Nombre de signes d'un post-it (un retour à la ligne compte pour un). */
export function postitLength(node: PMNode) {
  let n = 0;
  node.forEach((child) => (n += child.isText ? child.text!.length : 1));
  return n;
}

function countPostits(doc: PMNode) {
  let n = 0;
  doc.descendants((node) => {
    if (node.type.name === "postit") n++;
    return node.type.name !== "postit";
  });
  return n;
}

/** Signes en trop, tous post-it confondus. */
function overflow(doc: PMNode) {
  let n = 0;
  doc.descendants((node) => {
    if (node.type.name === "postit") n += Math.max(0, postitLength(node) - MAX_POSTIT_CHARS);
    return node.type.name !== "postit";
  });
  return n;
}

/** Le post-it où est le curseur : sa position et le nœud. */
function postitAt(state: EditorState): { pos: number; node: PMNode } | null {
  const $from = state.selection.$from;
  for (let d = $from.depth; d > 0; d--) {
    const node = $from.node(d);
    if (node.type.name === "postit") return { pos: $from.before(d), node };
  }
  return null;
}

/** Le premier tableau de post-it du document. */
function boardOf(doc: PMNode): { pos: number; node: PMNode } | null {
  let found: { pos: number; node: PMNode } | null = null;
  doc.descendants((node, pos) => {
    if (found) return false;
    if (node.type.name === "postitBoard") {
      found = { pos, node };
      return false;
    }
    return true;
  });
  return found;
}

/** Les transactions marquées ainsi passent le gardien (ajout, suppression…). */
const ALLOW = "postitAllow";

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    postits: {
      /** Ajoute un post-it à la fin du tableau (ou après `afterPos`). */
      addPostit: (options?: { afterPos?: number; color?: string }) => ReturnType;
    };
  }
}

/** Ajoute un post-it et y met le curseur. */
function addPostit(editor: Editor, options: { afterPos?: number; color?: string } = {}) {
  const { state, view } = editor;
  const type = state.schema.nodes.postit;
  let insertAt: number;
  if (options.afterPos !== undefined) {
    const node = state.doc.nodeAt(options.afterPos);
    if (!node) return false;
    insertAt = options.afterPos + node.nodeSize;
  } else {
    const board = boardOf(state.doc);
    if (!board) return false;
    insertAt = board.pos + board.node.nodeSize - 1;
  }
  const tr = state.tr.insert(insertAt, type.create({ color: options.color ?? "jaune" }));
  tr.setSelection(TextSelection.create(tr.doc, insertAt + 1)).scrollIntoView().setMeta(ALLOW, true);
  view.dispatch(tr);
  view.focus();
  return true;
}

/** Glisser-déposer en cours : la position du post-it déplacé. */
let dragging: (() => number | undefined) | null = null;

export const PostitBoard = Node.create({
  name: "postitBoard",
  group: "block",
  content: "postit*",
  isolating: true,
  defining: true,
  selectable: false,

  parseHTML: () => [{ tag: "div[data-postit-board]" }],
  renderHTML: ({ HTMLAttributes }) => [
    "div",
    mergeAttributes(HTMLAttributes, { "data-postit-board": "", class: "postit-board" }),
    0,
  ],

  addNodeView() {
    return ({ editor }) => {
      const dom = document.createElement("div");
      dom.className = "postit-board";
      dom.dataset.postitBoard = "";
      const grid = document.createElement("div");
      grid.className = "postit-grid";
      const footer = document.createElement("div");
      footer.className = "postit-footer";
      footer.contentEditable = "false";
      const add = document.createElement("button");
      add.type = "button";
      add.className = "postit-add";
      add.textContent = t("+ Ajouter un post-it");
      add.title = t("Ajouter un post-it (⌘↩ dans un post-it)");
      add.addEventListener("mousedown", (e) => e.preventDefault());
      add.addEventListener("click", () => addPostit(editor));
      const hint = document.createElement("span");
      hint.className = "postit-hint";
      hint.textContent = t("{0} signes au plus par post-it · glissez ⠿ pour les ranger", MAX_POSTIT_CHARS);
      footer.append(add, hint);
      dom.append(grid, footer);
      const sync = () => {
        add.hidden = !editor.isEditable;
        hint.hidden = !editor.isEditable;
      };
      sync();
      return {
        dom,
        contentDOM: grid,
        update: (node) => {
          if (node.type.name !== "postitBoard") return false;
          sync();
          return true;
        },
        ignoreMutation: (m) => m.type !== "selection" && !grid.contains(m.target),
        stopEvent: (e) => footer.contains(e.target as globalThis.Node),
      };
    };
  },
});

export const Postit = Node.create({
  name: "postit",
  content: "(text | hardBreak)*",
  marks: "",
  isolating: true,
  defining: true,
  // Passe avant les raccourcis habituels (↩ ne coupe pas le post-it en deux,
  // ⌘↩ n'insère pas de saut de page).
  priority: 200,

  addAttributes() {
    return {
      color: {
        default: "jaune",
        parseHTML: (el) => el.getAttribute("data-color") ?? "jaune",
        renderHTML: (attrs) => ({ "data-color": attrs.color }),
      },
    };
  },

  parseHTML: () => [{ tag: "div[data-postit]" }],
  renderHTML: ({ HTMLAttributes }) => [
    "div",
    mergeAttributes(HTMLAttributes, { "data-postit": "", class: "postit" }),
    0,
  ],

  addKeyboardShortcuts() {
    const inPostit = () => !!postitAt(this.editor.state);
    return {
      // ↩ : retour à la ligne dans le post-it.
      // (setHardBreak de TipTap refuse les blocs « isolants » comme le post-it.)
      Enter: () =>
        inPostit() &&
        this.editor.commands.command(({ tr, state, dispatch }) => {
          if (dispatch) tr.replaceSelectionWith(state.schema.nodes.hardBreak.create(), false).scrollIntoView();
          return true;
        }),
      // ⌘↩ : nouveau post-it juste après.
      "Mod-Enter": () => {
        const here = postitAt(this.editor.state);
        if (!here) return false;
        return this.editor.commands.addPostit({ afterPos: here.pos, color: here.node.attrs.color });
      },
    };
  },

  addCommands() {
    return {
      addPostit:
        (options = {}) =>
        ({ editor }) =>
          addPostit(editor as Editor, options),
    };
  },

  addNodeView() {
    return ({ node: initial, editor, getPos }) => {
      let node = initial;
      const dom = document.createElement("div");
      dom.className = "postit";
      dom.dataset.postit = "";

      const bar = document.createElement("div");
      bar.className = "postit-bar";
      bar.contentEditable = "false";
      const handle = document.createElement("span");
      handle.className = "postit-handle";
      handle.textContent = "⠿";
      handle.title = t("Glisser pour déplacer");
      handle.draggable = true;
      const colors = document.createElement("span");
      colors.className = "postit-colors";
      for (const c of POSTIT_COLORS) {
        const dot = document.createElement("button");
        dot.type = "button";
        dot.className = "postit-dot";
        dot.style.background = c.hex;
        dot.title = c.label;
        dot.dataset.color = c.name;
        dot.addEventListener("mousedown", (e) => e.preventDefault());
        dot.addEventListener("click", () => {
          const pos = getPos();
          if (pos === undefined) return;
          editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, { ...node.attrs, color: c.name }));
        });
        colors.append(dot);
      }
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "postit-remove";
      remove.textContent = "×";
      remove.title = t("Supprimer ce post-it");
      remove.addEventListener("mousedown", (e) => e.preventDefault());
      remove.addEventListener("click", () => {
        const pos = getPos();
        if (pos === undefined) return;
        editor.view.dispatch(editor.state.tr.delete(pos, pos + node.nodeSize).setMeta(ALLOW, true));
      });
      bar.append(handle, colors, remove);

      const text = document.createElement("div");
      text.className = "postit-text";
      const count = document.createElement("span");
      count.className = "postit-count";
      count.contentEditable = "false";
      dom.append(bar, text, count);

      const render = () => {
        dom.dataset.color = node.attrs.color;
        dom.style.setProperty("--postit", colorHex(node.attrs.color));
        const n = postitLength(node);
        count.textContent = `${n} / ${MAX_POSTIT_CHARS}`;
        dom.classList.toggle("full", n >= MAX_POSTIT_CHARS);
        dom.classList.toggle("empty", n === 0);
        bar.hidden = !editor.isEditable;
        for (const dot of colors.children) {
          (dot as HTMLElement).classList.toggle("current", (dot as HTMLElement).dataset.color === node.attrs.color);
        }
      };
      render();

      // Glisser-déposer pour ranger : par la poignée ⠿, déposé avant ou
      // après un autre post-it selon le côté où l'on lâche.
      const side = (e: DragEvent) => {
        const r = dom.getBoundingClientRect();
        return e.clientX < r.left + r.width / 2 ? "before" : "after";
      };
      const clearMarks = () =>
        dom.parentElement?.querySelectorAll(".drop-before, .drop-after").forEach((el) => {
          el.classList.remove("drop-before", "drop-after");
        });
      handle.addEventListener("dragstart", (e) => {
        dragging = getPos;
        e.dataTransfer?.setData("application/x-tm-postit", "");
        e.dataTransfer?.setDragImage(dom, 24, 16);
        if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
        dom.classList.add("dragging");
      });
      handle.addEventListener("dragend", () => {
        dragging = null;
        dom.classList.remove("dragging");
        clearMarks();
      });
      dom.addEventListener("dragover", (e) => {
        if (!dragging) return;
        e.preventDefault();
        if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
        clearMarks();
        dom.classList.add(`drop-${side(e)}`);
      });
      dom.addEventListener("dragleave", () => dom.classList.remove("drop-before", "drop-after"));
      dom.addEventListener("drop", (e) => {
        const from = dragging?.();
        const target = getPos();
        clearMarks();
        if (from === undefined || target === undefined || from === target) return;
        e.preventDefault();
        e.stopPropagation();
        const { state } = editor;
        const moving = state.doc.nodeAt(from);
        const over = state.doc.nodeAt(target);
        if (!moving || !over) return;
        const to = side(e) === "before" ? target : target + over.nodeSize;
        const tr = state.tr.delete(from, from + moving.nodeSize);
        const at = tr.mapping.map(to);
        tr.insert(at, moving).setMeta(ALLOW, true);
        tr.setSelection(TextSelection.create(tr.doc, at + 1 + moving.content.size));
        editor.view.dispatch(tr);
        dragging = null;
      });

      return {
        dom,
        contentDOM: text,
        update: (next) => {
          if (next.type.name !== "postit") return false;
          node = next;
          render();
          return true;
        },
        ignoreMutation: (m) => m.type !== "selection" && !text.contains(m.target),
        stopEvent: (e) => {
          if (e.type.startsWith("drag") || e.type === "drop") return !!dragging || bar.contains(e.target as globalThis.Node);
          return bar.contains(e.target as globalThis.Node);
        },
      };
    };
  },
});

/**
 * Le gardien des post-it :
 * - un post-it ne dépasse pas MAX_POSTIT_CHARS signes (la frappe est
 *   refusée, un collage est raccourci) ;
 * - on ne supprime pas des post-it par mégarde en sélectionnant à cheval
 *   sur plusieurs (seulement par leur bouton ×, ou en annulant) ;
 * - un onglet Post-it reste un tableau de post-it, sans texte autour.
 */
export const PostitGuard = Extension.create({
  name: "postitGuard",

  addProseMirrorPlugins() {
    return [
      new Plugin({
        key: new PluginKey("postitGuard"),
        filterTransaction(tr, state) {
          if (!tr.docChanged || tr.getMeta("history$")) return true;
          if (isBoardDoc(state.doc) && !isBoardDoc(tr.doc)) return false;
          if (!tr.getMeta(ALLOW) && countPostits(tr.doc) < countPostits(state.doc)) return false;
          return overflow(tr.doc) <= overflow(state.doc);
        },
        props: {
          // Coller dans un post-it : le texte seul, raccourci à la place qui reste.
          handlePaste(view, event) {
            const here = postitAt(view.state);
            if (!here) return false;
            const raw = event.clipboardData?.getData("text/plain") ?? "";
            const { from, to } = view.state.selection;
            const free = MAX_POSTIT_CHARS - postitLength(here.node) + (to - from);
            const text = [...raw.replace(/\r\n?/g, "\n")].slice(0, Math.max(0, free)).join("");
            const schema = view.state.schema;
            const nodes: PMNode[] = [];
            text.split("\n").forEach((line, i) => {
              if (i > 0) nodes.push(schema.nodes.hardBreak.create());
              if (line) nodes.push(schema.text(line));
            });
            const tr = view.state.tr.replaceWith(from, to, nodes);
            view.dispatch(tr.scrollIntoView());
            return true;
          },
        },
      }),
    ];
  },
});
