// Pagination à l'écran : le texte reste un seul bloc éditable, mais on
// dessine des feuilles derrière lui et on insère des espaces (décorations
// ProseMirror, qui ne font pas partie du document) pour repousser à la page
// suivante ce qui dépasserait du bas de sa page.
//
// Les listes et les citations sont découpées élément par élément, les
// tableaux ligne par ligne, et un paragraphe (ou un bloc de code) trop long
// pour finir sa page est coupé entre deux lignes : l'espace est alors
// inséré au milieu du paragraphe, au début de la première ligne qui ne
// tient plus. Une image plus haute qu'une page est réduite (styles.css).
//
// Quand un tableau commence par une ligne d'en-tête (cases d'en-tête
// partout), elle est répétée en haut de chaque page où il continue : une
// copie affichée, qui ne fait pas partie du document. Et l'en-tête ne reste
// jamais seul en bas d'une page : il suit la première ligne.
//
// Pendant la frappe, seules les pages autour du texte modifié et celles à
// l'écran sont refaites tout de suite ; le reste du document l'est à la
// première pause (ou dès qu'on fait défiler jusque-là), comme LibreOffice.
//
// Limite connue : une seule ligne de tableau plus haute qu'une page entière
// déborde encore.

import { Extension, Node, mergeAttributes } from "@tiptap/core";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";
import type { Node as PMNode } from "@tiptap/pm/model";

// Les mêmes formats que `PageSize` dans crates/tm-model.
const SIZES_MM = {
  A4: [210, 297],
  Letter: [215.9, 279.4],
  A5: [148, 210],
  Pocket: [110, 180],
  Digest: [139.7, 215.9],
  Trade: [152.4, 228.6],
} as const;

export type PageSizeName = keyof typeof SIZES_MM | "Custom";

export interface PageSetup {
  size: PageSizeName;
  /** Largeur et hauteur en portrait du format personnalisé, en millimètres. */
  customWidth: number;
  customHeight: number;
  landscape: boolean;
  /** Marges en millimètres. */
  margins: { top: number; bottom: number; left: number; right: number };
  pageNumbers: boolean;
  /** Numéro de la première page (1 d'ordinaire). */
  firstPageNumber: number;
  /** Affichage continu, sans pages (l'export PDF garde les pages). */
  pageless: boolean;
  /** En-tête et pied de page (le même sur chaque page ; vide : aucun). */
  header: string;
  footer: string;
  /** Rien en haut ni en bas de la première page (page de titre). */
  differentFirstPage: boolean;
}

export const DEFAULT_PAGE_SETUP: PageSetup = {
  size: "A4",
  customWidth: 160,
  customHeight: 240,
  landscape: false,
  margins: { top: 25.4, bottom: 25.4, left: 25.4, right: 25.4 },
  pageNumbers: true,
  firstPageNumber: 1,
  pageless: false,
  header: "",
  footer: "",
  differentFirstPage: false,
};

const PX_PER_MM = 96 / 25.4;
/** Espace gris entre deux feuilles à l'écran (`--page-gap`, 0 à l'impression). */
export const SCREEN_GAP_PX = 24;

/** Un côté de page personnalisé : entre 5 cm et 1 m. */
export const clampSide = (mm: number) => Math.min(1000, Math.max(50, mm));

/** Largeur et hauteur de la page en millimètres, orientation comprise. */
export function pageSizeMm(setup: Pick<PageSetup, "size" | "customWidth" | "customHeight" | "landscape">) {
  const [w, h] =
    setup.size === "Custom" ? [clampSide(setup.customWidth), clampSide(setup.customHeight)] : SIZES_MM[setup.size];
  return setup.landscape ? { width: h, height: w } : { width: w, height: h };
}

export function pageSizePx(setup: PageSetup) {
  const { width, height } = pageSizeMm(setup);
  return { width: width * PX_PER_MM, height: height * PX_PER_MM };
}

export const mmToPx = (mm: number) => mm * PX_PER_MM;

// --- Saut de page manuel -----------------------------------------------------

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    pageBreak: { setPageBreak: () => ReturnType };
  }
}

export const PageBreak = Node.create({
  name: "pageBreak",
  group: "block",
  atom: true,
  selectable: true,
  parseHTML: () => [{ tag: "div[data-page-break]" }],
  renderHTML: ({ HTMLAttributes }) => [
    "div",
    mergeAttributes(HTMLAttributes, { "data-page-break": "", class: "page-break" }),
  ],
  addCommands() {
    return {
      setPageBreak:
        () =>
        ({ chain }) =>
          chain()
            .insertContent([{ type: "pageBreak" }, { type: "paragraph" }])
            .run(),
    };
  },
  addKeyboardShortcuts() {
    return { "Mod-Enter": () => this.editor.commands.setPageBreak() };
  },
});

// --- Calcul des pages --------------------------------------------------------

const key = new PluginKey<{ decorations: DecorationSet; breaks: string }>("pagination");

/**
 * Une coupure : `line` au milieu d'un paragraphe, `row` entre deux lignes
 * d'un tableau, `block` entre deux blocs.
 */
type BreakKind = "block" | "line" | "row";

