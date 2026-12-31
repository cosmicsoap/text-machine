// Onglets du document, sur trois niveaux au plus. Chaque onglet a son contenu
// et son historique d'annulation.
//
// Un seul éditeur sert à tous les onglets : en changer remplace son état
// ProseMirror (document, sélection, historique).

import { createDocument, type Editor, type JSONContent } from "@tiptap/core";
import { EditorState, type Transaction } from "@tiptap/pm/state";
import { POSTIT_TAB_DOC, isBoardDoc } from "./extensions/postits";

import { t } from "./i18n";

/** Données enregistrées (même structure que `Tab` dans tm-model). */
export interface TabData {
  id?: string;
  title: string;
  document: JSONContent;
  children?: TabData[];
  /** Objectif de mots (absent : aucun). */
  goal?: number;
  goalSigns?: number;
  description?: string;
  outsidePlan?: boolean;
  unnumbered?: boolean;
}

export interface TabNode {
  id: string;
  title: string;
  children: TabNode[];
  /** État de l'éditeur une fois l'onglet ouvert, historique compris. */
  state: EditorState | null;
  /** Contenu, tant que l'onglet n'a pas été ouvert. */
  json: JSONContent;
  /** Sous-onglets affichés dans le panneau. */
  expanded: boolean;
  /** Objectif de mots (0 : aucun). */
  goal: number;
  /** Objectif en signes, s'il a été donné dans cette unité (sinon 0). */
  goalSigns: number;
  /** Description affichée dans le plan (plan.ts). */
  description: string;
  /** Absent du plan, avec ses sous-onglets. */
  outsidePlan: boolean;
  /** Sans numéro dans le plan. */
  unnumbered: boolean;
}

export const MAX_TAB_LEVEL = 3;

/** Objectif et données du plan, sans les valeurs par défaut. */
const planData = (n: TabNode): Partial<TabData> => ({
  ...(n.goal > 0 ? { goal: n.goal } : {}),
  ...(n.goalSigns > 0 ? { goalSigns: n.goalSigns } : {}),
  ...(n.description ? { description: n.description } : {}),
  ...(n.outsidePlan ? { outsidePlan: true } : {}),
  ...(n.unnumbered ? { unnumbered: true } : {}),
});

/** Convertit les onglets au format d'enregistrement. */
export function tabsToData(
  nodes: TabNode[],
  documentOf: (node: TabNode) => JSONContent = (n) => n.state?.doc.toJSON() ?? n.json,
): TabData[] {
  return nodes.map((n) => ({
    id: n.id,
    title: n.title,
    document: documentOf(n),
    children: tabsToData(n.children, documentOf),
    ...planData(n),
  }));
}
const EMPTY_DOC: JSONContent = { type: "doc", content: [{ type: "paragraph" }] };

const newId = () => Math.random().toString(36).slice(2, 10);

export class TabTree {
  roots: TabNode[] = [];
  activeId = "";

  constructor(
    private editor: Editor,
    /** Appelé quand l'onglet affiché change. */
    private onSwitch: () => void,
    /** Appelé quand la liste des onglets change (titre, ordre, ajout…). */
    private onChange: () => void,
    /** Appelé après une saisie dans le plan, qui garde les mêmes onglets. */
    private onEdit: () => void,
  ) {}

  private node(data: TabData): TabNode {
    return {
      id: data.id || newId(),
      title: data.title || t("Sans titre"),
      children: (data.children ?? []).map((c) => this.node(c)),
      state: null,
      json: data.document ?? EMPTY_DOC,
      expanded: true,
      goal: data.goal && data.goal > 0 ? Math.round(data.goal) : 0,
      goalSigns: data.goalSigns && data.goalSigns > 0 ? Math.round(data.goalSigns) : 0,
      description: data.description ?? "",
      outsidePlan: !!data.outsidePlan,
      unnumbered: !!data.unnumbered,
    };
  }

  private createState(json: JSONContent) {
    let doc;
    try {
      doc = createDocument(json, this.editor.schema);
    } catch {
      doc = createDocument(EMPTY_DOC, this.editor.schema);
    }
    return EditorState.create({ doc, plugins: this.editor.state.plugins });
  }

  /** Remplace tous les onglets, à l'ouverture d'un fichier. */
  load(tabs: TabData[]) {
    this.roots = (tabs.length ? tabs : [{ title: t("Onglet 1"), document: EMPTY_DOC }]).map((t) =>
      this.node(t),
    );
    this.activeId = "";
    this.show(this.roots[0]);
  }

  /** État complet du document, historiques compris, pour en afficher un autre. */
  snapshot(): { roots: TabNode[]; activeId: string } {
    this.active().state = this.editor.state;
    return { roots: this.roots, activeId: this.activeId };
  }

  /** Restaure un état produit par `snapshot`. */
  restore(snapshot: { roots: TabNode[]; activeId: string }) {
    this.roots = snapshot.roots;
    this.activeId = "";
    this.show(this.find(snapshot.activeId)?.node ?? this.roots[0]);
  }

