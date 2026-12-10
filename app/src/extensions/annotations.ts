// Notes de travail (comme les « annotations » de Scrivener) : du texte que
// l'on garde pour soi dans le document (« vérifier cette date », une idée de
// scène…). Il porte la marque `annotation` et s'affiche dans une couleur à
// part (styles.css, `.tm-note`).
//
// Règle : une note ne sort jamais du document, sauf si on le demande.
// - Exports et PDF : le cœur Rust les retire (tm-model, annotations.rs).
// - Impression et PDF « tel qu'à l'écran » : la classe `notes-out` sur
//   <body> les cache le temps de l'opération (main.ts).
// - Nombre de mots : le cœur Rust ne les compte pas.
// - Copier-coller : retirées du texte copié (plugin ci-dessous), sauf si
//   on ne copie que des notes.
// L'enregistrement, lui, les garde (texte masqué dans Word, `{>>…<<}` en
// Markdown).

import { Extension, Mark } from "@tiptap/core";
import { Fragment, Slice, type Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { SKIP_META } from "./suggestions";

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    annotation: {
      /** Crée une note, ou transforme la note sous le curseur en texte ordinaire. */
      toggleAnnotation: () => ReturnType;
    };
  }
}

/** Une note du document : sa place et son texte. */
export interface NoteAt {
  from: number;
  to: number;
  text: string;
}

const isNote = (node: PMNode) => node.isText && node.marks.some((m) => m.type.name === "annotation");

/** Les notes du document, dans l'ordre (les morceaux qui se suivent n'en font qu'une). */
export function listNotes(doc: PMNode): NoteAt[] {
  const notes: NoteAt[] = [];
  doc.descendants((node, pos) => {
    if (!node.isTextblock) return true;
    let current: NoteAt | null = null;
    node.forEach((child, offset) => {
      const at = pos + 1 + offset;
      if (isNote(child)) {
        if (current && current.to === at) {
          current.to = at + child.nodeSize;
          current.text += child.text;
        } else {
          current = { from: at, to: at + child.nodeSize, text: child.text ?? "" };
          notes.push(current);
        }
      }
    });
    return false;
  });
  return notes;
}

/** La note sous le curseur, s'il y en a une. */
export function noteAtCursor(state: EditorState): NoteAt | null {
  const { from, to, empty } = state.selection;
  // Curseur à l'intérieur de la note (pas à sa fin : là, le raccourci sert
  // à finir la note) ; ou sélection entièrement dans la note.
  return (
    listNotes(state.doc).find((n) => (empty ? n.from < from && from < n.to : n.from <= from && to <= n.to)) ?? null
  );
}

/** Un paragraphe fait uniquement de notes (il disparaît entièrement quand elles sont cachées). */
function onlyNotes(node: PMNode) {
  if (!node.isTextblock || node.childCount === 0) return false;
  let notes = false;
  let other = false;
  node.forEach((child) => {
    if (isNote(child)) notes = true;
    else if (child.isText ? child.text!.trim() !== "" : child.type.name !== "hardBreak") other = true;
  });
  return notes && !other;
}

/** Retire les notes d'un morceau de document copié. */
function withoutNotes(fragment: Fragment): Fragment {
  const out: PMNode[] = [];
  fragment.forEach((node) => {
    if (isNote(node)) return;
    if (node.isTextblock && onlyNotes(node)) return;
    out.push(node.isText || node.isLeaf ? node : node.copy(withoutNotes(node.content)));
  });
  return Fragment.from(out);
}

function hasPlainText(fragment: Fragment): boolean {
  let found = false;
  fragment.descendants((node) => {
    if (node.isText && !isNote(node) && node.text!.trim() !== "") found = true;
    return !found;
  });
  return found;
}

export const Annotation = Mark.create({
  name: "annotation",
  // Le texte tapé à la fin d'une note continue la note.
  inclusive: true,

  parseHTML: () => [{ tag: "span[data-note]" }],

  renderHTML: () => ["span", { class: "tm-note", "data-note": "" }, 0],

  addCommands() {
    return {
      toggleAnnotation:
        () =>
        ({ state, tr, dispatch }) => {
          const type = state.schema.marks.annotation;
          const { empty, from, to } = state.selection;
          const note = noteAtCursor(state);
          if (note) {
            // Curseur dans une note : elle redevient du texte ordinaire.
            if (dispatch) dispatch(tr.removeMark(note.from, note.to, type).setMeta(SKIP_META, true));
            return true;
          }
          if (empty) {
            // Sans sélection : ce qui sera tapé ensuite sera une note.
            const stored = state.storedMarks ?? state.selection.$from.marks();
            if (dispatch) {
              dispatch(type.isInSet(stored) ? tr.removeStoredMark(type) : tr.addStoredMark(type.create()));
            }
            return true;
          }
          if (dispatch) dispatch(tr.addMark(from, to, type.create()).setMeta(SKIP_META, true));
          return true;
        },
    };
  },
});

export const annotationsKey = new PluginKey("annotations");

/**
 * Marque les paragraphes faits uniquement de notes (classe `tm-note-only`),
 * pour les cacher en entier, et retire les notes du texte copié.
 */
export const AnnotationTools = Extension.create({
  name: "annotationTools",
  addProseMirrorPlugins() {
    return [
      new Plugin({
        key: annotationsKey,
        props: {
          decorations(state) {
            const decos: Decoration[] = [];
            state.doc.descendants((node, pos) => {
              if (!node.isTextblock) return true;
              if (onlyNotes(node)) decos.push(Decoration.node(pos, pos + node.nodeSize, { class: "tm-note-only" }));
              return false;
            });
            return decos.length ? DecorationSet.create(state.doc, decos) : DecorationSet.empty;
          },
          // Copier un passage : les notes restent dans Text Machine. Copier
          // seulement une note : on la copie.
          transformCopied(slice) {
            if (!hasPlainText(slice.content)) return slice;
            return new Slice(withoutNotes(slice.content), slice.openStart, slice.openEnd);
          },
        },
      }),
    ];
  },
});
