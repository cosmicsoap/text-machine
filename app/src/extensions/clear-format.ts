// « Effacer la mise en forme » : le texte revient au style de son paragraphe.
//
// On enlève la mise en forme ajoutée à la main (gras, police, taille,
// couleur, surlignage…), les styles de caractère et les styles de
// paragraphe créés par l'utilisateur, ainsi que l'alignement, l'interligne
// et le retrait. Les titres (Titre, Titre 1…) restent des titres : ils
// servent au sommaire et aux liens.
//
// Ce qui n'est pas de la mise en forme reste : liens, commentaires, notes de
// travail et suggestions (texte ajouté ou supprimé en mode suggestion).

import type { EditorState, Transaction } from "@tiptap/pm/state";

/** Les marques à garder : elles ne sont pas de la mise en forme. */
const KEEP_MARKS = new Set(["comment", "annotation", "link", "insertion", "deletion"]);

/** Les réglages de paragraphe remis à zéro. */
const PARAGRAPH_ATTRS = ["textAlign", "lineHeight", "indent", "customStyle"];

/**
 * Efface la mise en forme entre `from` et `to` dans la transaction `tr`.
 * Rend `true` si quelque chose a changé.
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
      // Tous ces réglages valent `null` par défaut (aucun réglage).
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
 * Efface la mise en forme de la sélection. Sans sélection (simple curseur),
 * c'est le paragraphe du curseur qui est effacé, et le texte tapé ensuite
 * n'est plus en gras, italique, etc.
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

/** Efface la mise en forme de tout le contenu d'un état (un onglet entier). */
export function clearAllFormatting(state: EditorState): Transaction | null {
  const tr = state.tr;
  return clearFormatting(tr, 0, state.doc.content.size) ? tr : null;
}
