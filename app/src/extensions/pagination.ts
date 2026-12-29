// Pagination à l'écran. Le texte reste un seul bloc éditable : les feuilles
// sont dessinées derrière lui, et des espaces (décorations ProseMirror, hors du
// document) repoussent à la page suivante ce qui dépasse.
//
// - Listes et citations : découpées par élément ; tableaux : par ligne.
// - Paragraphes et blocs de code : coupés entre deux lignes si nécessaire.
// - Images plus hautes qu'une page : réduites (styles.css).
// - Ligne d'en-tête d'un tableau : répétée en haut de chaque page (copie
//   affichée, hors du document), jamais seule en bas de page.
// - Pendant la frappe : recalcul immédiat des pages modifiées et visibles, le
//   reste à la première pause ou au défilement.
//
// Limite connue : une ligne de tableau plus haute qu'une page déborde.

import { Extension, Node, mergeAttributes } from "@tiptap/core";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";
import type { Node as PMNode } from "@tiptap/pm/model";

// Formats identiques à `PageSize` (crates/tm-model).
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
  /** Dimensions en portrait du format personnalisé, en millimètres. */
  customWidth: number;
  customHeight: number;
  landscape: boolean;
  /** Marges en millimètres. */
  margins: { top: number; bottom: number; left: number; right: number };
  pageNumbers: boolean;
  /** Numéro de la première page. */
  firstPageNumber: number;
  /** Affichage continu, sans pages ; l'export PDF reste paginé. */
  pageless: boolean;
  /** En-tête et pied de page, identiques sur chaque page (vide : aucun). */
  header: string;
  footer: string;
  /** Ni en-tête ni pied sur la première page. */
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
/** Espace entre deux feuilles à l'écran (`--page-gap`, 0 à l'impression). */
export const SCREEN_GAP_PX = 24;

/** Limites d'un côté personnalisé : de 5 cm à 1 m. */
export const clampSide = (mm: number) => Math.min(1000, Math.max(50, mm));

/** Dimensions de la page en millimètres, selon l'orientation. */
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
 * Type de coupure : `line` dans un paragraphe, `row` entre deux lignes d'un
 * tableau, `block` entre deux blocs.
 */
type BreakKind = "block" | "line" | "row";

interface Break {
  pos: number;
  height: number;
  kind: BreakKind;
  /** Marges fusionnées avec l'espace (coupure entre deux blocs). */
  collapsed: number;
  /** Nombre de colonnes du tableau (coupure entre deux lignes). */
  cols?: number;
  /** Hauteur de l'en-tête répété en haut de la page (0 : aucun). */
  header?: number;
  /**
   * Bloc où commence la page, au moment du calcul (le paragraphe, pour une
   * coupure `line`). Une identité d'objet conservée signifie que le bloc n'a
   * pas été modifié.
   */
  node?: PMNode | null;
}

interface Layout {
  /** Débuts de page : position où insérer l'espace, hauteur et type de coupure. */
  breaks: Break[];
  pages: number;
  /** Page (à partir de 0) de chaque note de bas de page, dans l'ordre. */
  notePages: number[];
  /**
   * Calcul partiel arrêté sous l'écran : les coupures après `exact` sont
   * périmées et seront recalculées à la pause.
   */
  stale?: boolean;
  exact?: number;
}

/** Hauteurs des notes appelées par un bloc, en pixels de la page. */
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

/** Blocs dont les éléments sont paginés un par un. */
const CONTAINERS = new Set(["bulletList", "orderedList", "taskList", "listItem", "taskItem", "blockquote", "table"]);
/** Lignes de tableau : l'espace inséré avant elles est lui-même une ligne. */
const ROWS = new Set(["tableRow"]);
/** Titres : jamais seuls en bas de page. */
const HEADINGS = new Set(["heading"]);

/**
 * Position de la ligne d'en-tête du tableau contenant `rowPos`, si sa première
 * ligne ne contient que des cellules d'en-tête.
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

/** Ligne d'en-tête de tableau : comme un titre, reste avec la ligne suivante. */
const isHeaderRow = (doc: PMNode, item: Item) =>
  ROWS.has(item.node.type.name) && headerRowOf(doc, item.pos)?.pos === item.pos;