interface Break {
  pos: number;
  height: number;
  kind: BreakKind;
  /** Marges fondues avec l'espace (coupure entre deux blocs). */
  collapsed: number;
  /** Nombre de colonnes du tableau (coupure entre deux lignes). */
  cols?: number;
  /** Hauteur de la ligne d'en-tête répétée en haut de la page (0 : aucune). */
  header?: number;
  /**
   * Le bloc (ou, au milieu d'un paragraphe, le paragraphe) où commence la
   * page, tel qu'il était au calcul. Le même objet plus tard : il n'a pas
   * changé depuis (les blocs non modifiés sont gardés tels quels).
   */
  node?: PMNode | null;
}

interface Layout {
  /**
   * Où commence chaque nouvelle page : position (dans le document) avant
   * laquelle insérer l'espace, hauteur de cet espace, et sa sorte.
   */
  breaks: Break[];
  pages: number;
  /** Page (à partir de 0) de chaque note de bas de page, dans l'ordre. */
  notePages: number[];
  /**
   * Calcul partiel arrêté sous l'écran : les coupures après `exact` sont
   * les anciennes, pas encore refaites (un calcul complet suit à la pause).
   */
  stale?: boolean;
  exact?: number;
}

/** Hauteurs des notes d'un bloc (en pixels de la page). */
function blockNotes(node: PMNode, noteHeight: PaginationOptions["noteHeight"], index: number) {
  const heights: number[] = [];
  node.descendants((child) => {
    if (child.type.name === "footnote") heights.push(noteHeight(child.attrs.content ?? "", index + heights.length));
    return true;
  });
  return heights;
}

/** Voir `Break.node`. */
function startNode(doc: PMNode, pos: number, kind: BreakKind) {
  return kind === "line" ? doc.resolve(pos).parent : doc.nodeAt(pos);
}

/** Blocs qu'on ouvre pour paginer leurs éléments un par un. */
const CONTAINERS = new Set(["bulletList", "orderedList", "taskList", "listItem", "taskItem", "blockquote", "table"]);
/** Lignes de tableau : l'espace avant elles est lui-même une ligne vide. */
const ROWS = new Set(["tableRow"]);
/** Titres : jamais seuls en bas d'une page, ils suivent le paragraphe d'après. */
const HEADINGS = new Set(["heading"]);

/**
 * La ligne d'en-tête du tableau qui contient la ligne `rowPos` : sa
 * position, si la première ligne n'a que des cases d'en-tête.
 */
function headerRowOf(doc: PMNode, rowPos: number): { pos: number; node: PMNode } | null {
  const $row = doc.resolve(rowPos);
  const table = $row.parent;
  if (table.type.name !== "table") return null;
  const first = table.firstChild;
  if (!first || first.childCount === 0) return null;
  let allHeaders = true;
  first.forEach((cell) => {
    if (cell.type.name !== "tableHeader") allHeaders = false;
  });
  return allHeaders ? { pos: $row.start(), node: first } : null;
}

/** Une ligne d'en-tête de tableau (comme un titre, elle suit la ligne d'après). */
const isHeaderRow = (doc: PMNode, item: Item) =>
  ROWS.has(item.node.type.name) && headerRowOf(doc, item.pos)?.pos === item.pos;

/** Un bloc « feuille » à placer sur les pages (paragraphe, titre, image…). */
interface Item {
  node: PMNode;
  pos: number;
  /**
   * Où insérer l'espace pour pousser ce bloc à la page suivante. Pour le
   * premier paragraphe d'un élément de liste, c'est avant l'élément (sinon
   * la puce resterait en bas de la page précédente), et ainsi de suite.
   */
  breakPos: number;
  breakDom: HTMLElement;
  dom: HTMLElement;
}

/**
 * Les blocs « feuilles » dans l'ordre, à partir de la position `from` (ceux
 * d'avant sont sautés sans être regardés). Donnés un par un : un calcul qui
 * s'arrête tôt ne parcourt pas tout le document.
 */
function* collectItems(view: EditorView, from = 0): Generator<Item> {
  function* visit(parent: PMNode, base: number, hoist: { pos: number; dom: HTMLElement } | null): Generator<Item> {
    for (let index = 0, offset = 0; index < parent.childCount; offset += parent.child(index).nodeSize, index++) {
      const node = parent.child(index);
      const pos = base + offset;
      if (pos + node.nodeSize <= from) continue;
      const dom = view.nodeDOM(pos);
      if (!(dom instanceof HTMLElement)) continue;
      const here = index === 0 && hoist ? hoist : { pos, dom };
      if (CONTAINERS.has(node.type.name) && node.childCount > 0) {
        yield* visit(node, pos + 1, here);
      } else if (here.pos >= from) {
        yield { node, pos, breakPos: here.pos, breakDom: here.dom, dom };
      }
    }
  }
  yield* visit(view.state.doc, 0, null);
}

/**
 * Pour un calcul partiel (pendant la frappe) : les coupures affichées
 * jusqu'ici, et où le texte a changé depuis.
 */
interface Resume {
  /** Coupures affichées (positions déjà décalées par la frappe). */
  old: Break[];
  oldNotePages: number[];
  /** Le texte a changé entre `from` et `to` (le reste est identique). */
  from: number;
  to: number;
  /**
   * Vrai si les coupures affichées sont toutes justes : dès qu'une
   * nouvelle coupure retombe sur une ancienne, après le passage modifié,
   * la suite est forcément la même et on s'arrête là.
   */
  converge: boolean;
}

