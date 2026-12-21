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
// Limite connue : une seule ligne de tableau plus haute qu'une page entière
// déborde encore.

import { Extension, Node, mergeAttributes } from "@tiptap/core";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";
import type { Node as PMNode } from "@tiptap/pm/model";

export interface PageSetup {
  size: "A4" | "Letter";
  landscape: boolean;
  /** Marges en millimètres. */
  margins: { top: number; bottom: number; left: number; right: number };
  pageNumbers: boolean;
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
  landscape: false,
  margins: { top: 25.4, bottom: 25.4, left: 25.4, right: 25.4 },
  pageNumbers: true,
  pageless: false,
  header: "",
  footer: "",
  differentFirstPage: false,
};

const SIZES_MM = { A4: [210, 297], Letter: [215.9, 279.4] } as const;
const PX_PER_MM = 96 / 25.4;
/** Espace gris entre deux feuilles à l'écran (`--page-gap`, 0 à l'impression). */
export const SCREEN_GAP_PX = 24;

export function pageSizePx(setup: PageSetup) {
  const [w, h] = SIZES_MM[setup.size];
  const [width, height] = setup.landscape ? [h, w] : [w, h];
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

function collectItems(view: EditorView): Item[] {
  const items: Item[] = [];
  const visit = (parent: PMNode, base: number, hoist: { pos: number; dom: HTMLElement } | null) => {
    parent.forEach((node, offset, index) => {
      const pos = base + offset;
      const dom = view.nodeDOM(pos);
      if (!(dom instanceof HTMLElement)) return;
      const here = index === 0 && hoist ? hoist : { pos, dom };
      if (CONTAINERS.has(node.type.name) && node.childCount > 0) {
        visit(node, pos + 1, here);
      } else {
        items.push({ node, pos, breakPos: here.pos, breakDom: here.dom, dom });
      }
    });
  };
  visit(view.state.doc, 0, null);
  return items;
}

/**
 * Mesure chaque bloc tel qu'il est affiché et décide où commencent les
 * pages. On parcourt les blocs de haut en bas : dès qu'un bloc (avec les
 * notes de bas de page qu'il appelle) dépasserait du bas de la page en
 * cours, il commence une nouvelle page, et on note la hauteur de l'espace à
 * insérer avant lui pour le pousser en haut de la feuille suivante. Un
 * paragraphe qui commence sur la page mais ne la finit pas est coupé entre
 * deux lignes.
 */
function computeLayout(view: EditorView, setup: PageSetup, options: PaginationOptions): Layout {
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
  const scrolled: { el: HTMLElement; top: number }[] = [];
  for (let el = root.parentElement; el; el = el.parentElement) {
    if (el.scrollTop !== 0) scrolled.push({ el, top: el.scrollTop });
  }
  const shown = [...root.querySelectorAll<HTMLElement>(".page-spacer")].map((el) => ({ el, display: el.style.display }));
  for (const { el } of shown) el.style.display = "none";
  // Avec le zoom, les mesures à l'écran sont agrandies : on les ramène en
  // pixels de la page.
  const rootRect = root.getBoundingClientRect();
  const scale = rootRect.width > 0 ? rootRect.width / width : 1;
  const rootTop = rootRect.top / scale + top;
  try {
    return measure();
  } finally {
    for (const { el, display } of shown) el.style.display = display;
    for (const { el, top } of scrolled) if (el.scrollTop !== top) el.scrollTop = top;
  }

  function measure(): Layout {
    /** Une coordonnée de l'écran → position dans le texte, en pixels de la page. */
    const flat = (screenY: number) => screenY / scale - rootTop;

    const breaks: Layout["breaks"] = [];
    let pageStart = 0; // début de la page courante (texte sans les espaces)
    let first = true;
    let forceBreak = false;
    let notesHeight = 0; // hauteur des notes de la page courante (séparateur compris)
    // Le titre placé juste avant, s'il est encore sur la page courante.
    let pendingHeading: { item: Item; top: number; breaksBefore: number } | null = null;

    const room = (extraNotes: number) => {
      const n = notesHeight + extraNotes;
      return usable - (n > 0 ? n + NOTE_SEPARATOR_PX : 0);
    };
    // `repeated` : hauteur de l'en-tête de tableau recopié en haut de la
    // nouvelle page, avant le bloc qui y passe.
    const newPage = (pos: number, at: number, kind: BreakKind, collapsed = 0, repeated = 0) => {
      const height = Math.max(0, usable - (at - pageStart)) + bottom + top;
      breaks.push({ pos, height, kind, collapsed });
      pageStart = at - repeated;
      notesHeight = 0;
    };
    const doc = view.state.doc;

    for (const item of collectItems(view)) {
      const rect = item.dom.getBoundingClientRect();
      const blockTop = flat(item.breakDom.getBoundingClientRect().top);
      const blockBottom = flat(rect.bottom);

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
    }

    return { breaks, pages: breaks.length + 1, notePages };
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
    cell.style.cssText = `height: calc(${height}px + var(--page-gap)); padding: 0; border: none; background: none;`;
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
    el.style.height = `calc(${height}px + var(--page-gap))`;
  } else {
    // Entre deux blocs : une marge vide, qui se fond avec celles des blocs
    // autour au lieu de s'y ajouter (sinon chaque page décalerait la suite).
    el.style.height = "0";
    el.style.marginBottom = `calc(${height + collapsed}px + var(--page-gap))`;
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
  /** Hauteur d'une note de bas de page (texte, numéro `index` à partir de 0). */
  noteHeight: (content: string, index: number) => number;
}

export const Pagination = Extension.create<PaginationOptions>({
  name: "pagination",

  addOptions() {
    return {
      getSetup: () => DEFAULT_PAGE_SETUP,
      onLayout: () => {},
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

    // Recalcul des pages, au plus une fois par image affichée
    // (requestAnimationFrame) : taper plusieurs lettres très vite ne lance
    // qu'un calcul. Si les coupures n'ont pas changé (même « signature »),
    // on ne touche à rien ; sinon on remplace les espaces entre les pages.
    const relayout = (view: EditorView) => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (view.isDestroyed) return;
        const layout = computeLayout(view, options.getSetup(), options);
        const doc = view.state.doc;
        const signature = (b: Break) =>
          `${b.kind}${b.pos}:${Math.round(b.height)}:${Math.round(b.collapsed)}:${b.cols ?? ""}:${Math.round(b.header ?? 0)}` +
          (b.header ? `:${headerText(doc, b.pos)}` : "");
        const wanted = layout.breaks.map(signature).join(",");
        options.onLayout(layout.pages, layout.notePages);
        // Les espaces déjà affichés ont suivi le texte (positions décalées
        // par la frappe) : s'ils sont déjà au bon endroit, rien à faire.
        const current = key.getState(view.state)!;
        const shown = current.breaks
          ? current.decorations
              .find()
              .filter((d) => !d.spec.headerCopy)
              .map((d) => signature({ pos: d.from, ...(d.spec.page as Omit<Layout["breaks"][number], "pos">) }))
              .join(",")
          : null;
        if (wanted === shown) return;
        const decorations = DecorationSet.create(
          view.state.doc,
          layout.breaks.flatMap((b) => [
            Decoration.widget(b.pos, () => spacer(b.height, b.kind, b.collapsed, b.cols), {
              side: -2,
              // Sans la position : un espace qui a seulement suivi le texte
              // garde le même élément à l'écran (pas besoin de le redessiner).
              key: `page-${b.kind}-${Math.round(b.height)}-${Math.round(b.collapsed)}-${b.cols ?? ""}`,
              page: { height: b.height, kind: b.kind, collapsed: b.collapsed, cols: b.cols, header: b.header },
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
      });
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
          const onLoad = () => relayout(view);
          view.dom.addEventListener("load", onLoad, true);
          // De même pour les polices (Lexend, polices importées) : le texte
          // change de largeur une fois la police arrivée.
          document.fonts?.addEventListener("loadingdone", onLoad);
          return {
            update: (v, prev) => {
              if (placing || onlyCursorMoved(v.state, prev)) return;
              relayout(v);
            },
            destroy: () => {
              view.dom.removeEventListener("load", onLoad, true);
              document.fonts?.removeEventListener("loadingdone", onLoad);
            },
          };
        },
      }),
    ];
  },
});

/** Force un nouveau calcul (après un changement de format de page). */
export function refreshPagination(view: EditorView) {
  view.dispatch(
    view.state.tr.setMeta(key, { decorations: DecorationSet.empty, breaks: "" }).setMeta("addToHistory", false),
  );
}