  /** Onglets au format d'enregistrement. */
  toData(): TabData[] {
    return tabsToData(this.roots, (n) => this.documentOf(n));
  }

  documentOf(node: TabNode): JSONContent {
    if (node.id === this.activeId) return this.editor.state.doc.toJSON();
    return node.state ? node.state.doc.toJSON() : node.json;
  }

  /** Contenu ProseMirror d'un onglet, ou `null` s'il n'a jamais été ouvert. */
  docOf(node: TabNode) {
    return node.id === this.activeId ? this.editor.state.doc : (node.state?.doc ?? null);
  }

  /** Onglets contenant l'onglet `id`, du plus proche au plus lointain. */
  ancestors(id: string): TabNode[] {
    const parent = this.siblings(id)?.parent;
    return parent ? [parent, ...this.ancestors(parent.id)] : [];
  }

  /**
   * Modifie les onglets non affichés. `change` renvoie la transaction à
   * appliquer, ou `null` ; elle est annulable dans l'historique de l'onglet.
   * Renvoie le nombre d'onglets modifiés.
   */
  updateHidden(change: (state: EditorState, node: TabNode) => Transaction | null): number {
    let count = 0;
    for (const { node } of this.flat()) {
      if (node.id === this.activeId) continue;
      const state = node.state ?? this.createState(node.json);
      const tr = change(state, node);
      if (!tr) continue;
      node.state = state.apply(tr);
      count++;
    }
    return count;
  }

  /** État d'un onglet en lecture, créé s'il n'a jamais été ouvert. */
  stateOf(node: TabNode): EditorState {
    if (node.id === this.activeId) return this.editor.state;
    node.state ??= this.createState(node.json);
    return node.state;
  }

  /** Onglets dans l'ordre du panneau, avec leur niveau (0 : racine). */
  flat(): { node: TabNode; depth: number }[] {
    const out: { node: TabNode; depth: number }[] = [];
    const walk = (nodes: TabNode[], depth: number) => {
      for (const n of nodes) {
        out.push({ node: n, depth });
        walk(n.children, depth + 1);
      }
    };
    walk(this.roots, 0);
    return out;
  }

  count() {
    return this.flat().length;
  }

  find(id: string) {
    return this.flat().find((e) => e.node.id === id);
  }

  /** Liste contenant l'onglet, et son rang dans cette liste. */
  private siblings(id: string): { list: TabNode[]; index: number; parent: TabNode | null } | null {
    const search = (list: TabNode[], parent: TabNode | null): ReturnType<TabTree["siblings"]> => {
      const index = list.findIndex((n) => n.id === id);
      if (index >= 0) return { list, index, parent };
      for (const n of list) {
        const found = search(n.children, n);
        if (found) return found;
      }
      return null;
    };
    return search(this.roots, null);
  }

  active(): TabNode {
    return this.find(this.activeId)?.node ?? this.roots[0];
  }

  /**
   * Affiche un onglet : enregistre l'état de l'éditeur dans l'onglet quitté et
   * charge celui du nouveau (créé depuis son JSON à la première ouverture).
   */
  private show(node: TabNode) {
    const current = this.find(this.activeId)?.node;
    if (current && current !== node) current.state = this.editor.state;
    if (!node.state) node.state = this.createState(node.json);
    this.activeId = node.id;
    this.editor.view.updateState(node.state);
    this.onSwitch();
  }

  activate(id: string) {
    if (id === this.activeId) return;
    const found = this.find(id);
    if (found) this.show(found.node);
  }

  /**
   * Ajoute un onglet après `afterId` (ou à la fin), ou un sous-onglet de
   * `parentId`. `postits` : onglet Post-it.
   */
  add(options: { parentId?: string; afterId?: string; postits?: boolean } = {}) {
    const node = options.postits
      ? this.node({ title: this.freshTitle(t("Post-it")), document: structuredClone(POSTIT_TAB_DOC) })
      : this.node({ title: this.freshTitle(), document: EMPTY_DOC });
    if (options.parentId) {
      const parent = this.find(options.parentId);
      if (!parent || parent.depth >= MAX_TAB_LEVEL - 1) return null;
      parent.node.children.push(node);
      parent.node.expanded = true;
    } else if (options.afterId) {
      const place = this.siblings(options.afterId);
      if (!place) return null;
      place.list.splice(place.index + 1, 0, node);
    } else {
      this.roots.push(node);
    }
    this.show(node);
    this.onChange();
    return node;
  }

  private freshTitle(base = t("Onglet")) {
    const titles = new Set(this.flat().map((e) => e.node.title));
    if (base !== t("Onglet") && !titles.has(base)) return base;
    let n = base === t("Onglet") ? this.count() + 1 : 2;
    while (titles.has(`${base} ${n}`)) n++;
    return `${base} ${n}`;
  }

  /** Indique si l'onglet est un onglet Post-it. */
  isBoard(node: TabNode) {
    if (node.id === this.activeId) return isBoardDoc(this.editor.state.doc);
    return node.state ? isBoardDoc(node.state.doc) : isBoardDoc(node.json);
  }