/**
 * Mesure chaque bloc tel qu'il est affiché et décide où commencent les
 * pages. On parcourt les blocs de haut en bas : dès qu'un bloc (avec les
 * notes de bas de page qu'il appelle) dépasserait du bas de la page en
 * cours, il commence une nouvelle page, et on note la hauteur de l'espace à
 * insérer avant lui pour le pousser en haut de la feuille suivante. Un
 * paragraphe qui commence sur la page mais ne la finit pas est coupé entre
 * deux lignes.
 *
 * Calcul partiel (`resume`, pendant la frappe) : on garde les pages d'avant
 * le passage modifié, on reprend deux pages avant lui, et on s'arrête dès
 * que la suite retombe sur les anciennes coupures, ou une fois passé le bas
 * de l'écran (le reste attend une pause dans la frappe). Renvoie null si le
 * calcul partiel n'est pas sûr : il faut alors tout recalculer.
 */
function computeLayout(view: EditorView, setup: PageSetup, options: PaginationOptions, resume?: Resume): Layout | null {
  const notePages: number[] = [];
  if (setup.pageless) {
    view.state.doc.descendants((n) => {
      if (n.type.name === "footnote") notePages.push(0);
      return true;
    });
    return { breaks: [], pages: 1, notePages };
  }
  const { width, height } = pageSizePx(setup);
  const top = mmToPx(setup.margins.top);
  const bottom = mmToPx(setup.margins.bottom);
  const usable = height - top - bottom;
  const root = view.dom as HTMLElement;
  const doc = view.state.doc;

  // Avec le zoom, les mesures à l'écran sont agrandies : on les ramène en
  // pixels de la page.
  //
  // La largeur mesurée est arrondie au 1/64 de pixel : le rapport tiré
  // d'elle est presque juste (0,99998 au lieu de 1), mais cette infime
  // erreur, répétée sur des centaines de pages, faisait remonter le texte
  // peu à peu par rapport aux feuilles. Les zooms proposés sont des
  // centièmes ronds : on retombe dessus.
  const rootWidth = root.getBoundingClientRect().width;
  const measured = rootWidth > 0 ? rootWidth / width : 1;
  const rounded = Math.round(measured * 100) / 100;
  const scale = Math.abs(rounded - measured) < 0.002 ? rounded : measured;

  // Les espaces du calcul précédent sont cachés le temps de mesurer : le
  // texte retrouve sa place naturelle (il a pu changer depuis). Rien n'est
  // affiché entre-temps : tout se passe dans la même image.
  //
  // Attention : en cachant les espaces, le texte remonte, et le moteur web
  // de Windows (et de Chrome) peut alors faire défiler la fenêtre tout seul
  // pour garder sous les yeux ce qu'on lisait (« ancrage du défilement »).
  // On note donc la position du défilement avant, on la remet après, et on
  // ne mesure le haut du texte qu'une fois les espaces cachés : sinon,
  // quand on a défilé, toutes les mesures étaient décalées et le texte se
  // retrouvait à cheval sur deux pages.
  const spacers = [...root.querySelectorAll<HTMLElement>(".page-spacer")];

  // Calcul partiel : on reprend au début de la page `kept`, deux pages avant
  // celle du passage modifié (le texte modifié peut remonter d'une page, et
  // un titre suit le paragraphe d'après). Les pages d'avant ne bougent pas,
  // leurs espaces restent en place. Plus bas, on ne cache que les espaces
  // jusqu'à la page `limit` (un peu sous l'écran) : cacher ceux de tout le
  // document coûte cher. Le calcul s'arrête au plus tard là.
  let kept = 0;
  let limit = 0;
  /** Premier espace de chaque coupure (plus la copie de l'en-tête de tableau). */
  const firstSpacer: number[] = [];
  if (resume) {
    const { old } = resume;
    let n = 0;
    for (const b of old) {
      firstSpacer.push(n);
      n += b.header ? 2 : 1;
    }
    firstSpacer.push(n);
    if (n !== spacers.length) return null;
    let page = 0;
    while (page < old.length && old[page].pos <= resume.from) page++;
    kept = Math.max(0, page - 2);
    // Une page qui commence entre deux blocs (pas au milieu d'un paragraphe
    // ou d'un tableau) : on sait la reprendre.
    while (kept > 0 && old[kept - 1].kind !== "block") kept--;
    // La première coupure affichée deux pages sous le bas de l'écran (au
    // moins trois pages après le passage modifié).
    const below = window.innerHeight + 2 * height * scale;
    let lo = Math.min(page + 3, old.length);
    let hi = old.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (spacers[firstSpacer[mid]].getBoundingClientRect().top > below) hi = mid;
      else lo = mid + 1;
    }
    limit = lo;
  }
  const startPos = kept > 0 ? resume!.old[kept - 1].pos : 0;
  const limitPos = resume && limit < resume.old.length ? resume.old[limit].pos : Infinity;

  const scrolled: { el: HTMLElement; top: number }[] = [];
  for (let el = root.parentElement; el; el = el.parentElement) {
    if (el.scrollTop !== 0) scrolled.push({ el, top: el.scrollTop });
  }
  const hidden = resume ? spacers.slice(firstSpacer[kept], firstSpacer[limit]) : spacers;
  const shown = hidden.map((el) => ({ el, display: el.style.display }));
  for (const { el } of shown) el.style.display = "none";
  const rootTop = root.getBoundingClientRect().top / scale + top;
  try {
    return measure();
  } finally {
    for (const { el, display } of shown) el.style.display = display;
    for (const { el, top } of scrolled) if (el.scrollTop !== top) el.scrollTop = top;
  }

  function measure(): Layout | null {
    /** Une coordonnée de l'écran → position dans le texte, en pixels de la page. */
    const flat = (screenY: number) => screenY / scale - rootTop;

    const breaks: Layout["breaks"] = resume ? resume.old.slice(0, kept) : [];
    let pageStart = 0; // début de la page courante (texte sans les espaces)
    let first = true;
    let forceBreak = false;
    let notesHeight = 0; // hauteur des notes de la page courante (séparateur compris)
    // Le titre placé juste avant, s'il est encore sur la page courante.
    let pendingHeading: { item: Item; top: number; breaksBefore: number } | null = null;

    // Calcul partiel : les notes des pages gardées y restent.
    let notesTotal = 0;
    if (resume) {
      let before = 0;
      doc.descendants((n, pos) => {
        if (n.type.name === "footnote") {
          notesTotal++;
          if (pos < startPos) before++;
        }
        return true;
      });
      if (before > resume.oldNotePages.length) return null;
      notePages.push(...resume.oldNotePages.slice(0, before));
    }
    // En dessous, le reste peut attendre (une page de marge sous l'écran).
    const stopBelow = window.innerHeight + height * scale;
    const oldIndex = new Map(resume?.old.map((b, i) => [b.pos, i]));
    let lastAt = 0;
    // Écart d'arrondi reporté d'une page à l'autre (voir `newPage`).
    let drift = 0;
    let checked = breaks.length;

    const room = (extraNotes: number) => {
      const n = notesHeight + extraNotes;
      return usable - (n > 0 ? n + NOTE_SEPARATOR_PX : 0);
    };
    // `repeated` : hauteur de l'en-tête de tableau recopié en haut de la
    // nouvelle page, avant le bloc qui y passe.
    const newPage = (pos: number, at: number, kind: BreakKind, collapsed = 0, repeated = 0) => {
      // Le haut du bloc (avec sa marge) peut déjà dépasser un peu du bas de
      // la page : l'espace est alors un peu moins haut que les deux marges.
      // (Ramener ce dépassement à 0 décalait toutes les pages suivantes.)
      const exact = Math.max(0, usable - (at - pageStart) + bottom + top);
      // Le moteur web arrondit chaque hauteur au 1/64 de pixel inférieur :
      // sur des centaines de pages, le texte remontait peu à peu par rapport
      // aux feuilles. On arrondit nous-mêmes, en reportant l'écart sur la
      // page suivante.
      const height = round64(exact + collapsed + drift) - collapsed;
      drift += exact - height;
      breaks.push({ pos, height, kind, collapsed, node: startNode(doc, pos, kind) });
      pageStart = at - repeated;
      notesHeight = 0;
      lastAt = at;
    };

    // Calcul partiel, après chaque bloc : faut-il continuer ? Renvoie les
    // anciennes coupures à garder après les nouvelles, ou null pour continuer.
    const enough = (): { tail: Break[]; from: number; stale: boolean } | null => {
      if (!resume || breaks.length === checked) return null;
      checked = breaks.length;
      const last = breaks[breaks.length - 1];
      if (resume.converge && last.pos >= resume.to && last.kind !== "row" && notesTotal === resume.oldNotePages.length) {
        // Même coupure qu'avant, après le passage modifié : tout ce qui suit
        // est identique, la suite des anciennes pages est la bonne.
        const j = oldIndex.get(last.pos);
        // Le bloc où commençait l'ancienne page doit être le même (sinon,
        // par exemple, un titre effacé : l'ancienne coupure a glissé jusqu'au
        // bloc d'après, mais sa page commençait par le titre).
        if (j !== undefined && resume.old[j].kind === last.kind && resume.old[j].node && resume.old[j].node === last.node) return { tail: resume.old.slice(j + 1), from: j + 1, stale: false };
      }
      // Bien en dessous de l'écran : la suite sera refaite à la pause.
      if ((lastAt + rootTop) * scale > stopBelow) return staleAfter();
      return null;
    };
    // Arrêt avant la fin : les anciennes coupures d'après la dernière
    // nouvelle sont gardées telles quelles, en attendant la pause.
    const staleAfter = () => {
      const after = breaks.length ? breaks[breaks.length - 1].pos : -1;
      let from = resume!.old.findIndex((b) => b.pos > after);
      if (from < 0) from = resume!.old.length;
      return { tail: resume!.old.slice(from), from, stale: true };
    };

    let started = !resume || kept === 0;
    for (const item of collectItems(view, startPos)) {
      // Plus bas, les anciens espaces sont encore affichés : on s'arrête.
      if (item.pos + item.node.nodeSize > limitPos) return finish(staleAfter());
      const rect = item.dom.getBoundingClientRect();
      const blockTop = flat(item.breakDom.getBoundingClientRect().top);
      const blockBottom = flat(rect.bottom);
      if (!started) {
        // Reprise en haut de la page `kept` : le bloc doit y être
        // exactement (sinon quelque chose au-dessus a changé de hauteur).
        if (item.breakPos !== startPos) return null;
        const gap = parseFloat(getComputedStyle(root).getPropertyValue("--page-gap")) || 0;
        if (Math.abs(blockTop - kept * (height + gap)) > 1.5) return null;
        pageStart = blockTop;
        started = true;
      }

      const notes = blockNotes(item.node, options.noteHeight, notePages.length);
      const own = notes.reduce((a, b) => a + b, 0);
      let notePage = breaks.length;

      const overflows = blockBottom - pageStart > room(own);
      // Coupé au milieu (même le tout premier bloc, s'il dépasse d'une page).
      const lines = !forceBreak && overflows ? splitLines(view, item, flat, scale, pageStart + room(own)) : null;
      if (lines || (!first && (forceBreak || overflows))) {
        if (lines) {
          // Coupé au milieu : le début reste sur la page, la suite passe à la
          // page suivante (autant de fois que nécessaire).
          notesHeight += own;
          notePage = breaks.length;
          let cut: { pos: number; top: number } | null = lines;
          while (cut) {
            newPage(cut.pos, cut.top, "line");
            cut = blockBottom - pageStart > usable ? splitLines(view, item, flat, scale, pageStart + usable) : null;
          }
          pendingHeading = null;
          for (let i = 0; i < notes.length; i++) notePages.push(notePage);
          first = false;
          forceBreak = false;
          const stop = enough();
          if (stop) return finish(stop);
          continue;
        }
        if (pendingHeading && pendingHeading.breaksBefore === breaks.length && pendingHeading.top > pageStart) {
          // Le titre juste au-dessus descend avec ce paragraphe.
          newPage(pendingHeading.item.breakPos, pendingHeading.top, "block", gapAbove(pendingHeading.item, scale));
        } else if (ROWS.has(item.node.type.name) && item.breakPos === item.pos) {
          // Entre deux lignes d'un même tableau, avec sa ligne d'en-tête
          // recopiée en haut de la nouvelle page.
          const header = headerRowOf(doc, item.pos);
          const headerDom = header ? view.nodeDOM(header.pos) : null;
          const repeated = headerDom instanceof HTMLElement ? headerDom.getBoundingClientRect().height / scale : 0;
          newPage(item.breakPos, blockTop, "row", 0, repeated);
          let cols = 0;
          item.node.forEach((cell) => (cols += cell.attrs.colspan ?? 1));
          breaks[breaks.length - 1].cols = cols;
          breaks[breaks.length - 1].header = repeated;
        } else {
          newPage(item.breakPos, blockTop, "block", gapAbove(item, scale));
        }
        notePage = breaks.length;
        // Encore plus haut que toute la nouvelle page : coupé entre deux lignes.
        let cut = blockBottom - pageStart > room(own) ? splitLines(view, item, flat, scale, pageStart + room(own)) : null;
        while (cut) {
          newPage(cut.pos, cut.top, "line");
          cut = blockBottom - pageStart > usable ? splitLines(view, item, flat, scale, pageStart + usable) : null;
        }
      }
      notesHeight += own;
      for (let i = 0; i < notes.length; i++) notePages.push(notePage);
      pendingHeading = HEADINGS.has(item.node.type.name) || isHeaderRow(doc, item)
        ? { item, top: blockTop, breaksBefore: breaks.length }
        : null;
      first = false;
      forceBreak = item.node.type.name === "pageBreak";
      const stop = enough();
      if (stop) return finish(stop);
    }
    if (!started) return null;

    return { breaks, pages: breaks.length + 1, notePages };

    // Arrêt d'un calcul partiel : les anciennes coupures d'après suivent
    // les nouvelles, et leurs notes aussi (décalées d'autant de pages).
    function finish({ tail, from, stale }: { tail: Break[]; from: number; stale: boolean }): Layout {
      const exact = breaks.length ? breaks[breaks.length - 1].pos : 0;
      const shift = breaks.length - from;
      const rest = Math.max(0, notesTotal - notePages.length);
      const old = resume!.oldNotePages;
      notePages.push(...old.slice(Math.max(0, old.length - rest)).map((p) => Math.max(0, p + shift)));
      while (notePages.length < notesTotal) notePages.push(breaks.length + tail.length);
      breaks.push(...tail);
      return { breaks, pages: breaks.length + 1, notePages, stale, exact };
    }
  }
}

