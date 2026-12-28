// « Effacer la mise en forme » : rétablit le style du paragraphe.
//
// Retire la mise en forme directe (gras, police, taille, couleur…), les styles
// créés par l'utilisateur, l'alignement, l'interligne et le retrait. Conserve
// les titres, utilisés par le sommaire et les liens, ainsi que les liens,
// commentaires, notes de travail et suggestions.

import type { EditorState, Transaction } from "@tiptap/pm/state";

/** Marques conservées : elles ne relèvent pas de la mise en forme. */
const KEEP_MARKS = new Set(["comment", "annotation", "link", "insertion", "deletion"]);

/** Attributs de paragraphe réinitialisés. */
const PARAGRAPH_ATTRS = ["textAlign", "lineHeight", "indent", "customStyle"];

/**
 * Efface la mise en forme entre `from` et `to`. Renvoie `true` si quelque chose
 * a changé.
 */
export function clearFormatting(tr: Transaction, from: number, to: number): boolean {
  const before = tr.steps.length;
  for (const type of Object.values(tr.doc.type.schema.marks)) {
    if (!KEEP_MARKS.has(type.name)) tr.removeMark(from, to, type);
  }
  tr.doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isTextblock) return true;
    const attrs = { ...node.attrs };
    let changed = false;
    for (const name of PARAGRAPH_ATTRS) {
      // Valeur par défaut de ces attributs : `null`.
      if (name in attrs && attrs[name] !== null) {
        attrs[name] = null;
        changed = true;
      }
    }
    if (changed) tr.setNodeMarkup(pos, undefined, attrs, node.marks);
    return false;
  });
  return tr.steps.length > before;
}

/**
 * Efface la mise en forme de la sélection. Sans sélection : celle du paragraphe
 * courant et du texte tapé ensuite.
 */
export function clearSelectionFormatting(state: EditorState, tr: Transaction): boolean {
  const { from, to, empty, $from } = state.selection;
  if (empty) {
    tr.setStoredMarks(($from.marks() ?? []).filter((m) => KEEP_MARKS.has(m.type.name)));
    if (!$from.parent.isTextblock) return true;
    clearFormatting(tr, $from.start(), $from.end());
    return true;
  }
  clearFormatting(tr, from, to);
  return true;
}

/** Efface la mise en forme de tout le contenu d'un état (un onglet). */
export function clearAllFormatting(state: EditorState): Transaction | null {
  const tr = state.tr;
  return clearFormatting(tr, 0, state.doc.content.size) ? tr : null;
}