/** Bloc « feuille » à placer sur les pages (paragraphe, titre, image…). */
interface Item {
  node: PMNode;
  pos: number;
  /**
   * Position où insérer l'espace avant ce bloc. Pour le premier paragraphe d'un
   * élément de liste, avant l'élément, afin que la puce suive le texte.
   */
  breakPos: number;
  breakDom: HTMLElement;
  dom: HTMLElement;
}

/**
 * Blocs « feuilles » dans l'ordre, à partir de `from`. Générateur : un calcul
 * interrompu ne parcourt pas tout le document.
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

/** Données d'un calcul partiel : coupures affichées et plage modifiée depuis. */
interface Resume {
  /** Coupures affichées (positions déjà décalées par la frappe). */
  old: Break[];
  oldNotePages: number[];
  /** Plage modifiée ; le reste est identique. */
  from: number;
  to: number;
  /**
   * Vrai si toutes les coupures affichées sont exactes : après la plage
   * modifiée, le calcul s'arrête dès qu'une nouvelle coupure coïncide avec une
   * ancienne.
   */
  converge: boolean;
}

/**
 * Mesure chaque bloc affiché et détermine les débuts de page. Un bloc qui
 * dépasserait du bas de la page, notes de bas de page comprises, passe à la
 * suivante, ou est coupé entre deux lignes s'il s'agit d'un paragraphe.
 *
 * Calcul partiel (`resume`) : reprend deux pages avant la plage modifiée et
 * s'arrête quand les coupures coïncident avec les anciennes, ou sous le bas de
 * l'écran. Renvoie null si le calcul partiel n'est pas fiable ; un calcul
 * complet est alors nécessaire.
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

  // Conversion des mesures à l'écran (zoom compris) en pixels de la page.
  //
  // La largeur mesurée est arrondie au 1/64 de pixel. L'erreur sur le rapport
  // (0,99998 au lieu de 1) se cumule sur des centaines de pages et décale le
  // texte par rapport aux feuilles : le zoom est donc arrondi au centième.
  const rootWidth = root.getBoundingClientRect().width;
  const measured = rootWidth > 0 ? rootWidth / width : 1;
  const rounded = Math.round(measured * 100) / 100;
  const scale = Math.abs(rounded - measured) < 0.002 ? rounded : measured;

  // Les espaces existants sont masqués pendant la mesure, pour retrouver la
  // position naturelle du texte. Aucun affichage intermédiaire : tout se passe
  // dans la même image.
  //
  // Le masquage peut déclencher l'ancrage du défilement (scroll anchoring) de
  // Chromium et WebView2. La position de défilement est donc sauvegardée avant
  // et rétablie après, et le haut du texte n'est mesuré qu'une fois les espaces
  // masqués ; sinon toutes les mesures sont décalées.
  const spacers = [...root.querySelectorAll<HTMLElement>(".page-spacer")];

  // Calcul partiel : reprise au début de la page `kept`, deux pages avant la
  // plage modifiée (le texte peut remonter d'une page, et un titre suit le
  // paragraphe suivant). Les espaces précédents restent en place. Les suivants
  // ne sont masqués que jusqu'à la page `limit`, sous l'écran, où le calcul
  // s'arrête au plus tard : les masquer tous est coûteux.
  let kept = 0;
  let limit = 0;
  /**
   * Premier espace de chaque coupure (l'en-tête de tableau répété compte pour
   * un de plus).
   */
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
    // La reprise n'est possible qu'à une coupure entre deux blocs.
    while (kept > 0 && old[kept - 1].kind !== "block") kept--;
    // Première coupure affichée deux pages sous le bas de l'écran, et au moins
    // trois pages après la plage modifiée.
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
    /**
     * Convertit une ordonnée de l'écran en position dans le texte, en pixels de
     * la page.
     */
    const flat = (screenY: number) => screenY / scale - rootTop;

    const breaks: Layout["breaks"] = resume ? resume.old.slice(0, kept) : [];
    let pageStart = 0; // début de la page courante (texte sans les espaces)
    let first = true;
    let forceBreak = false;
    let notesHeight = 0; // hauteur des notes de la page courante (séparateur compris)
    // Titre précédent, s'il est encore sur la page courante.
    let pendingHeading: { item: Item; top: number; breaksBefore: number } | null = null;

    // Calcul partiel : notes des pages conservées.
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
    // Seuil au-delà duquel le calcul peut être différé (une page sous l'écran).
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
    // `repeated` : hauteur de l'en-tête de tableau répété en haut de la
    // nouvelle page.
    const newPage = (pos: number, at: number, kind: BreakKind, collapsed = 0, repeated = 0) => {
      // Le haut du bloc, marge comprise, peut déjà dépasser du bas de la page :
      // l'espace est alors inférieur aux deux marges. Ne pas ramener ce
      // dépassement à 0, ce qui décalerait les pages suivantes.
      const exact = Math.max(0, usable - (at - pageStart) + bottom + top);
      // Le moteur web tronque chaque hauteur au 1/64 de pixel, ce qui décale le
      // texte sur les longs documents. L'arrondi est donc fait ici, avec report
      // de l'écart sur la page suivante.
      const height = round64(exact + collapsed + drift) - collapsed;
      drift += exact - height;
      breaks.push({ pos, height, kind, collapsed, node: startNode(doc, pos, kind) });
      pageStart = at - repeated;
      notesHeight = 0;
      lastAt = at;
    };

    // Calcul partiel, après chaque bloc : renvoie les anciennes coupures à
    // conserver, ou null s'il faut continuer.
    const enough = (): { tail: Break[]; from: number; stale: boolean } | null => {
      if (!resume || breaks.length === checked) return null;
      checked = breaks.length;
      const last = breaks[breaks.length - 1];
      if (resume.converge && last.pos >= resume.to && last.kind !== "row" && notesTotal === resume.oldNotePages.length) {
        // Coupure identique à l'ancienne après la plage modifiée : les
        // suivantes sont conservées.
        const j = oldIndex.get(last.pos);
        // Le bloc de début de page doit être le même. Contre-exemple : après
        // suppression d'un titre en début de page, l'ancienne coupure glisse au
        // bloc suivant.
        if (j !== undefined && resume.old[j].kind === last.kind && resume.old[j].node && resume.old[j].node === last.node) return { tail: resume.old.slice(j + 1), from: j + 1, stale: false };
      }
      // Sous l'écran : la suite est différée jusqu'à la pause.
      if ((lastAt + rootTop) * scale > stopBelow) return staleAfter();
      return null;
    };
    // Arrêt anticipé : les anciennes coupures suivantes sont conservées jusqu'à
    // la pause.
    const staleAfter = () => {
      const after = breaks.length ? breaks[breaks.length - 1].pos : -1;
      let from = resume!.old.findIndex((b) => b.pos > after);
      if (from < 0) from = resume!.old.length;
      return { tail: resume!.old.slice(from), from, stale: true };
    };

    let started = !resume || kept === 0;
    for (const item of collectItems(view, startPos)) {
      // Au-delà, les anciens espaces sont encore affichés : arrêt.
      if (item.pos + item.node.nodeSize > limitPos) return finish(staleAfter());
      const rect = item.dom.getBoundingClientRect();
      const blockTop = flat(item.breakDom.getBoundingClientRect().top);
      const blockBottom = flat(rect.bottom);
      if (!started) {
        // Reprise en haut de la page `kept` : si le bloc n'y est pas
        // exactement, une hauteur a changé au-dessus.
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
      // Coupure dans le bloc, même le premier s'il dépasse une page.
      const lines = !forceBreak && overflows ? splitLines(view, item, flat, scale, pageStart + room(own)) : null;
      if (lines || (!first && (forceBreak || overflows))) {
        if (lines) {
          // Le début du bloc reste sur la page, la suite passe à la suivante,
          // autant de fois que nécessaire.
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
          // Le titre précédent suit ce paragraphe.
          newPage(pendingHeading.item.breakPos, pendingHeading.top, "block", gapAbove(pendingHeading.item, scale));
        } else if (ROWS.has(item.node.type.name) && item.breakPos === item.pos) {
          // Entre deux lignes d'un tableau, avec répétition de l'en-tête.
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
        // Plus haut que la nouvelle page : coupé entre deux lignes.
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

    // Arrêt d'un calcul partiel : ajoute les anciennes coupures et leurs notes,
    // décalées du même nombre de pages.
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
 * Espace entre le bloc et le précédent, après fusion de leurs marges CSS.
 * L'espace de pagination est lui-même une marge fusionnée avec elles : il doit
 * les inclure pour décaler le bloc de la hauteur voulue.
 */
function gapAbove(item: Item, scale: number) {
  let prev = item.breakDom.previousElementSibling;
  while (prev?.classList.contains("page-spacer")) prev = prev.previousElementSibling;
  if (!prev) return 0;
  const gap = item.breakDom.getBoundingClientRect().top - prev.getBoundingClientRect().bottom;
  return Math.max(0, gap / scale);
}

/**
 * Cherche où couper un paragraphe pour que sa première partie finisse avant
 * `limit`. Renvoie le début et le haut de la première ligne qui dépasse, ou
 * null si le bloc ne peut pas être coupé.
 */
function splitLines(
  view: EditorView,
  item: Item,
  flat: (screenY: number) => number,
  scale: number,
  limit: number,
): { pos: number; top: number } | null {
  const { node, pos } = item;
  // Un titre n'est jamais coupé.
  if (!node.isTextblock || HEADINGS.has(node.type.name)) return null;
  if (node.content.size === 0) return null;
  const start = pos + 1;
  const end = pos + node.nodeSize - 1;
  const style = getComputedStyle(item.dom);
  const lineHeight = parseFloat(style.lineHeight);
  const fontSize = parseFloat(style.fontSize);
  // Le rectangle d'un caractère est moins haut que sa ligne.
  const leading =
    Number.isFinite(lineHeight) && Number.isFinite(fontSize) ? Math.max(0, (lineHeight - fontSize * 1.2) / 2) : 0;
  const bottomOf = (p: number) => flat(view.coordsAtPos(p, 1).bottom) + leading;
  // Première position dont la ligne dépasse (recherche dichotomique).
  let lo = start;
  let hi = end;
  if (bottomOf(end - 1 < start ? start : end - 1) <= limit) return null;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (bottomOf(mid) > limit) hi = mid;
    else lo = mid + 1;
  }
  if (lo <= start) return null;
  // Remonte au début de cette ligne : un caractère plus petit sur la même ligne
  // peut finir plus haut.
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
  // Évite une ligne orpheline : si une seule ligne précède la coupure, tout le
  // paragraphe passe à la page suivante.
  if (Math.abs(view.coordsAtPos(start, 1).top - view.coordsAtPos(cut - 1, 1).top) < 1) return null;
  return { pos: cut, top: flat(lineTop) - leading };
}

/** Arrondi au 1/64 de pixel, précision du moteur web. */
const round64 = (px: number) => Math.round(px * 64) / 64;

/**
 * L'espace dépend de `--page-gap` (24 px à l'écran, 0 à l'impression), ce qui
 * conserve les mêmes coupures à l'impression sans recalcul.
 */
function spacer(height: number, kind: BreakKind, collapsed: number, cols = 1) {
  if (kind === "row") {
    // Dans un tableau : une ligne vide, à une seule cellule sans bordure.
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
    // Dans un paragraphe : un <span> en bloc coupe la ligne sans couper le
    // paragraphe.
    el.style.height = `calc(${round64(height)}px + var(--page-gap))`;
  } else {
    // Entre deux blocs : une marge vide, qui fusionne avec celles des blocs
    // voisins au lieu de s'y ajouter.
    el.style.height = "0";
    el.style.marginBottom = `calc(${round64(height + collapsed)}px + var(--page-gap))`;
  }
  return el;
}

/**
 * Copie non modifiable de la ligne d'en-tête du tableau contenant `pos`, pour
 * le haut d'une page. Mise à jour au calcul suivant.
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

/** Texte de la ligne d'en-tête, pour savoir quand refaire la copie. */
function headerText(doc: PMNode, pos: number) {
  try {
    return headerRowOf(doc, pos)?.node.textContent ?? "";
  } catch {
    return "";
  }
}

/** Hauteur réservée au filet au-dessus des notes de bas de page. */
export const NOTE_SEPARATOR_PX = 18;

export interface PaginationOptions {
  getSetup: () => PageSetup;
  /** Appelé après chaque calcul, pour dessiner les feuilles et les notes. */
  onLayout: (pages: number, notePages: number[]) => void;
  /** Appelé une fois les espaces en place. */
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
    // Vrai pendant l'insertion des espaces par ce plugin : cette mise à jour ne
    // déclenche pas de calcul.
    let placing = false;

    // Seule la sélection a changé : document et décorations identiques, donc
    // pas de nouveau calcul.
    const onlyCursorMoved = (state: EditorState, prev: EditorState) =>
      state.doc === prev.doc &&
      key.getState(state)!.breaks !== "" &&
      state.plugins.every((p) => p.spec.key === key || p.getState(state) === p.getState(prev));

    // Plage modifiée depuis le dernier calcul : de `dirtyFrom` à `dirtyEnd`
    // caractères de la fin. `needFull` : calcul complet requis (police, image,
    // format de page…).
    let dirtyFrom: number | null = null;
    let dirtyEnd = Infinity;
    let needFull = true;
    let notePages: number[] = [];
    // Calcul différé de la fin du document (`later`). `exact` : position
    // jusqu'à laquelle les pages sont exactes.
    let later = 0;
    let stale = false;
    let exact = 0;
    /** Durée sans frappe avant le calcul complet. */
    const PAUSE_MS = 400;

    // Recalcule les pages, au plus une fois par image (requestAnimationFrame).
    // Les espaces ne sont remplacés que si les coupures ont changé.
    //
    // Pendant la frappe, le calcul est partiel ; les pages suivantes sont
    // recalculées à la première pause ou au défilement.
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
      // Coupures affichées, dont les positions ont suivi le texte.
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
          // En attente d'un calcul complet, les anciennes coupures ne sont pas
          // fiables.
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
      // Les espaces affichés ont suivi le texte : s'ils sont déjà au bon
      // endroit, rien à faire.
      const shown = old ? old.map(signature).join(",") : null;
      if (wanted === shown) return options.onPlaced();
      const decorations = DecorationSet.create(
        view.state.doc,
        layout.breaks.flatMap((b) => [
          Decoration.widget(b.pos, () => spacer(b.height, b.kind, b.collapsed, b.cols), {
            side: -2,
            // Clé sans la position : un espace seulement décalé conserve son
            // élément DOM.
            key: `page-${b.kind}-${Math.round(b.height)}-${Math.round(b.collapsed)}-${b.cols ?? ""}`,
            page: { height: b.height, kind: b.kind, collapsed: b.collapsed, cols: b.cols, header: b.header, node: b.node },
            ignoreSelection: true,
          }),
          // En-tête de tableau répété, juste après l'espace.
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
          // Le chargement des images modifie les hauteurs.
          const onLoad = () => {
            needFull = true;
            relayout(view);
          };
          view.dom.addEventListener("load", onLoad, true);
          // Émis par la table des matières quand sa hauteur change (toc.ts).
          view.dom.addEventListener("tm-resize", onLoad);
          // Le chargement d'une police modifie la largeur du texte.
          document.fonts?.addEventListener("loadingdone", onLoad);
          // Calcul complet immédiat.
          const flushNow = () => {
            if (!stale && !needFull && dirtyFrom === null) return;
            needFull = true;
            run(view);
          };
          flushers.set(view, flushNow);
          window.addEventListener("beforeprint", flushNow);
          // Défilement vers des pages périmées : recalcul sans attendre la
          // pause.
          const onScroll = () => {
            if (!stale) return;
            let y = 0;
            try {
              y = view.coordsAtPos(Math.min(exact, view.state.doc.content.size)).top;
            } catch {
              // Position introuvable : calcul complet.
            }
            if (y < window.innerHeight + 100) flushNow();
          };
          document.addEventListener("scroll", onScroll, { capture: true, passive: true });
          return {
            update: (v, prev) => {
              if (placing || onlyCursorMoved(v.state, prev)) return;
              if (v.state.doc !== prev.doc && key.getState(v.state)!.breaks !== "") {
                // Texte modifié : seule la plage qui diffère est notée.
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

/** Fonction de calcul immédiat de chaque éditeur. */
const flushers = new WeakMap<EditorView, () => void>();

/** Calcule immédiatement les pages en attente. À appeler avant d'imprimer. */
export function flushPagination(view: EditorView) {
  flushers.get(view)?.();
}

/** Force un nouveau calcul, après un changement de format de page. */
export function refreshPagination(view: EditorView) {
  view.dispatch(
    view.state.tr.setMeta(key, { decorations: DecorationSet.empty, breaks: "" }).setMeta("addToHistory", false),
  );
}