/**
 * Espace entre le bloc et celui qui le précède : les marges des deux, qui
 * se fondent en une seule (« fusion des marges » en CSS). L'espace de
 * pagination est fait d'une marge qui se fond avec elles : il doit donc
 * les inclure pour décaler le bloc d'exactement la hauteur voulue.
 */
function gapAbove(item: Item, scale: number) {
  let prev = item.breakDom.previousElementSibling;
  while (prev?.classList.contains("page-spacer")) prev = prev.previousElementSibling;
  if (!prev) return 0;
  const gap = item.breakDom.getBoundingClientRect().top - prev.getBoundingClientRect().bottom;
  return Math.max(0, gap / scale);
}

/**
 * Cherche où couper un paragraphe pour que sa partie haute finisse avant
 * `limit` : la position du début de la première ligne qui dépasse, et le
 * haut de cette ligne. Null si le
 * paragraphe ne se coupe pas (pas du texte, ou pas même une ligne ne tient).
 */
function splitLines(
  view: EditorView,
  item: Item,
  flat: (screenY: number) => number,
  scale: number,
  limit: number,
): { pos: number; top: number } | null {
  const { node, pos } = item;
  // Un titre ne se coupe pas.
  if (!node.isTextblock || HEADINGS.has(node.type.name)) return null;
  if (node.content.size === 0) return null;
  const start = pos + 1;
  const end = pos + node.nodeSize - 1;
  const style = getComputedStyle(item.dom);
  const lineHeight = parseFloat(style.lineHeight);
  const fontSize = parseFloat(style.fontSize);
  // Le rectangle d'un caractère est un peu moins haut que sa ligne.
  const leading =
    Number.isFinite(lineHeight) && Number.isFinite(fontSize) ? Math.max(0, (lineHeight - fontSize * 1.2) / 2) : 0;
  const bottomOf = (p: number) => flat(view.coordsAtPos(p, 1).bottom) + leading;
  // Première position dont la ligne dépasse (les lignes vont de haut en bas).
  let lo = start;
  let hi = end;
  if (bottomOf(end - 1 < start ? start : end - 1) <= limit) return null;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (bottomOf(mid) > limit) hi = mid;
    else lo = mid + 1;
  }
  if (lo <= start) return null;
  // Revenir au tout début de cette ligne (un caractère plus petit, sur la
  // même ligne, peut finir un peu plus haut) : la première position dont le
  // haut est au niveau de cette ligne.
  const lineTop = view.coordsAtPos(lo, 1).top;
  const sameLine = lineTop - (Number.isFinite(fontSize) ? fontSize : 12) * 0.5 * scale;
  let a = start;
  let b = lo;
  while (a < b) {
    const mid = (a + b) >> 1;
    if (view.coordsAtPos(mid, 1).top >= sameLine) b = mid;
    else a = mid + 1;
  }
  const cut = a;
  if (cut <= start) return null;
  // Jamais une ligne seule en bas de page (« ligne orpheline ») : avec une
  // seule ligne avant la coupure, tout le paragraphe passe à la page suivante.
  if (Math.abs(view.coordsAtPos(start, 1).top - view.coordsAtPos(cut - 1, 1).top) < 1) return null;
  return { pos: cut, top: flat(lineTop) - leading };
}

