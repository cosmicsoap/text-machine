// Comparaison côte à côte (Fichier > Versions) : à gauche une version
// enregistrée (ou un autre fichier), en lecture seule ; à droite le texte en
// cours. Les différences sont surlignées pendant la frappe : en rouge barré
// à gauche ce qui a été retiré, en vert à droite ce qui a été ajouté.
// À droite, on peut aussi montrer une autre version (« cible ») au lieu du
// texte en cours : on compare alors deux versions entre elles, en lecture seule.

import { LANG } from "./i18n";
import { Editor, createDocument, type AnyExtension, type JSONContent } from "@tiptap/core";
import { DecorationSet, type EditorView } from "@tiptap/pm/view";
import type { EditorState } from "@tiptap/pm/state";
import { compareDocs, docStats, type BlockPair, type Stats } from "./diff";
import { setDiffHighlights } from "./extensions/diff-highlight";
import type { TabData, TabTree } from "./tabs";

const EMPTY: JSONContent = { type: "doc", content: [{ type: "paragraph" }] };

/** Ce qui est comparé au texte en cours. */
export interface CompareSource {
  label: string;
  tabs: TabData[];
  /** Identifiant de la version (absent pour un autre fichier). */
  versionId?: string;
}

function findTab(tabs: TabData[], id: string, title: string): TabData | null {
  const flat: TabData[] = [];
  const walk = (list: TabData[]) => list.forEach((t) => (flat.push(t), walk(t.children ?? [])));
  walk(tabs);
  return flat.find((t) => t.id === id) ?? flat.find((t) => t.title === title) ?? (flat.length === 1 ? flat[0] : null);
}

/** Enlève les surlignages d'un état d'éditeur (onglets non affichés). */
function cleared(state: EditorState): EditorState {
  const plugin = state.plugins.find((p) => (p as unknown as { key: string }).key.startsWith("diff-highlight"));
  if (!plugin) return state;
  return state.apply(state.tr.setMeta(plugin, DecorationSet.empty).setMeta("addToHistory", false));
}

export class CompareView {
  source: CompareSource | null = null;
  /**
   * « original » : texte en cours propre à droite, toutes les corrections
   * sur l'original à gauche (retraits barrés, ajouts en couleur).
   * « both » : chaque côté surligne ce qui le concerne.
   */
  mode: "original" | "both" = "original";
  private viewer: Editor | null = null;
  /** Version montrée à droite à la place du texte en cours (null : le texte en cours). */
  target: CompareSource | null = null;
  private targetViewer: Editor | null = null;
  private timer: number | undefined;
  private syncing = false;

  constructor(
    private deps: {
      editor: Editor;
      tabs: TabTree;
      pane: HTMLElement;
      paper: HTMLElement;
      mainPaper: HTMLElement;
      desk: HTMLElement;
      host: HTMLElement;
      /** Page et éditeur (lecture seule) de la version montrée à droite. */
      targetPaper: HTMLElement;
      targetHost: HTMLElement;
      extensions: () => AnyExtension[];
      /** Après l'ouverture ou la fermeture (pour la barre de titre, les menus…). */
      onChange: () => void;
      showCount: (changes: number, missing: boolean, before: Stats, after: Stats) => void;
    },
  ) {
    const scroller = deps.pane.querySelector<HTMLElement>(".compare-desk")!;
    // Défilement lié : quand un côté défile, l'autre montre le même passage.
    deps.desk.addEventListener("scroll", () => this.follow("after"));
    scroller.addEventListener("scroll", () => this.follow("before"));
    this.scroller = scroller;
  }

  /** Défilement lié (désactivable dans l'en-tête de la comparaison). */
  linked = true;
  private scroller: HTMLElement;
  /** Repères : un mot par paragraphe, retrouvé des deux côtés (voir diff.ts). */
  private pairs: BlockPair[] = [];

