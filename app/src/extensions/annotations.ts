// Notes de travail : texte privé dans le document, porté par la marque
// `annotation` (style `.tm-note`).
//
// Elles sont exclues de toute sortie, sauf demande explicite :
// - exports, PDF et nombre de mots : retirées par Rust (tm-model,
//   annotations.rs) ;
// - impression et PDF « tel qu'à l'écran » : masquées par la classe `notes-out`
//   sur <body> (main.ts) ;
// - copier-coller : retirées du texte copié, sauf si la sélection ne contient
//   que des notes.
//
// L'enregistrement les conserve (texte masqué dans Word, `{>>…<<}` en
// Markdown).

import { Extension, Mark } from "@tiptap/core";
import { Fragment, Slice, type Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { SKIP_META } from "./suggestions";

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    annotation: {
      /** Crée une note, ou convertit la note sous le curseur en texte ordinaire. */
      toggleAnnotation: () => ReturnType;
    };
  }
}

/** Position et texte d'une note. */
export interface NoteAt {
  from: number;
  to: number;
  text: string;
}

const isNote = (node: PMNode) => node.isText && node.marks.some((m) => m.type.name === "annotation");

/** Notes du document, dans l'ordre ; les fragments contigus sont réunis. */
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

/** Note sous le curseur. */
export function noteAtCursor(state: EditorState): NoteAt | null {
  const { from, to, empty } = state.selection;
  // Curseur à l'intérieur de la note (à la fin, le raccourci termine la note),
  // ou sélection entièrement dans la note.
  return (
    listNotes(state.doc).find((n) => (empty ? n.from < from && from < n.to : n.from <= from && to <= n.to)) ?? null
  );
}

/** Paragraphe composé uniquement de notes, masqué en entier avec elles. */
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

/** Retire les notes d'un fragment copié. */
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
  // Le texte tapé à la fin d'une note la prolonge.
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
            // Curseur dans une note : conversion en texte ordinaire.
            if (dispatch) dispatch(tr.removeMark(note.from, note.to, type).setMeta(SKIP_META, true));
            return true;
          }
          if (empty) {
            // Sans sélection : le texte tapé ensuite sera une note.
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
 * Marque les paragraphes composés uniquement de notes (`tm-note-only`) et
 * retire les notes du texte copié.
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
          // Les notes ne sont copiées que si la sélection ne contient qu'elles.
          transformCopied(slice) {
            if (!hasPlainText(slice.content)) return slice;
            return new Slice(withoutNotes(slice.content), slice.openStart, slice.openEnd);
          },
        },
      }),
    ];
  },
});