/** Arrondi au 1/64 de pixel, la précision des mises en page du moteur web. */
const round64 = (px: number) => Math.round(px * 64) / 64;

/**
 * L'espace entre deux feuilles dépend de `--page-gap` (24 px à l'écran,
 * 0 à l'impression) : l'impression découpe ainsi exactement aux mêmes
 * endroits qu'à l'écran, sans recalcul.
 */
function spacer(height: number, kind: BreakKind, collapsed: number, cols = 1) {
  if (kind === "row") {
    // Dans un tableau : une ligne vide, d'une seule case sans bordure.
    const row = document.createElement("tr");
    row.className = "page-spacer";
    row.contentEditable = "false";
    const cell = document.createElement("td");
    cell.colSpan = cols;
    cell.style.cssText = `height: calc(${round64(height)}px + var(--page-gap)); padding: 0; border: none; background: none;`;
    row.append(cell);
    return row;
  }
  const inline = kind === "line";
  const el = document.createElement(inline ? "span" : "div");
  el.className = "page-spacer";
  el.contentEditable = "false";
  el.style.display = "block";
  if (inline) {
    // Au milieu d'un paragraphe, un <span> affiché comme un bloc coupe la
    // ligne sans casser le paragraphe.
    el.style.height = `calc(${round64(height)}px + var(--page-gap))`;
  } else {
    // Entre deux blocs : une marge vide, qui se fond avec celles des blocs
    // autour au lieu de s'y ajouter (sinon chaque page décalerait la suite).
    el.style.height = "0";
    el.style.marginBottom = `calc(${round64(height + collapsed)}px + var(--page-gap))`;
  }
  return el;
}