  /**
   * Le côté `side` vient de défiler : on fait défiler l'autre pour que le
   * même passage soit à la même hauteur. On cherche le dernier repère (un mot
   * présent des deux côtés) au-dessus du tiers de la fenêtre, puis le même mot
   * de l'autre côté ; entre deux repères, on avance en proportion (utile quand
   * un côté a des passages en plus, comme des ajouts ou des retraits).
   */
  private follow(side: "before" | "after") {
    if (this.syncing || !this.source || !this.viewer || !this.linked) return;
    const other = side === "after" ? "before" : "after";
    const views = { before: this.viewer.view, after: this.after().view };
    const scrollers = { before: this.scroller, after: this.deps.desk };
    const from = scrollers[side];
    const to = scrollers[other];
    const toMax = to.scrollHeight - to.clientHeight;
    this.syncing = true;
    requestAnimationFrame(() => (this.syncing = false));

    // Tout en haut ou tout en bas : l'autre côté aussi.
    if (from.scrollTop <= 0) return void (to.scrollTop = 0);
    if (from.scrollTop >= from.scrollHeight - from.clientHeight - 1) return void (to.scrollTop = toMax);

    const top = (s: "before" | "after", pos: number) => blockTop(views[s], scrollers[s], pos);
    const y = from.scrollTop + from.clientHeight / 3;
    // Dernier repère au-dessus de la ligne y (recherche par moitiés).
    const pairs = this.pairs;
    let lo = 0;
    let hi = pairs.length - 1;
    let k = -1;
    let stale = false;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      const t = top(side, pairs[mid][side]);
      if (t === null) {
        stale = true;
        break;
      }
      if (t <= y) {
        k = mid;
        lo = mid + 1;
      } else hi = mid - 1;
    }
    const start = k < 0 ? [0, 0] : [top(side, pairs[k][side]), top(other, pairs[k][other])];
    const end =
      k + 1 < pairs.length
        ? [top(side, pairs[k + 1][side]), top(other, pairs[k + 1][other])]
        : [from.scrollHeight, to.scrollHeight];
    if (stale || [...start, ...end].some((v) => v === null)) {
      // Repères pas encore à jour (pendant la frappe) : même proportion.
      const ratio = from.scrollTop / Math.max(1, from.scrollHeight - from.clientHeight);
      to.scrollTop = ratio * toMax;
      return;
    }
    const [fa, ta] = start as number[];
    const [fb, tb] = end as number[];
    const frac = Math.min(1, Math.max(0, (y - fa) / Math.max(1, fb - fa)));
    // Côte à côte : même hauteur à l'écran des deux côtés (les en-têtes n'ont
    // pas la même taille). L'un au-dessus de l'autre : au tiers de chaque zone.
    const f = from.getBoundingClientRect();
    const t = to.getBoundingClientRect();
    const sideBySide = f.top < t.bottom && t.top < f.bottom;
    const offset = sideBySide ? f.top + from.clientHeight / 3 - t.top : to.clientHeight / 3;
    to.scrollTop = ta + frac * (tb - ta) - offset;
  }

  /** Remet l'autre côté en face du texte en cours (après un changement). */
  align() {
    if (this.syncing) return;
    this.follow("after");
  }

  /** L'éditeur de droite : le texte en cours, ou la version choisie. */
  private after(): Editor {
    return this.target && this.targetViewer ? this.targetViewer : this.deps.editor;
  }

  /**
   * Montre une version à droite (comparaison de deux versions), ou de
   * nouveau le texte en cours (null).
   */
  setTarget(target: CompareSource | null) {
    if (!this.source) return;
    if (target && !this.targetViewer) {
      this.targetViewer = new Editor({
        element: this.deps.targetHost,
        extensions: this.deps.extensions(),
        editable: false,
        content: EMPTY,
        editorProps: { attributes: { spellcheck: "false", lang: LANG } },
      });
    }
    if (this.target && this.targetViewer) setDiffHighlights(this.targetViewer.view, [], "ins");
    this.target = target;
    this.deps.targetPaper.hidden = !target;
    document.body.classList.toggle("compare-target", !!target);
    if (target) this.deps.editor.commands.blur();
    this.showTab();
    this.deps.onChange();
  }

  get isOpen() {
    return this.source !== null;
  }

  open(source: CompareSource) {
    this.source = source;
    if (!this.viewer) {
      this.viewer = new Editor({
        element: this.deps.host,
        extensions: this.deps.extensions(),
        editable: false,
        content: EMPTY,
        editorProps: { attributes: { spellcheck: "false", lang: LANG } },
      });
      if (import.meta.env.DEV) (window as unknown as { __viewer: Editor }).__viewer = this.viewer;
    }
    this.deps.pane.hidden = false;
    document.body.classList.add("comparing");
    this.showTab();
    this.deps.onChange();
  }

  close() {
    if (!this.source) return;
    this.source = null;
    if (this.target && this.targetViewer) setDiffHighlights(this.targetViewer.view, [], "ins");
    this.target = null;
    this.deps.targetPaper.hidden = true;
    this.deps.pane.hidden = true;
    document.body.classList.remove("comparing", "clean-current", "compare-target");
    window.clearTimeout(this.timer);
    setDiffHighlights(this.deps.editor.view, [], "ins");
    for (const { node } of this.deps.tabs.flat()) {
      if (node.state && node.id !== this.deps.tabs.activeId) node.state = cleared(node.state);
    }
    this.deps.onChange();
  }

  /** Un autre onglet est affiché : on montre le même dans la version. */
  showTab() {
    if (!this.source || !this.viewer) return;
    const active = this.deps.tabs.active();
    const tab = findTab(this.source.tabs, active.id, active.title);
    let doc;
    try {
      doc = createDocument(tab?.document ?? EMPTY, this.viewer.schema);
    } catch {
      doc = createDocument(EMPTY, this.viewer.schema);
    }
    this.viewer.commands.setContent(doc.toJSON(), { emitUpdate: false });
    this.missing = !tab;
    if (this.target && this.targetViewer) {
      const other = findTab(this.target.tabs, active.id, active.title);
      let otherDoc;
      try {
        otherDoc = createDocument(other?.document ?? EMPTY, this.targetViewer.schema);
      } catch {
        otherDoc = createDocument(EMPTY, this.targetViewer.schema);
      }
      this.targetViewer.commands.setContent(otherDoc.toJSON(), { emitUpdate: false });
      this.missing ||= !other;
    }
    this.copyPage();
    this.refresh();
  }

  private missing = false;

  /** Même largeur de page, mêmes marges et même zoom que le texte en cours. */
  copyPage() {
    const from = this.deps.mainPaper.style;
    for (const to of [this.deps.paper.style, this.deps.targetPaper.style]) {
      for (const name of ["--page-w", "--page-h", "--m-top", "--m-bottom", "--m-left", "--m-right"]) {
        to.setProperty(name, from.getPropertyValue(name));
      }
      to.setProperty("zoom", from.getPropertyValue("zoom") || "1");
    }
  }

  /** À chaque modification : on recompare (un peu après la frappe). */
  schedule() {
    if (!this.source) return;
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => this.refresh(), 250);
  }

  refresh() {
    if (!this.source || !this.viewer) return;
    window.clearTimeout(this.timer);
    const after = this.after();
    const { removed, added, changes, places, insertions, pairs } = compareDocs(this.viewer.state.doc, after.state.doc);
    this.places = places;
    this.pairs = pairs;
    document.body.classList.toggle("clean-current", this.mode === "original");
    if (this.mode === "original") {
      setDiffHighlights(this.viewer.view, removed, "del", insertions);
      setDiffHighlights(after.view, [], "ins");
    } else {
      setDiffHighlights(this.viewer.view, removed, "del");
      setDiffHighlights(after.view, added, "ins");
    }
    // Une version à droite : le texte en cours n'est pas comparé (pas de couleurs).
    if (after !== this.deps.editor) setDiffHighlights(this.deps.editor.view, [], "ins");
    this.deps.showCount(changes, this.missing, docStats(this.viewer.state.doc), docStats(after.state.doc));
    // La version suit le texte en cours (une fois la page redessinée).
    requestAnimationFrame(() => this.align());
  }

  /** Endroits des différences dans le texte en cours. */
  private places: number[] = [];

  setMode(mode: "original" | "both") {
    this.mode = mode;
    this.refresh();
  }

  /** Va à la différence suivante (1) ou précédente (-1). */
  go(direction: 1 | -1) {
    if (!this.source) return;
    this.refresh();
    const editor = this.after();
    const here = editor.state.selection.from;
    const list = this.places;
    if (!list.length) return;
    const target =
      direction > 0
        ? (list.find((p) => p > here + 1) ?? list[0])
        : ([...list].reverse().find((p) => p < here - 1) ?? list[list.length - 1]);
    const pos = Math.min(target, editor.state.doc.content.size);
    // Une version (lecture seule) : on y déplace le curseur sans lui donner la main.
    if (editor === this.deps.editor) editor.chain().focus().setTextSelection(pos).run();
    else editor.commands.setTextSelection(pos);
    const dom = editor.view.domAtPos(editor.state.selection.from).node;
    const el = (dom.nodeType === 1 ? dom : dom.parentElement) as HTMLElement | null;
    el?.scrollIntoView({ block: "center", behavior: "smooth" });
  }
}

/** Hauteur d'un endroit du texte dans sa zone de défilement (null : introuvable). */
function blockTop(view: EditorView, scroller: HTMLElement, pos: number): number | null {
  if (pos > view.state.doc.content.size) return null;
  try {
    return view.coordsAtPos(pos).top - scroller.getBoundingClientRect().top + scroller.scrollTop;
  } catch {
    return null;
  }
}