  /** Change l'objectif de mots d'un onglet (0 : aucun). */
  setGoal(id: string, goal: number) {
    const found = this.find(id);
    if (!found) return;
    found.node.goal = goal > 0 ? Math.round(goal) : 0;
    found.node.goalSigns = 0;
    this.onChange();
  }

  /** Modifie le titre ou les données du plan d'un onglet. */
  edit(id: string, patch: Partial<Pick<TabNode, "title" | "goal" | "goalSigns" | "description" | "outsidePlan" | "unnumbered">>) {
    const found = this.find(id);
    if (!found) return;
    Object.assign(found.node, patch);
    this.onEdit();
  }

  rename(id: string, title: string) {
    const found = this.find(id);
    const clean = title.trim();
    if (!found || !clean || clean === found.node.title) return;
    found.node.title = clean;
    this.onChange();
  }

  /**
   * Supprime un onglet et ses sous-onglets. Le dernier onglet ne peut pas
   * l'être.
   */
  remove(id: string) {
    const place = this.siblings(id);
    if (!place || this.roots.length === 1 && place.list === this.roots && this.roots[0].id === id) return false;
    const wasActive = this.find(this.activeId);
    const removed = place.list[place.index];
    const containsActive = !!wasActive && (removed.id === this.activeId || this.flatOf(removed).includes(this.activeId));
    place.list.splice(place.index, 1);
    if (containsActive) {
      // Onglet affiché ensuite : le précédent, sinon le parent, sinon le
      // premier.
      const next = place.list[place.index - 1] ?? place.list[place.index] ?? place.parent ?? this.roots[0];
      this.activeId = "";
      this.show(next);
    }
    this.onChange();
    return true;
  }

  private flatOf(node: TabNode): string[] {
    return node.children.flatMap((c) => [c.id, ...this.flatOf(c)]);
  }

  /** Déplace un onglet d'un rang vers le haut (-1) ou le bas (+1). */
  move(id: string, delta: -1 | 1) {
    const place = this.siblings(id);
    if (!place) return;
    const target = place.index + delta;
    if (target < 0 || target >= place.list.length) return;
    const [node] = place.list.splice(place.index, 1);
    place.list.splice(target, 0, node);
    this.onChange();
  }

  /**
   * Indique si l'onglet `id` peut être déposé avant, après ou dans `targetId` :
   * exclut ses propres sous-onglets et plus de trois niveaux.
   */
  canMoveTo(id: string, targetId: string, where: "before" | "after" | "inside") {
    const moving = this.find(id);
    const target = this.find(targetId);
    if (!moving || !target || id === targetId) return false;
    if (this.flatOf(moving.node).includes(targetId)) return false;
    const depth = where === "inside" ? target.depth + 1 : target.depth;
    return depth + this.height(moving.node) <= MAX_TAB_LEVEL - 1;
  }

  /** Déplace un onglet et ses sous-onglets avant, après ou dans un autre. */
  moveTo(id: string, targetId: string, where: "before" | "after" | "inside") {
    if (!this.canMoveTo(id, targetId, where)) return false;
    const from = this.siblings(id)!;
    const [node] = from.list.splice(from.index, 1);
    if (where === "inside") {
      const target = this.find(targetId)!.node;
      target.children.push(node);
      target.expanded = true;
    } else {
      const to = this.siblings(targetId)!;
      to.list.splice(where === "before" ? to.index : to.index + 1, 0, node);
    }
    this.onChange();
    return true;
  }

  canIndent(id: string) {
    const place = this.siblings(id);
    const found = this.find(id);
    if (!place || !found || place.index === 0) return false;
    return found.depth + 1 + this.height(found.node) <= MAX_TAB_LEVEL - 1;
  }

  /** Hauteur du sous-arbre (0 sans sous-onglet). */
  private height(node: TabNode): number {
    return node.children.length ? 1 + Math.max(...node.children.map((c) => this.height(c))) : 0;
  }

  /** Transforme en sous-onglet de l'onglet précédent. */
  indent(id: string) {
    if (!this.canIndent(id)) return;
    const place = this.siblings(id)!;
    const [node] = place.list.splice(place.index, 1);
    const parent = place.list[place.index - 1];
    parent.children.push(node);
    parent.expanded = true;
    this.onChange();
  }

  /** Remonte d'un niveau, juste après son parent. */
  outdent(id: string) {
    const place = this.siblings(id);
    if (!place?.parent) return;
    const parentPlace = this.siblings(place.parent.id)!;
    const [node] = place.list.splice(place.index, 1);
    parentPlace.list.splice(parentPlace.index + 1, 0, node);
    this.onChange();
  }

  duplicate(id: string) {
    const place = this.siblings(id);
    if (!place) return;
    const copy = (n: TabNode): TabData => ({
      title: n.title,
      document: this.documentOf(n),
      children: n.children.map(copy),
      ...planData(n),
    });
    const data = copy(place.list[place.index]);
    data.title = t("Copie de {0}", data.title);
    const node = this.node(data);
    place.list.splice(place.index + 1, 0, node);
    this.show(node);
    this.onChange();
  }
}