/**
 * Copie de la ligne d'en-tête du tableau où se trouve `pos`, pour le haut
 * d'une nouvelle page. Elle n'est pas modifiable : on change l'en-tête dans
 * la vraie première ligne, et la copie suit au calcul suivant.
 */
function headerCopy(view: EditorView, pos: number) {
  const header = headerRowOf(view.state.doc, pos);
  const dom = header ? view.nodeDOM(header.pos) : null;
  const row = dom instanceof HTMLElement ? (dom.cloneNode(true) as HTMLElement) : document.createElement("tr");
  row.classList.add("page-spacer", "repeated-header");
  row.contentEditable = "false";
  row.setAttribute("aria-hidden", "true");
  row.querySelectorAll(".selectedCell").forEach((el) => el.classList.remove("selectedCell"));
  row.querySelectorAll(".column-resize-handle").forEach((el) => el.remove());
  return row;
}

/** Texte de la ligne d'en-tête : s'il change, la copie est refaite. */
function headerText(doc: PMNode, pos: number) {
  try {
    return headerRowOf(doc, pos)?.node.textContent ?? "";
  } catch {
    return "";
  }
}

/** Place du trait au-dessus des notes de bas de page. */
export const NOTE_SEPARATOR_PX = 18;

export interface PaginationOptions {
  getSetup: () => PageSetup;
  /** Appelé après chaque calcul, pour dessiner les feuilles et les notes. */
  onLayout: (pages: number, notePages: number[]) => void;
  /** Appelé ensuite, une fois les espaces entre les pages en place. */
  onPlaced: () => void;
  /** Hauteur d'une note de bas de page (texte, numéro `index` à partir de 0). */
  noteHeight: (content: string, index: number) => number;
}

export const Pagination = Extension.create<PaginationOptions>({
  name: "pagination",

  addOptions() {
    return {
      getSetup: () => DEFAULT_PAGE_SETUP,
      onLayout: () => {},
      onPlaced: () => {},
      noteHeight: () => 0,
    };
  },

  addProseMirrorPlugins() {
    const options = this.options;
    let frame = 0;
    // Vrai pendant que ce plugin pose ses propres espaces entre les pages :
    // cette mise à jour-là ne demande pas de nouveau calcul.
    let placing = false;

    // Seul le curseur a bougé (flèches, clic) : le texte et ce qui est
    // affiché autour (commentaires, suggestions, table des matières…) sont
    // les mêmes, les pages aussi. Mesurer tout le document pour rien
    // rendait les longs documents lents.
    const onlyCursorMoved = (state: EditorState, prev: EditorState) =>
      state.doc === prev.doc &&
      key.getState(state)!.breaks !== "" &&
      state.plugins.every((p) => p.spec.key === key || p.getState(state) === p.getState(prev));

    // Ce qui a changé dans le texte depuis le dernier calcul : de `dirtyFrom`
    // jusqu'à `dirtyEnd` caractères de la fin (le début et la fin du texte
    // sont identiques). `needFull` : tout recalculer (police, image, format
    // de page, autre affichage…).
    let dirtyFrom: number | null = null;
    let dirtyEnd = Infinity;
    let needFull = true;
    let notePages: number[] = [];
    // Calcul partiel arrêté sous l'écran : la fin du document attend une
    // pause dans la frappe (`later`). `exact` : jusqu'où les pages sont justes.
    let later = 0;
    let stale = false;
    let exact = 0;
    /** Temps sans frappe avant de refaire les pages de tout le document. */
    const PAUSE_MS = 400;

    // Recalcul des pages, au plus une fois par image affichée
    // (requestAnimationFrame) : taper plusieurs lettres très vite ne lance
    // qu'un calcul. Si les coupures n'ont pas changé (même « signature »),
    // on ne touche à rien ; sinon on remplace les espaces entre les pages.
    //
    // Pendant la frappe, le calcul est partiel : seules les pages autour du
    // texte modifié et celles à l'écran sont refaites tout de suite. S'il
    // reste des pages plus bas, elles sont refaites à la première pause
    // (comme LibreOffice), ou dès qu'on fait défiler jusqu'à elles.
    const relayout = (view: EditorView) => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => run(view));
    };
    const run = (view: EditorView) => {
      if (view.isDestroyed) return;
      cancelAnimationFrame(frame);
      clearTimeout(later);
      const setup = options.getSetup();
      const current = key.getState(view.state)!;
      const doc = view.state.doc;
      // Les coupures affichées (elles ont suivi le texte pendant la frappe).
      const old: Break[] | null = current.breaks
        ? current.decorations
            .find()
            .filter((d) => !d.spec.headerCopy)
            .map((d) => ({ pos: d.from, ...(d.spec.page as Omit<Break, "pos">) }))
            .sort((a, b) => a.pos - b.pos)
        : null;
      let layout: Layout | null = null;
      if (!needFull && dirtyFrom !== null && old) {
        layout = computeLayout(view, setup, options, {
          old,
          oldNotePages: notePages,
          from: dirtyFrom,
          to: Math.max(dirtyFrom, doc.content.size - dirtyEnd),
          // Tant que la fin attend la pause, les anciennes coupures d'en
          // bas ne sont pas sûres : on ne s'y fie pas.
          converge: !stale,
        });
      }
      layout ??= computeLayout(view, setup, options)!;
      needFull = false;
      dirtyFrom = null;
      dirtyEnd = Infinity;
      notePages = layout.notePages;
      stale = !!layout.stale;
      exact = layout.exact ?? 0;
      if (stale) {
        later = window.setTimeout(() => {
          needFull = true;
          run(view);
        }, PAUSE_MS);
      }
      const signature = (b: Break) =>
        `${b.kind}${b.pos}:${Math.round(b.height)}:${Math.round(b.collapsed)}:${b.cols ?? ""}:${Math.round(b.header ?? 0)}` +
        (b.header ? `:${headerText(doc, b.pos)}` : "");
      const wanted = layout.breaks.map(signature).join(",");
      options.onLayout(layout.pages, layout.notePages);
      // Les espaces déjà affichés ont suivi le texte (positions décalées
      // par la frappe) : s'ils sont déjà au bon endroit, rien à faire.
      const shown = old ? old.map(signature).join(",") : null;
      if (wanted === shown) return options.onPlaced();
      const decorations = DecorationSet.create(
        view.state.doc,
        layout.breaks.flatMap((b) => [
          Decoration.widget(b.pos, () => spacer(b.height, b.kind, b.collapsed, b.cols), {
            side: -2,
            // Sans la position : un espace qui a seulement suivi le texte
            // garde le même élément à l'écran (pas besoin de le redessiner).
            key: `page-${b.kind}-${Math.round(b.height)}-${Math.round(b.collapsed)}-${b.cols ?? ""}`,
            page: { height: b.height, kind: b.kind, collapsed: b.collapsed, cols: b.cols, header: b.header, node: b.node },
            ignoreSelection: true,
          }),
          // L'en-tête du tableau recopié, juste après l'espace.
          ...(b.header
            ? [
                Decoration.widget(b.pos, (v, getPos) => headerCopy(v, getPos() ?? b.pos), {
                  side: -1,
                  key: `header-${Math.round(b.header)}-${headerText(doc, b.pos)}`,
                  headerCopy: true,
                  ignoreSelection: true,
                }),
              ]
            : []),
        ]),
      );
      placing = true;
      try {
        view.dispatch(
          view.state.tr.setMeta(key, { decorations, breaks: wanted || "-" }).setMeta("addToHistory", false),
        );
      } finally {
        placing = false;
      }
      options.onPlaced();
    };

    return [
      new Plugin({
        key,
        state: {
          init: () => ({ decorations: DecorationSet.empty, breaks: "" }),
          apply(tr, value) {
            const next = tr.getMeta(key);
            if (next) return next;
            return { ...value, decorations: value.decorations.map(tr.mapping, tr.doc) };
          },
        },
        props: {
          decorations: (state) => key.getState(state)!.decorations,
        },
        view(view) {
          relayout(view);
          // Les images se chargent après coup et changent les hauteurs.
          const onLoad = () => {
            needFull = true;
            relayout(view);
          };
          view.dom.addEventListener("load", onLoad, true);
          // La table des matières a changé de contenu (toc.ts).
          view.dom.addEventListener("tm-resize", onLoad);
          // De même pour les polices (Lexend, polices importées) : le texte
          // change de largeur une fois la police arrivée.
          document.fonts?.addEventListener("loadingdone", onLoad);
          // Toutes les pages justes, tout de suite (avant d'imprimer).
          const flushNow = () => {
            if (!stale && !needFull && dirtyFrom === null) return;
            needFull = true;
            run(view);
          };
          flushers.set(view, flushNow);
          window.addEventListener("beforeprint", flushNow);
          // On fait défiler vers des pages pas encore refaites : on les
          // refait sans attendre la pause.
          const onScroll = () => {
            if (!stale) return;
            let y = 0;
            try {
              y = view.coordsAtPos(Math.min(exact, view.state.doc.content.size)).top;
            } catch {
              // Position introuvable : on refait tout, par précaution.
            }
            if (y < window.innerHeight + 100) flushNow();
          };
          document.addEventListener("scroll", onScroll, { capture: true, passive: true });
          return {
            update: (v, prev) => {
              if (placing || onlyCursorMoved(v.state, prev)) return;
              if (v.state.doc !== prev.doc && key.getState(v.state)!.breaks !== "") {
                // Le texte a changé : on note où (le début et la fin
                // identiques), pour ne refaire que les pages concernées.
                const start = prev.doc.content.findDiffStart(v.state.doc.content);
                if (start !== null) {
                  const end = prev.doc.content.findDiffEnd(v.state.doc.content);
                  const to = Math.max(start, end ? end.b : v.state.doc.content.size);
                  dirtyFrom = Math.min(dirtyFrom ?? start, start);
                  dirtyEnd = Math.min(dirtyEnd, v.state.doc.content.size - to);
                }
              } else {
                needFull = true;
              }
              relayout(v);
            },
            destroy: () => {
              cancelAnimationFrame(frame);
              clearTimeout(later);
              flushers.delete(view);
              view.dom.removeEventListener("load", onLoad, true);
              view.dom.removeEventListener("tm-resize", onLoad);
              document.fonts?.removeEventListener("loadingdone", onLoad);
              window.removeEventListener("beforeprint", flushNow);
              document.removeEventListener("scroll", onScroll, { capture: true });
            },
          };
        },
      }),
    ];
  },
});

/** Pour chaque éditeur : refaire tout de suite les pages qui attendent la pause. */
const flushers = new WeakMap<EditorView, () => void>();

/**
 * Toutes les pages justes, tout de suite : pendant la frappe, celles du bas
 * du document attendent une pause. À appeler avant d'imprimer.
 */
export function flushPagination(view: EditorView) {
  flushers.get(view)?.();
}

/** Force un nouveau calcul (après un changement de format de page). */
export function refreshPagination(view: EditorView) {
  view.dispatch(
    view.state.tr.setMeta(key, { decorations: DecorationSet.empty, breaks: "" }).setMeta("addToHistory", false),
  );
}
