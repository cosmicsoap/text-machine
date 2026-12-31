// Point d'entrée de l'interface : crée l'éditeur TipTap et relie les éléments
// de index.html aux modules et aux commandes Rust (fichiers, comptage, export).
//
// Sections (« // --- Titre --- »), dans l'ordre :
//
// (début)                        préférences, création de l'éditeur
// Onglets                        liaison entre TabTree (tabs.ts) et l'éditeur
// Panneau de gauche              liste des onglets et plan du document
// Feuille de styles              styles intégrés et styles créés
// Majuscules / minuscules        changement de casse
// Rechercher / remplacer         barre de recherche (⌘F)
// Pages, …, zoom                 feuilles à l'écran, mode sans pagination
// Images                         insertion depuis un fichier
// Nombre de mots …               compteur (calculé par Rust)
// Objectifs d'écriture           par onglet et par jour, sessions (goals.ts)
// Statistiques d'écriture        séries, temps, graphiques (stats.ts)
// Dossier wiki                   pages Markdown d'un dossier (wiki.ts)
// Fichiers                       ouverture, enregistrement, brouillons
// Impression, PDF, export        impression et autres formats
// Guide intégré                  Aide > Guide de Typing Machine
// À propos                       version, licences
// Barre de menus                 contenu des menus
// Correcteur orthographique      correcteur du système
// Barre d'outils                 boutons, police, couleurs, liens, mise en page
// Commentaires …                 commentaires, mode sans distraction
// Notes de bas de page
// Notes de travail               notes exclues des exports
// Petite fenêtre « nom »         saisie d'un texte court
// Mode suggestion                accepter, refuser les modifications
// Versions et comparaison        Fichier > Versions
// Démarrage                      initialisation de l'application
//
// Architecture générale : LIRE-LE-CODE.md.

import { Editor, createDocument, type JSONContent } from "@tiptap/core";
import FileHandler from "@tiptap/extension-file-handler";
import { EditorState, TextSelection } from "@tiptap/pm/state";
import {
  DEFAULT_PAGE_SETUP,
  Pagination,
  SCREEN_GAP_PX,
  mmToPx,
  clampSide,
  pageSizeMm,
  pageSizePx,
  refreshPagination,
  flushPagination,
  type PageSetup,
} from "./extensions/pagination";
import { Search, getSearchState } from "./extensions/search";
import { documentExtensions } from "./schema";
import { Places } from "./places";
import { cutOrCopy, paste } from "./clipboard";
import { openShortcuts } from "./shortcuts";
import { collectNotes } from "./extensions/footnote";
import { refreshTocs } from "./extensions/toc";
import { isBoardDoc } from "./extensions/postits";
import { QUOTE_STYLES, Typography, defaultQuotes, type QuoteStyle } from "./extensions/typography";
import { Suggestions, changeAt, listChanges } from "./extensions/suggestions";
import { NotesView } from "./notes";
import { CommentsView } from "./comments";
import { CommentFocus } from "./extensions/comments";
import { listNotes, noteAtCursor } from "./extensions/annotations";
import { FocusParagraph } from "./extensions/focus-paragraph";
import { clearAllFormatting, clearSelectionFormatting } from "./extensions/clear-format";
import { FocusMode, toggleFullscreen, isFullscreen } from "./focus";
import { CompareView } from "./compare";
import { choiceLabel, facesOf, initFonts, onFontsChange, openFontPicker, type FontChoice } from "./fonts";
import { Templates } from "./templates";
import { DocBar, docKey, docLabels, newDoc, type OpenDoc } from "./documents";
import { MAX_TAB_LEVEL, TabTree, tabsToData, type TabData, type TabNode } from "./tabs";
import { WritingLog, percent } from "./goals";
import { PlanView } from "./plan";
import { Wiki, searchPages } from "./wiki";
import { WikiLink } from "./extensions/wiki-link";
import {
  DEFAULT_STYLES,
  STYLE_MENU_GROUPS,
  isBuiltinCustom,
  STYLE_LEVEL,
  customId,
  customRef,
  cssFamily,
  findCustom,
  fontOf,
  OLD_DEFAULT_FONT,
  DEFAULT_FONT,
  getStyle,
  newStyleId,
  styleName,
  normalizeStyles,
  previewCss,
  styleOfLevel,
  stylesToCss,
  weightOf,
  WEIGHT_NAMES,
  type CustomStyle,
  type ParagraphStyle,
  type StyleKey,
  type StyleRef,
  type StyleSheet,
} from "./stylesheet";
import { ICONS } from "./icons";
import { SEP, closeMenus, isMenuOpen, popup, setupMenubar, type MenuItem } from "./menus";
import { DEPOT, SIGNATURE, SITE } from "./site";
import { ReportDialog } from "./report";
import { tableSizeMenu } from "./table-size";
import { SettingsView } from "./settings";
import { SpecialChars } from "./special-chars";
import { checkForUpdates } from "./updates";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { ask, message, open, save } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { isLinux, isMac, localizeShortcutTitles, shortcutLabel } from "./platform";
import { MarginsView } from "./headers";
import { setupToolbarOverflow } from "./toolbar-overflow";
import { Dictation, DICTATION_SHORTCUT } from "./dictation";
import { Grammar, grammarExtension } from "./grammar";
import { FindAll } from "./find-all";
import { Backups } from "./backups";
import { Uninstall } from "./uninstall";
import { StatsView } from "./stats";
import { initSounds, soundsEnabled, setSoundsEnabled, soundsBell, setSoundsBell, soundsVolume, setSoundsVolume, VOLUME_LEVELS } from "./sounds";
import { Links, normalizeTyped, anchorHref, relativePath, linkKind, baseName } from "./links";
import { LinkCheck, CHIP_COLORS, chipColor, chipInk } from "./extensions/link";
import { initTheme, setTheme, themeChoice, keepPageLight, setKeepPageLight, THEME_LABELS } from "./theme";

import {
  LANG,
  LANGUAGES,
  LOCALE,
  languageChoice,
  num,
  setLanguageChoice,
  systemLanguage,
  t,
  tIn,
  tMessage,
  tp,
  translateStatic,
} from "./i18n";

// Thème appliqué avant la création de l'éditeur, pour éviter un flash.
initTheme();
initSounds();

/** Formats ouverts et enregistrés directement. */
const OPEN_FILTERS = [
  { name: t("Documents"), extensions: ["docx", "odt", "md", "markdown", "txt", "tmd"] },
];
const SAVE_FILTERS = [
  { name: t("Document Word"), extensions: ["docx"] },
  { name: t("Document LibreOffice"), extensions: ["odt"] },
  { name: t("Markdown"), extensions: ["md"] },
  { name: t("Texte brut"), extensions: ["txt"] },
];

/**
 * Ajoute l'extension si elle manque : la fenêtre « Enregistrer » de Windows
 * peut renvoyer un nom sans extension.
 */
function withExtension(path: string, ext: string, known: string[] = [ext]): string {
  const current = path.match(/\.([^.\\/]+)$/)?.[1]?.toLowerCase();
  return current && known.includes(current) ? path : `${path}.${ext}`;
}

/**
 * Raccourci de querySelector, pour les éléments toujours présents dans
 * index.html.
 */
const $ = <T extends HTMLElement>(sel: string) => document.querySelector<T>(sel)!;

/** Préférences de l'interface (localStorage). */
const prefs = {
  get(key: string, fallback: string) {
    try {
      return localStorage.getItem(`tm.${key}`) ?? fallback;
    } catch {
      return fallback;
    }
  },
  set(key: string, value: string) {
    try {
      localStorage.setItem(`tm.${key}`, value);
    } catch {
      /* non bloquant */
    }
  },
};

/**
 * Fenêtre courante. La première s'appelle « main » ; voir
 * src-tauri/src/fenetres.rs.
 */
const appWindow = getCurrentWebviewWindow();
const isMainWindow = appWindow.label === "main";
/** Écoute un événement adressé à cette fenêtre ou à toutes. */
const onMessage = <T>(name: string, handle: (payload: T) => unknown) =>
  void appWindow.listen<T>(name, (e) => void handle(e.payload)).catch(() => {});

/** Documents ouverts, un onglet chacun (documents.ts). */
const docs: OpenDoc[] = [newDoc()];
/** Document affiché. */
let currentDoc: OpenDoc = docs[0];
/** Son fichier (`null` : sans nom, ou guide). */
let currentPath: string | null = null;
/** Dossier wiki ouvert dans le panneau (voir « Dossier wiki »). */
let wiki: Wiki | null = null;

/**
 * Dossier par défaut d'« Enregistrer sous », des exports et d'« Ouvrir »
 * (vide : choix du système).
 */
const saveFolder = () => prefs.get("saveFolder", "");

/**
 * Chemin proposé pour un nouveau fichier, dans le dossier par défaut s'il
 * existe.
 */
function inSaveFolder(name: string) {
  const dir = saveFolder();
  if (!dir) return name;
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return `${dir.replace(/[\\/]+$/, "")}${sep}${name}`;
}
let pageSetup: PageSetup = structuredClone(DEFAULT_PAGE_SETUP);
let styles: StyleSheet = structuredClone(DEFAULT_STYLES);
/** Styles des nouveaux documents (« Enregistrer comme styles par défaut »). */
let defaultStyles: StyleSheet | null = null;
/** Vrai pendant un export PDF ou une impression d'un document sans pagination. */
let forcePaged = false;
/** Vrai pendant un export PDF : l'éditeur affiche un document temporaire. */
let busy = false;

// Traduction des textes de index.html (i18n.ts).
translateStatic();

// Insère l'icône de chaque élément `data-icon`.
for (const el of document.querySelectorAll<HTMLElement>("[data-icon]")) {
  el.insertAdjacentHTML("afterbegin", ICONS[el.dataset.icon!] ?? "");
}

/** Mode suggestion : les modifications sont proposées au lieu d'être appliquées. */
let suggesting = false;
/** Typographie automatique (Outils > Guillemets et tirets automatiques). */
let typographyOn = prefs.get("typography", "1") === "1";
const savedQuotes = prefs.get("quotes", "");
let quoteStyle: QuoteStyle = savedQuotes in QUOTE_STYLES ? (savedQuotes as QuoteStyle) : defaultQuotes(LANG);
/** Auteur des suggestions. */
let authorName = prefs.get("author", t("Moi"));
/** Niveau de révision des nouvelles suggestions (couleur). */
let revisionLevel = Number(prefs.get("revisionLevel", "1")) || 1;
let notesView: NotesView | null = null;
let dictation: Dictation | null = null;
let grammar: Grammar | null = null;
let marginsView: MarginsView | null = null;
let compare: CompareView | null = null;
let commentsView: CommentsView | null = null;
let focusMode: FocusMode | null = null;
let links: Links | null = null;

/** Numéro de page d'une position (tables des matières) ; null sans pagination. */
function pageOf(ed: Editor, pos: number): number | null {
  if (isPageless()) return null;
  const dom = ed.view.nodeDOM(pos) as HTMLElement | null;
  if (!dom?.getBoundingClientRect) return null;
  const { width, height } = pageSizePx(pageSetup);
  const paperRect = paper.getBoundingClientRect();
  const scale = paperRect.width > 0 ? paperRect.width / width : 1;
  const top = (dom.getBoundingClientRect().top - paperRect.top) / scale;
  return Math.max(0, Math.floor(top / (height + SCREEN_GAP_PX))) + (pageSetup.firstPageNumber ?? 1);
}

// Éditeur TipTap.
// - onUpdate : le texte a changé (enregistrement, comptage) ;
// - onSelectionUpdate : la sélection a changé (état des boutons) ;
// - onTransaction : tout changement d'état.
const editor = new Editor({
  element: $("#editor"),
  extensions: [
    ...documentExtensions({ pageOf }),
    Suggestions.configure({ isOn: () => suggesting, author: () => authorName, level: () => revisionLevel }),
    CommentFocus,
    // Guillemets, apostrophes et tirets pendant la frappe.
    Typography.configure({ isOn: () => typographyOn, quotes: () => quoteStyle }),
    LinkCheck.configure({ isBroken: (href) => links?.isBroken(href) ?? false }),
    FocusParagraph.configure({ isOn: () => !!focusMode?.on && focusMode.paragraph }),
    // Correcteur Grammalecte, s'il est installé (grammar.ts).
    grammarExtension(() => grammar),
    // « [[ » dans une page du wiki : lien vers une autre page (wiki.ts).
    WikiLink.configure({
      search: (query) => {
        if (!wiki?.folder || !wiki.contains(currentPath)) return null;
        return searchPages(wiki.pages, query)
          .filter((p) => p.path !== currentPath)
          .map((p) => ({ title: p.title, detail: p.relative, href: relativePath(p.path, currentPath) }));
      },
    }),
    Search,
    Pagination.configure({
      getSetup: () =>
        forcePaged
          ? { ...pageSetup, pageless: false }
          : focusMode?.on || boardActive()
            ? { ...pageSetup, pageless: true }
            : pageSetup,
      onLayout: (pages, notePages) => {
        drawSheets(pages);
        commentsView?.schedule();
        notesView?.setPages(notePages);
      },
      // Les numéros de page dépendent de l'affichage : mise à jour après la
      // pagination.
      onPlaced: refreshTocs,
      noteHeight: (content, index) => notesView?.height(content, index) ?? 0,
    }),
    // Images collées ou déposées dans la page.
    FileHandler.configure({
      allowedMimeTypes: ["image/png", "image/jpeg", "image/gif", "image/webp", "image/svg+xml"],
      onPaste: (ed, files) => files.forEach((f) => insertImageFile(f, ed.state.selection.from)),
      onDrop: (_ed, files, pos) => files.forEach((f) => insertImageFile(f, pos)),
    }),
  ],
  content:
    t("<h1>Bienvenue dans Typing Machine</h1><p>Commencez à écrire ici. Les onglets du document sont dans le panneau de gauche.</p>"),
  // Correcteur orthographique du système.
  editorProps: { attributes: { spellcheck: "true", lang: LANG } },
  onUpdate: () => {
    if (busy) return;
    markDirty();
    scheduleCounts();
    schedulePanel();
    compare?.schedule();
  },
  onSelectionUpdate: () => {
    refreshToolbar();
    scheduleCounts();
  },
  onTransaction: () => {
    refreshToolbar();
    refreshChangeBubble();
    links?.refreshBubble();
    void grammar?.refreshBubble();
    focusMode?.update();
  },
  onBlur: () =>
    window.setTimeout(() => {
      refreshChangeBubble();
      links?.refreshBubble();
      grammar?.hideBubble();
    }, 0),
  onFocus: () => {
    refreshChangeBubble();
    links?.refreshBubble();
  },
});

/** Commence une chaîne de commandes TipTap en rendant le focus au texte. */
const chain = () => editor.chain().focus();

// --- Onglets -------------------------------------------------------------------

const tabs = new TabTree(
  editor,
  () => {
    // Changement d'onglet. Différé : au démarrage, la suite du module n'est pas
    // encore initialisée.
    queueMicrotask(applyBoardMode);
    closeFind();
    refreshToolbar();
    renderPanel();
    updateCounts();
    $("#desk").scrollTop = 0;
    compare?.showTab();
    commentsView?.schedule();
    links?.recheck();
  },
  () => {
    markDirty();
    goalWords.clear();
    renderPanel();
    // Un onglet renommé peut changer l'état des liens qui le visent.
    links?.recheck();
  },
  () => {
    markDirty();
    links?.recheck();
    renderWordBox();
  },
);

/** Onglet, curseur et défilement de chaque document (places.ts). */
const places = new Places({
  editor,
  tabs,
  desk: $("#desk"),
  current: () => (guide || busy || loading || compare?.isOpen ? null : (docKey(currentDoc) ?? "")),
});

// Liens : bulle, ⌘ + clic, bouton « Retour » (links.ts).
links = new Links({
  editor,
  tabs,
  currentPath: () => currentPath,
  currentDoc: () => currentDoc.id,
  openDocument: (path) => openPath(path, true),
  returnTo: async (id, path) => {
    const doc = docs.find((d) => d.id === id);
    if (doc) return showDoc(doc);
    return path ? openPath(path, true) : false;
  },
  editLink: () => openLinkDialog(),
  isBusy: () => busy,
  createPage: async (path, title) => {
    const name = path.split(/[\\/]/).pop();
    if (!(await confirmDialog(t("La page « {0} » n'existe pas encore. La créer ?", name), t("Créer la page")))) return false;
    try {
      await invoke("create_wiki_page_at", { path, title });
      wiki?.scheduleRefresh();
      return true;
    } catch (e) {
      alert(tMessage(e));
      return false;
    }
  },
});
// --- Panneau de gauche : onglets et plan ------------------------------------------

const sidePanel = $<HTMLElement>("#side-panel");
const panelShow = $<HTMLButtonElement>("#panel-show");
const tabTree = $<HTMLUListElement>("#tab-tree");
const tabsView = $<HTMLElement>("#tabs-view");
const planRoot = $<HTMLElement>("#plan-view");
const panelViews = $<HTMLElement>("#panel-views");
const planView = new PlanView({
  root: planRoot,
  tabs,
  count: (doc) => stats(doc),
  remove: (node) => void deleteTab(node),
  // Immédiat : `commands.focus()` attend l'image suivante, et les premières
  // lettres tapées iraient encore dans la fiche.
  focusText: () => editor.view.focus(),
  getPref: (key, fallback) => prefs.get(key, fallback),
  setPref: (key, value) => prefs.set(key, value),
});
let panelTimer: number | undefined;

function schedulePanel() {
  window.clearTimeout(panelTimer);
  // Les fiches du plan suivent le comptage des mots (updateCounts).
  if (planShown()) return;
  panelTimer = window.setTimeout(renderPanel, 250);
}

/** Panneau masqué automatiquement dans une fenêtre étroite (voir fitPanel). */
let panelAutoHidden = false;

function setPanelVisible(visible: boolean) {
  panelAutoHidden = false;
  sidePanel.hidden = !visible;
  panelShow.hidden = visible;
  prefs.set("panel", visible ? "1" : "0");
  renderPanel();
}

/** Vue « Plan » (plan.ts) à la place de la liste des onglets. */
const planShown = () => !guide && prefs.get("panelView", "tabs") === "plan";

function applyPanelView() {
  const plan = planShown();
  tabsView.hidden = plan;
  planRoot.hidden = !plan;
  panelViews.hidden = guide;
  sidePanel.classList.toggle("plan", plan);
  document.body.classList.toggle("plan-shown", plan && !sidePanel.hidden);
  for (const button of panelViews.querySelectorAll("button")) {
    button.setAttribute("aria-pressed", String((button.dataset.view === "plan") === plan));
  }
}

function setPanelView(view: "tabs" | "plan") {
  prefs.set("panelView", view);
  if (sidePanel.hidden) setPanelVisible(true);
  else renderPanel();
  renderWordBox();
}

panelViews.addEventListener("click", (e) => {
  const view = (e.target as HTMLElement).closest<HTMLElement>("[data-view]")?.dataset.view;
  if (view) setPanelView(view as "tabs" | "plan");
});

/** Titres de l'onglet ouvert, affichés sous lui. */
function outlineItems(): HTMLLIElement[] {
  const items: HTMLLIElement[] = [];
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name !== "heading") return true;
    const li = document.createElement("li");
    li.className = `outline-item level-${node.attrs.level}`;
    li.textContent = node.textContent || "(titre vide)";
    li.title = li.textContent;
    li.addEventListener("click", () => {
      editor.chain().focus().setTextSelection(pos + 1).run();
      (editor.view.nodeDOM(pos) as HTMLElement | null)?.scrollIntoView({ block: "start", behavior: "smooth" });
    });
    items.push(li);
    return false;
  });
  return items;
}

/** Onglet en cours de déplacement. */
let draggedTab: string | null = null;

function clearDropMarks() {
  for (const el of tabTree.querySelectorAll(".drop-before, .drop-after, .drop-inside")) {
    el.classList.remove("drop-before", "drop-after", "drop-inside");
  }
}

function tabRow(node: TabNode, depth: number): HTMLLIElement {
  const li = document.createElement("li");
  li.setAttribute("role", "treeitem");
  const row = document.createElement("div");
  row.className = "tab-row";
  row.classList.toggle("active", node.id === tabs.activeId);
  row.style.paddingLeft = `${8 + depth * 16}px`;
  // Retrait de l'indicateur de dépôt, au niveau de l'onglet.
  row.style.setProperty("--indent", `${8 + depth * 16}px`);
  row.title = node.title;

  const caret = document.createElement("button");
  caret.className = "caret";
  caret.type = "button";
  caret.innerHTML = ICONS.caret;
  caret.classList.toggle("open", node.expanded);
  caret.style.visibility = node.children.length ? "visible" : "hidden";
  caret.title = node.expanded ? t("Masquer les sous-onglets") : t("Afficher les sous-onglets");
  caret.addEventListener("click", (e) => {
    e.stopPropagation();
    node.expanded = !node.expanded;
    renderPanel();
  });

  const icon = document.createElement("span");
  icon.className = "tab-icon";
  icon.innerHTML = tabs.isBoard(node) ? ICONS.postit : ICONS.tab;
  const title = document.createElement("span");
  title.className = "tab-title";
  title.textContent = node.title;

  const more = document.createElement("button");
  more.className = "more";
  more.type = "button";
  more.title = t("Options de l'onglet");
  more.innerHTML = ICONS.more;
  more.addEventListener("click", (e) => {
    e.stopPropagation();
    popup(more, tabMenu(node, depth), { align: "left" });
  });

  row.append(caret, icon, title, more);
  if (node.goal > 0) row.insertBefore(tabGoalBar(node), more);
  row.addEventListener("click", () => {
    tabs.activate(node.id);
    editor.commands.focus();
  });
  row.addEventListener("dblclick", () => renameTab(node));

  // Glisser-déposer : haut de la ligne = avant, bas = après,
  // milieu = sous-onglet.
  row.draggable = true;
  row.addEventListener("dragstart", (e) => {
    draggedTab = node.id;
    e.dataTransfer?.setData("text/plain", node.title);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
    row.classList.add("dragging");
  });
  row.addEventListener("dragend", () => {
    draggedTab = null;
    row.classList.remove("dragging");
    clearDropMarks();
  });
  const zone = (e: DragEvent): "before" | "after" | "inside" | null => {
    if (!draggedTab) return null;
    const r = row.getBoundingClientRect();
    const y = (e.clientY - r.top) / r.height;
    const wanted = y < 0.3 ? "before" : y > 0.7 ? "after" : "inside";
    if (tabs.canMoveTo(draggedTab, node.id, wanted)) return wanted;
    // Profondeur maximale atteinte : dépôt avant ou après.
    const fallback = y < 0.5 ? "before" : "after";
    return tabs.canMoveTo(draggedTab, node.id, fallback) ? fallback : null;
  };
  row.addEventListener("dragover", (e) => {
    const where = zone(e);
    if (!where) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    clearDropMarks();
    row.classList.add(`drop-${where}`);
  });
  row.addEventListener("dragleave", () => row.classList.remove("drop-before", "drop-after", "drop-inside"));
  row.addEventListener("drop", (e) => {
    const where = zone(e);
    const id = draggedTab;
    clearDropMarks();
    if (!where || !id) return;
    e.preventDefault();
    e.stopPropagation();
    if (tabs.moveTo(id, node.id, where)) setSaveStatus(t("Onglet déplacé : l'ordre du document suit celui du panneau"));
  });
  row.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    popup(more, tabMenu(node, depth));
  });
  li.append(row);

  if (node.id === tabs.activeId && !tabs.isBoard(node)) {
    const outline = document.createElement("ul");
    outline.className = "outline";
    outline.style.paddingLeft = `${30 + depth * 16}px`;
    const items = outlineItems();
    if (items.length) outline.append(...items);
    else {
      const empty = document.createElement("li");
      empty.className = "outline-empty";
      empty.textContent = t("Les titres ajoutés au document s'afficheront ici.");
      outline.append(empty);
    }
    li.append(outline);
  }
  if (node.children.length && node.expanded) {
    const sub = document.createElement("ul");
    sub.setAttribute("role", "group");
    sub.append(...node.children.map((c) => tabRow(c, depth + 1)));
    li.append(sub);
  }
  return li;
}

/** Nouvel onglet Post-it, avec le curseur dans son premier post-it. */
function addPostitTab(options: { afterId?: string } = {}) {
  if (tabs.add({ ...options, postits: true })) editor.commands.focus("start");
}

function renderPanel() {
  applyPanelView();
  if (sidePanel.hidden) return;
  if (planShown()) return planView.render();
  tabTree.replaceChildren(...tabs.roots.map((n) => tabRow(n, 0)));
}

function tabMenu(node: TabNode, depth: number): MenuItem[] {
  const onlyOne = tabs.roots.length === 1 && tabs.roots[0] === node;
  return [
    { label: t("Renommer"), action: () => renameTab(node) },
    {
      label: t("Ajouter un sous-onglet"),
      disabled: depth >= MAX_TAB_LEVEL - 1,
      action: () => tabs.add({ parentId: node.id }),
    },
    { label: t("Ajouter un onglet Post-it"), action: () => addPostitTab({ afterId: node.id }) },
    { label: t("Dupliquer"), action: () => tabs.duplicate(node.id) },
    { label: node.goal ? t("Objectif : {0} mots…", node.goal.toLocaleString(LOCALE)) : t("Objectif de mots…"), action: () => openGoalsDialog(node) },
    SEP,
    { label: t("Monter"), action: () => tabs.move(node.id, -1) },
    { label: t("Descendre"), action: () => tabs.move(node.id, 1) },
    {
      label: t("Mettre en sous-onglet de l'onglet du dessus"),
      disabled: !tabs.canIndent(node.id),
      action: () => tabs.indent(node.id),
    },
    { label: t("Remonter d'un niveau"), disabled: depth === 0, action: () => tabs.outdent(node.id) },
    SEP,
    { label: t("Supprimer"), disabled: onlyOne, action: () => deleteTab(node) },
  ];
}

const renameDialog = $<HTMLDialogElement>("#rename-dialog");
const renameInput = $<HTMLInputElement>("#rename-input");
let renaming: TabNode | null = null;

function renameTab(node: TabNode) {
  renaming = node;
  renameInput.value = node.title;
  renameDialog.returnValue = "";
  renameDialog.showModal();
  renameInput.select();
}

renameDialog.addEventListener("close", () => {
  if (renameDialog.returnValue === "ok" && renaming) tabs.rename(renaming.id, renameInput.value);
  renaming = null;
  focusText();
});

async function deleteTab(node: TabNode) {
  const sub = node.children.length ? t(" et ses sous-onglets") : "";
  const ok = await confirmDialog(t("Supprimer l'onglet « {0} »{1} ? Son contenu sera perdu.", node.title, sub), t("Supprimer"));
  if (ok) tabs.remove(node.id);
}

async function confirmDialog(message: string, okLabel: string) {
  try {
    return await ask(message, { title: t("Typing Machine"), kind: "warning", okLabel, cancelLabel: t("Annuler") });
  } catch {
    return window.confirm(message);
  }
}

sidePanel.addEventListener("click", (event) => {
  const action = (event.target as HTMLElement).closest<HTMLElement>("[data-panel]")?.dataset.panel;
  if (action === "hide") setPanelVisible(false);
  else if (action === "add") {
    // « + » : onglet de texte ou onglet Post-it.
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-panel]")!;
    popup(button, [
      { label: t("Onglet de texte"), action: () => tabs.add() },
      { label: t("Onglet Post-it"), action: () => addPostitTab() },
    ]);
  }
});
panelShow.addEventListener("click", () => setPanelVisible(true));

// --- Feuille de styles -------------------------------------------------------------

const styleElement = document.head.appendChild(document.createElement("style"));

function setStyles(next: StyleSheet, dirty = true) {
  styles = normalizeStyles(next);
  styleElement.textContent = stylesToCss(styles) + "\n" + stylesToCss(styles, ":is(#compare-editor, #target-editor) .tiptap");
  // Les notes de bas de page utilisent la police du texte normal.
  document.documentElement.style.setProperty("--tm-font", getComputedStyle(editor.view.dom).fontFamily);
  notesView?.invalidate();
  renderStyleSelect();
  if (dirty) markDirty();
  refreshToolbar();
  // Les hauteurs changent : recalcul des pages.
  refreshPagination(editor.view);
}

/** Style du paragraphe sous le curseur. */
function currentStyleKey(): StyleRef {
  if (editor.isActive("codeBlock")) return "code";
  const level = [1, 2, 3, 4, 5, 6].find((l) => editor.isActive("heading", { level: l }));
  if (level) return styleOfLevel(level);
  const custom = editor.getAttributes("paragraph").customStyle;
  if (custom && styles.custom.some((c) => c.id === custom && c.kind === "paragraph")) return customRef(custom);
  return editor.isActive("blockquote") ? "quote" : "normal";
}

/** Style de caractère sous le curseur. */
function currentCharStyle(): string | null {
  return editor.getAttributes("charStyle").id ?? null;
}

function applyStyle(ref: StyleRef) {
  const custom = findCustom(styles, ref);
  if (custom?.kind === "character") {
    if (currentCharStyle() === custom.id) chain().unsetCharStyle().run();
    else chain().setCharStyle(custom.id).run();
    return;
  }
  if (custom) return void chain().setCustomParagraphStyle(custom.id).run();
  // Citation et code sont des types de blocs distincts : ils sont retirés avant
  // d'appliquer un autre style.
  if (ref === "code") return void chain().setCodeBlock().run();
  if (ref === "quote") {
    const c = chain().setParagraph().setCustomParagraphStyle(null);
    return void (editor.isActive("blockquote") ? c.run() : c.setBlockquote().run());
  }
  let c = chain();
  if (editor.isActive("blockquote")) c = c.lift("blockquote");
  const level = STYLE_LEVEL[ref as StyleKey];
  if (level === 0) c.setParagraph().setCustomParagraphStyle(null).run();
  else c.setHeading({ level: level as 1 | 2 | 3 | 4 | 5 | 6 }).run();
}

/** Remplace un style de la feuille (intégré ou créé par l'utilisateur). */
function withStyle(sheet: StyleSheet, ref: StyleRef, style: ParagraphStyle): StyleSheet {
  const id = customId(ref);
  if (!id) return { ...sheet, [ref]: style };
  return { ...sheet, custom: sheet.custom.map((c) => (c.id === id ? { ...c, style } : c)) };
}

/** Convertit la mise en forme sous le curseur en style. */
function styleFromSelection(base: ParagraphStyle, withBlock: boolean): ParagraphStyle {
  const style = { ...base };
  const text = editor.getAttributes("textStyle");
  const block = blockAttrs();
  if (text.fontFamily) style.fontFamily = String(text.fontFamily).replace(/["']/g, "");
  if (text.fontSize) style.fontSize = parseFloat(text.fontSize) || style.fontSize;
  if (text.color) style.color = text.color;
  if (editor.isActive("bold")) style.bold = true;
  if (text.fontWeight) style.fontWeight = Number(text.fontWeight) || null;
  else if (editor.isActive("bold")) style.fontWeight = 700;
  if (editor.isActive("italic")) style.italic = true;
  if (editor.isActive("underline")) style.underline = true;
  if (editor.isActive("strike")) style.strike = true;
  if (editor.isActive("superscript")) style.verticalAlign = "super";
  if (editor.isActive("subscript")) style.verticalAlign = "sub";
  const mark = editor.getAttributes("highlight");
  if (editor.isActive("highlight")) style.highlight = mark.color || "#fff3a3";
  if (withBlock && block.lineHeight) style.lineHeight = parseFloat(block.lineHeight) || style.lineHeight;
  if (withBlock && block.textAlign && block.textAlign !== "left") style.textAlign = block.textAlign;
  return style;
}

/**
 * « Mettre à jour le style selon la sélection » : le style reprend la mise en
 * forme du paragraphe courant, dont la mise en forme directe est ensuite
 * retirée.
 */
function updateStyleFromSelection() {
  const key = currentStyleKey();
  setStyles(withStyle(styles, key, styleFromSelection(getStyle(styles, key), true)));
  const { $from, from, to } = editor.state.selection;
  editor
    .chain()
    .focus()
    .setTextSelection({ from: $from.start(), to: $from.end() })
    .unsetFontFamily()
    .unsetFontSize()
    .setFontWeight(null)
    .unsetColor()
    .unsetBold()
    .unsetItalic()
    .unsetUnderline()
    .unsetStrike()
    .unsetHighlight()
    .unsetSuperscript()
    .unsetSubscript()
    .unsetTextAlign()
    .setBlockLineHeight(null)
    .setTextSelection({ from, to })
    .run();
  setSaveStatus(t("Style « {0} » mis à jour", styleName(styles, key)));
}

/** Crée un style à partir de la mise en forme sous le curseur. */
function createStyle(kind: CustomStyle["kind"], openDialog = true) {
  const n = styles.custom.filter((c) => c.kind === kind).length + 1;
  const base = getStyle(styles, currentStyleKey());
  const style: ParagraphStyle =
    kind === "paragraph"
      ? styleFromSelection({ ...base }, true)
      : { ...styleFromSelection({ ...DEFAULT_STYLES.normal, fontFamily: null, fontSize: currentFontSize() }, false) };
  if (kind === "character" && !editor.getAttributes("textStyle").fontFamily) style.fontFamily = null;
  const custom: CustomStyle = {
    id: newStyleId(),
    name: kind === "paragraph" ? t("Mon style {0}", n) : t("Style de caractère {0}", n),
    kind,
    style,
  };
  setStyles({ ...styles, custom: [...styles.custom, custom] });
  if (openDialog) {
    editingStyle = customRef(custom.id);
    renderStyleDialog();
    if (!stylesDialog.open) stylesDialog.showModal();
    styleField("name").select();
  }
  return custom;
}

async function deleteStyle(ref: StyleRef) {
  const custom = findCustom(styles, ref);
  if (!custom) return;
  const ok = await confirmDialog(
    t("Supprimer le style « {0} » ? Le texte de ce style reprendra le style « Texte normal ».", custom.name),
    t("Supprimer"),
  );
  if (!ok) return;
  setStyles({ ...styles, custom: styles.custom.filter((c) => c.id !== custom.id) });
  editingStyle = "normal";
  if (stylesDialog.open) renderStyleDialog();
}

// Fenêtre « Styles ».
const stylesDialog = $<HTMLDialogElement>("#styles-dialog");
const styleList = $<HTMLUListElement>("#style-list");
const styleForm = $<HTMLElement>("#style-form");
let editingStyle: StyleRef = "normal";
const styleField = (name: string) => styleForm.querySelector<HTMLInputElement & HTMLSelectElement>(`[name="${name}"]`)!;

const styleFont = $<HTMLButtonElement>("#style-font");
const styleFontName = $<HTMLElement>("#style-font-name");
const styleFontInherit = $<HTMLButtonElement>("#style-font-inherit");

/** Graisses disponibles pour une police. */
function weightOptions(select: HTMLSelectElement, font: string, current: number) {
  const weights = new Set(facesOf(font).map((f) => f.weight));
  if (weights.size < 2) [400, 700].forEach((w) => weights.add(w));
  weights.add(current);
  select.replaceChildren(
    ...[...weights].sort((a, b) => a - b).map((w) => new Option(`${WEIGHT_NAMES[w] ?? w} (${w})`, String(w))),
  );
  select.value = String(current);
}

function renderStyleDialog() {
  const item = (ref: StyleRef) => {
    const li = document.createElement("li");
    li.textContent = styleName(styles, ref);
    li.setAttribute("style", previewCss(styles, ref));
    li.dataset.ref = ref;
    li.classList.toggle("active", ref === editingStyle);
    li.addEventListener("click", () => {
      editingStyle = ref;
      renderStyleDialog();
    });
    return li;
  };
  const heading = (text: string) => {
    const li = document.createElement("li");
    li.className = "style-group";
    li.textContent = text;
    return li;
  };
  const paras = userParagraphStyles();
  const chars = styles.custom.filter((c) => c.kind === "character").map((c) => customRef(c.id));
  const rule = () => {
    const li = document.createElement("li");
    li.className = "style-rule";
    li.setAttribute("role", "separator");
    return li;
  };
  styleList.replaceChildren(
    heading(t("Styles de paragraphe")),
    ...STYLE_MENU_GROUPS.flatMap((group, i) => [...(i ? [rule()] : []), ...group.map(item)]),
    ...(paras.length ? [rule(), ...paras.map(item)] : []),
    ...(chars.length ? [heading(t("Styles de caractère")), ...chars.map(item)] : []),
  );
  const custom = findCustom(styles, editingStyle);
  const character = custom?.kind === "character";
  const s = getStyle(styles, editingStyle);
  $("#style-name-row").hidden = !custom;
  styleField("name").value = custom?.name ?? "";
  $("#style-paragraph").hidden = character;
  const builtin = !custom || isBuiltinCustom(custom.id);
  $("#style-delete").hidden = builtin;
  $("#style-reset").hidden = !builtin;
  // Police du style, ou héritée (texte normal ou paragraphe).
  const inherited = character ? t("Celle du paragraphe") : t("Comme le texte normal ({0})", fontOf(styles, "normal"));
  const font = editingStyle === "normal" ? fontOf(styles, "normal") : s.fontFamily;
  styleFontName.textContent = font ?? inherited;
  styleFont.style.fontFamily = font ? cssFamily(font) : "";
  styleFontInherit.hidden = editingStyle === "normal" || !s.fontFamily;
  styleFontInherit.textContent = character ? t("Garder celle du paragraphe") : t("Comme le texte normal");
  weightOptions(styleField("fontWeight"), font ?? fontOf(styles, "normal"), weightOf(s));
  styleField("fontSize").value = String(s.fontSize);
  styleField("color").value = s.color || "#000000";
  styleField("hasHighlight").checked = !!s.highlight;
  styleField("highlight").value = s.highlight || "#fff3a3";
  styleField("italic").checked = s.italic;
  styleField("underline").checked = !!s.underline;
  styleField("strike").checked = !!s.strike;
  styleField("smallCaps").checked = !!s.smallCaps;
  styleField("verticalAlign").value = s.verticalAlign ?? "";
  styleField("textTransform").value = s.textTransform ?? "";
  styleField("letterSpacing").value = s.letterSpacing ? String(s.letterSpacing) : "0";
  styleField("textAlign").value = s.textAlign && s.textAlign !== "left" ? s.textAlign : "";
  styleField("indentLeft").value = String(s.indentLeft ?? 0);
  styleField("indentRight").value = String(s.indentRight ?? 0);
  styleField("firstLineIndent").value = String(s.firstLineIndent ?? 0);
  const lh = styleField("lineHeight");
  if (![...lh.options].some((o) => Number(o.value) === s.lineHeight)) lh.append(new Option(String(s.lineHeight).replace(".", ","), String(s.lineHeight)));
  lh.value = [...lh.options].find((o) => Number(o.value) === s.lineHeight)!.value;
  styleField("spaceBefore").value = String(s.spaceBefore);
  styleField("spaceAfter").value = String(s.spaceAfter);
}

function readStyleForm(event: Event) {
  const num = (name: string, fallback: number, min: number, max: number) => {
    const v = parseFloat(styleField(name).value.replace(",", "."));
    return Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback;
  };
  const s = getStyle(styles, editingStyle);
  const color = styleField("color").value;
  const weight = Number(styleField("fontWeight").value) || weightOf(s);
  const target = (event.target as HTMLElement).getAttribute("name");
  // Choisir une couleur de surlignage active l'option.
  if (target === "highlight") styleField("hasHighlight").checked = true;
  const opt = (v: number) => (v ? v : null);
  let next = withStyle(styles, editingStyle, {
    ...s,
    fontSize: num("fontSize", s.fontSize, 6, 96),
    bold: weight >= 600,
    fontWeight: weight === 400 || weight === 700 ? null : weight,
    italic: styleField("italic").checked,
    color: color.toLowerCase() === "#000000" ? null : color,
    highlight: styleField("hasHighlight").checked ? styleField("highlight").value : null,
    underline: styleField("underline").checked,
    strike: styleField("strike").checked,
    smallCaps: styleField("smallCaps").checked,
    verticalAlign: (styleField("verticalAlign").value || null) as ParagraphStyle["verticalAlign"],
    textTransform: (styleField("textTransform").value || null) as ParagraphStyle["textTransform"],
    letterSpacing: opt(num("letterSpacing", 0, -5, 20)),
    textAlign: (styleField("textAlign").value || null) as ParagraphStyle["textAlign"],
    lineHeight: num("lineHeight", s.lineHeight, 0.8, 3),
    spaceBefore: num("spaceBefore", s.spaceBefore, 0, 96),
    spaceAfter: num("spaceAfter", s.spaceAfter, 0, 96),
    indentLeft: opt(num("indentLeft", 0, 0, 15)),
    indentRight: opt(num("indentRight", 0, 0, 15)),
    firstLineIndent: opt(num("firstLineIndent", 0, -10, 10)),
  });
  const id = customId(editingStyle);
  const name = styleField("name").value.trim();
  if (id && name && target === "name") {
    next = { ...next, custom: next.custom.map((c) => (c.id === id ? { ...c, name } : c)) };
  }
  setStyles(next);
  // Seule la liste est mise à jour, pour conserver le champ en cours de saisie.
  for (const li of styleList.querySelectorAll<HTMLElement>("li[data-ref]")) {
    const ref = li.dataset.ref as StyleRef;
    li.setAttribute("style", previewCss(styles, ref));
    li.textContent = styleName(styles, ref);
  }
}

styleForm.addEventListener("input", readStyleForm);

/** Applique la police et la graisse choisies à un style. */
function setStyleFont(choice: FontChoice | null) {
  const s = getStyle(styles, editingStyle);
  const style: ParagraphStyle = { ...s, fontFamily: choice?.family ?? null };
  if (choice?.weight) {
    style.fontWeight = choice.weight === 400 || choice.weight === 700 ? null : choice.weight;
    style.bold = choice.weight >= 600;
    style.italic = !!choice.italic;
  }
  setStyles(withStyle(styles, editingStyle, style));
  renderStyleDialog();
}

styleFont.addEventListener("click", () => {
  const s = getStyle(styles, editingStyle);
  const family = editingStyle === "normal" ? fontOf(styles, "normal") : (s.fontFamily ?? "");
  openFontPicker(styleFont, { family, weight: weightOf(s), italic: s.italic }, setStyleFont);
});
styleFontInherit.addEventListener("click", () => setStyleFont(null));
styleForm.addEventListener("change", readStyleForm);
$("#style-reset").addEventListener("click", () => {
  const origin = normalizeStyles(defaultStyles ?? DEFAULT_STYLES);
  const id = customId(editingStyle);
  if (id) {
    // Style fourni par défaut (Sous-titre…) : réglages et nom d'origine.
    const first = origin.custom.find((c) => c.id === id);
    if (first) setStyles({ ...styles, custom: styles.custom.map((c) => (c.id === id ? structuredClone(first) : c)) });
  } else {
    const key = editingStyle as StyleKey;
    setStyles({ ...styles, [key]: structuredClone(origin[key]) });
  }
  renderStyleDialog();
});
$("#style-delete").addEventListener("click", () => deleteStyle(editingStyle));
$("#style-new-para").addEventListener("click", () => createStyle("paragraph"));
$("#style-new-char").addEventListener("click", () => createStyle("character"));
$("#styles-save-default").addEventListener("click", saveDefaultStyles);

function openStylesDialog(ref?: StyleRef) {
  editingStyle = ref ?? currentStyleKey();
  renderStyleDialog();
  stylesDialog.showModal();
}
stylesDialog.addEventListener("close", focusText);

async function saveDefaultStyles() {
  try {
    await invoke("save_default_styles", { styles });
    defaultStyles = structuredClone(styles);
    setSaveStatus(t("Styles enregistrés pour les nouveaux documents"));
  } catch (e) {
    alert(tMessage(e));
  }
}

function useDefaultStyles() {
  setStyles(structuredClone(defaultStyles ?? DEFAULT_STYLES));
}

function styleMenu(): MenuItem[] {
  const current = currentStyleKey();
  const char = currentCharStyle();
  const chars = styles.custom.filter((c) => c.kind === "character");
  const groups = [...STYLE_MENU_GROUPS, userParagraphStyles()].filter((g) => g.length);
  const paras = groups.flatMap((g, i) => [...(i ? [null] : []), ...g]);
  return [
    ...paras.map((ref): MenuItem => ref === null ? SEP : ({
      label: styleName(styles, ref),
      checked: ref === current,
      submenu: [
        { label: t("Appliquer « {0} »", styleName(styles, ref)), action: () => applyStyle(ref) },
        {
          label: t("Mettre à jour « {0} » selon la sélection", styleName(styles, ref)),
          disabled: ref !== current,
          action: updateStyleFromSelection,
        },
        { label: t("Modifier…"), action: () => openStylesDialog(ref) },
      ],
    })),
    ...(chars.length
      ? [
          SEP,
          ...chars.map((c) => ({
            label: c.name,
            checked: c.id === char,
            action: () => applyStyle(customRef(c.id)),
          })),
        ]
      : []),
    SEP,
    { label: t("Nouveau style de paragraphe…"), action: () => createStyle("paragraph") },
    { label: t("Nouveau style de caractère…"), action: () => createStyle("character") },
    { label: t("Modifier les styles…"), action: () => openStylesDialog() },
    SEP,
    { label: t("Enregistrer comme styles par défaut"), action: saveDefaultStyles },
    { label: t("Utiliser les styles par défaut"), action: useDefaultStyles },
    {
      label: t("Revenir aux styles d'origine de Typing Machine"),
      action: () => setStyles(structuredClone(DEFAULT_STYLES)),
    },
  ];
}

/** Styles de paragraphe créés par l'utilisateur, hors styles fournis. */
function userParagraphStyles(): StyleRef[] {
  return styles.custom.filter((c) => c.kind === "paragraph" && !isBuiltinCustom(c.id)).map((c) => customRef(c.id));
}

/**
 * Menu « Style » de la barre d'outils : chaque style est affiché avec sa mise
 * en forme, par groupes séparés.
 */
function toolbarStyleMenu(): MenuItem[] {
  const current = blockButton.dataset.value as StyleRef | undefined;
  const entry = (ref: StyleRef): MenuItem => ({
    label: styleName(styles, ref),
    labelStyle: previewCss(styles, ref),
    checked: ref === current,
    action: () => {
      applyStyle(ref);
      refreshToolbar();
    },
  });
  const groups: StyleRef[][] = [
    ...STYLE_MENU_GROUPS,
    userParagraphStyles(),
    styles.custom.filter((c) => c.kind === "character").map((c) => customRef(c.id)),
  ].filter((g) => g.length);
  return [
    ...groups.flatMap((g, i) => [...(i ? [SEP] : []), ...g.map(entry)]),
    SEP,
    { label: t("Nouveau style de paragraphe…"), action: () => createStyle("paragraph") },
    { label: t("Nouveau style de caractère…"), action: () => createStyle("character") },
    { label: t("Modifier les styles…"), action: () => openStylesDialog() },
  ];
}

/** Nom du style courant, sur le bouton « Style ». */
function renderStyleSelect() {
  const ref = blockButton.dataset.value as StyleRef | undefined;
  blockButtonName.textContent = ref ? styleName(styles, ref) : t("Texte normal");
}

// --- Majuscules / minuscules ------------------------------------------------------

type CaseMode = "lower" | "upper" | "title";

function changeCase(mode: CaseMode) {
  const { from, to, empty } = editor.state.selection;
  if (empty) return;
  const { tr, doc, schema } = editor.state;
  const pieces: { from: number; to: number; text: string; marks: readonly any[] }[] = [];
  let previous = " ";
  doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isText) {
      if (node.isBlock) previous = " ";
      return true;
    }
    const start = Math.max(from, pos);
    const end = Math.min(to, pos + node.nodeSize);
    const text = node.text!.slice(start - pos, end - pos);
    let out = "";
    for (const ch of text) {
      if (mode === "lower") out += ch.toLocaleLowerCase(LOCALE);
      else if (mode === "upper") out += ch.toLocaleUpperCase(LOCALE);
      else out += /[\s\-'’(«"]/.test(previous) ? ch.toLocaleUpperCase(LOCALE) : ch.toLocaleLowerCase(LOCALE);
      previous = ch;
    }
    if (out !== text) pieces.push({ from: start, to: end, text: out, marks: node.marks });
    return false;
  });
  // De la fin vers le début, pour ne pas décaler les positions.
  for (const p of pieces.reverse()) {
    tr.replaceWith(p.from, p.to, schema.text(p.text, p.marks as any));
  }
  if (tr.docChanged) {
    // La sélection couvre le texte transformé.
    tr.setSelection(TextSelection.create(tr.doc, from, tr.mapping.map(to)));
    editor.view.dispatch(tr);
  }
  editor.commands.focus();
}

function insertDate() {
  const today = new Date().toLocaleDateString(LOCALE, { day: "numeric", month: "long", year: "numeric" });
  chain().insertContent(today).run();
}

// --- Rechercher / remplacer -------------------------------------------------

const findBar = $<HTMLElement>("#find-bar");
const findInput = $<HTMLInputElement>("#find-input");
const replaceInput = $<HTMLInputElement>("#replace-input");
const findCase = $<HTMLInputElement>("#find-case");
const findCount = $<HTMLElement>("#find-count");

function openFind() {
  findBar.hidden = false;
  const { from, to, empty } = editor.state.selection;
  if (!empty) findInput.value = editor.state.doc.textBetween(from, to, " ");
  findInput.focus();
  findInput.select();
  runSearch();
}

function closeFind() {
  if (findBar.hidden) return;
  findBar.hidden = true;
  findAll.hide();
  editor.chain().setSearch("").focus().run();
}

function runSearch() {
  editor.commands.setSearch(findInput.value, findCase.checked);
  refreshFindCount();
  findAll.run();
}

// Case « Tous les onglets » (find-all.ts).
const findAll = new FindAll(
  editor,
  tabs,
  () => ({ query: findInput.value, replacement: replaceInput.value, caseSensitive: findCase.checked }),
  (count, tabCount) => {
    if (count) markDirty();
    refreshFindCount();
    setSaveStatus(
      count
        ? tp(count, "{0} remplacement", "{0} remplacements", num(count)) +
            " " +
            tp(tabCount, "dans {0} onglet (⌘Z dans un onglet l'y annule)", "dans {0} onglets (⌘Z dans un onglet l'y annule)", num(tabCount))
        : t("Rien à remplacer"),
    );
  },
);

function refreshFindCount() {
  const s = getSearchState(editor.state);
  findCount.textContent = !s.query
    ? ""
    : s.matches.length
      ? t("{0} sur {1}", s.current + 1, s.matches.length)
      : t("Aucun résultat");
}

findInput.addEventListener("input", runSearch);
findCase.addEventListener("change", runSearch);
$<HTMLInputElement>("#find-all").addEventListener("change", runSearch);
replaceInput.addEventListener("input", () => findAll.run());
findBar.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closeFind();
  else if (event.key === "Enter" && event.target === findInput) {
    event.preventDefault();
    if (event.shiftKey) editor.commands.previousMatch();
    else editor.commands.nextMatch();
    refreshFindCount();
  }
});
findBar.addEventListener("click", (event) => {
  const action = (event.target as HTMLElement).closest("button")?.dataset.find;
  if (action === "next") editor.commands.nextMatch();
  else if (action === "prev") editor.commands.previousMatch();
  else if (action === "replace") editor.commands.replaceCurrent(replaceInput.value);
  else if (action === "replaceAll" && findAll.on) return findAll.replaceChosen();
  else if (action === "replaceAll") editor.commands.replaceAll(replaceInput.value);
  else if (action === "close") return closeFind();
  refreshFindCount();
  // Un remplacement dans l'onglet modifie aussi la liste globale.
  if (action === "replace" || action === "replaceAll") findAll.run();
});

// --- Pages, affichage sans pagination, zoom -------------------------------------

const paper = $<HTMLElement>("#paper");
const sheets = $<HTMLElement>("#sheets");
const desk = $<HTMLElement>("#desk");
const printStyle = document.head.appendChild(document.createElement("style"));
let zoom = Number(prefs.get("zoom", "1")) || 1;
let pageCount = 1;

// Le mode sans distraction est toujours sans pagination.
const isPageless = () => (pageSetup.pageless || !!focusMode?.on || boardActive()) && !forcePaged;

// Onglet Post-it : grille continue, sans pages.
function boardActive(): boolean {
  return isBoardDoc(editor.state.doc);
}

let boardShown = false;
function applyBoardMode() {
  const on = boardActive();
  if (on === boardShown) return;
  boardShown = on;
  document.body.classList.toggle("postit-tab", on);
  applyPageSetup();
  refreshPagination(editor.view);
}

// En-têtes et pieds de page, modifiables dans les marges.
marginsView = new MarginsView(paper, {
  setup: () => pageSetup,
  isPageless,
  onInput: (part, text) => {
    pageSetup = { ...pageSetup, [part]: text };
    markDirty();
  },
  onLeave: () => editor.commands.focus(),
});

/** Insertion > En-tête / Pied de page. */
function editMargin(part: "header" | "footer") {
  if (!isPageless() && marginsView?.focus(part, desk.getBoundingClientRect().top + desk.clientHeight / 2)) return;
  // Zone absente (sans pagination, page de titre seule) : ouvre la mise en
  // page.
  openPageDialog();
  requestAnimationFrame(() => field(part).focus());
}

/** Applique le format de page : dimensions et marges. */
function applyPageSetup() {
  const { width, height } = pageSizePx(pageSetup);
  const m = pageSetup.margins;
  paper.style.setProperty("--page-w", `${width}px`);
  paper.style.setProperty("--page-h", `${height}px`);
  paper.style.setProperty("--page-gap", `${SCREEN_GAP_PX}px`);
  // Taille du papier à l'impression.
  printStyle.textContent = `@page { size: ${width}px ${height}px; margin: 0; }`;
  paper.style.setProperty("--m-top", `${mmToPx(m.top)}px`);
  paper.style.setProperty("--m-bottom", `${mmToPx(m.bottom)}px`);
  paper.style.setProperty("--m-left", `${mmToPx(m.left)}px`);
  paper.style.setProperty("--m-right", `${mmToPx(m.right)}px`);
  paper.classList.toggle("pageless", isPageless());
  lastPages = -1;
  compare?.copyPage();
}

let lastPages = -1;
/** Dessine une feuille numérotée par page. */
function drawSheets(pages: number) {
  const key = isPageless() ? 0 : pages;
  if (key === lastPages) return;
  lastPages = key;
  pageCount = pages;
  paper.style.setProperty("--pages", String(pages));
  sheets.replaceChildren(
    ...Array.from({ length: pages }, (_, i) => {
      const sheet = document.createElement("div");
      sheet.className = "sheet";
      sheet.style.top = `calc(${i} * (var(--page-h) + var(--page-gap)))`;
      return sheet;
    }),
  );
  marginsView?.render(pages);
  renderWordBox();
}

function setPageSetup(setup: PageSetup, dirty = true) {
  pageSetup = { ...structuredClone(DEFAULT_PAGE_SETUP), ...setup };
  if (dirty) markDirty();
  applyPageSetup();
  refreshPagination(editor.view);
}

function setPageless(pageless: boolean) {
  if (pageless === pageSetup.pageless) return;
  setPageSetup({ ...pageSetup, pageless });
}

/** Attend la fin de la mise en page et de la pagination. */
const waitForLayout = () =>
  new Promise<void>((resolve) => {
    let n = 0;
    const tick = () => (++n >= 4 ? setTimeout(resolve, 60) : requestAnimationFrame(tick));
    requestAnimationFrame(tick);
  });

/** Active le mode page pendant un export ou une impression. */
async function withPages<T>(run: () => Promise<T>): Promise<T> {
  if (!pageSetup.pageless) return run();
  forcePaged = true;
  applyPageSetup();
  refreshPagination(editor.view);
  await waitForLayout();
  try {
    return await run();
  } finally {
    leavePages();
  }
}

function leavePages() {
  if (!forcePaged) return;
  forcePaged = false;
  applyPageSetup();
  refreshPagination(editor.view);
}

/**
 * En comparaison, le zoom est réduit si nécessaire pour afficher les deux
 * pages.
 */
function shownZoom() {
  if (compare?.isOpen) {
    const available = (desk.clientWidth - 32) / pageSizePx(pageSetup).width;
    return Math.max(0.3, Math.min(zoom, Math.floor(available * 20) / 20));
  }
  // Avec des commentaires, le zoom est conservé : le bureau défile
  // horizontalement si la fenêtre est trop étroite.
  return zoom;
}

function setZoom(value: number) {
  zoom = Math.min(3, Math.max(0.3, value));
  paper.style.setProperty("zoom", String(shownZoom()));
  compare?.copyPage();
  prefs.set("zoom", String(zoom));
  const select = $<HTMLSelectElement>("#zoom");
  if (![...select.options].some((o) => Number(o.value) === zoom)) {
    select.append(new Option(`${Math.round(zoom * 100)} %`, String(zoom)));
  }
  select.value = [...select.options].find((o) => Number(o.value) === zoom)!.value;
  refreshPagination(editor.view);
}

const ZOOM_STEPS = [0.5, 0.75, 0.9, 1, 1.25, 1.5, 2];

/**
 * ⌘+ et ⌘- : cran suivant ou précédent ; ⌘0 : 100 %. La position dans le texte
 * est conservée.
 */
function stepZoom(direction: 1 | -1 | 0) {
  const next =
    direction === 0
      ? 1
      : direction > 0
        ? ZOOM_STEPS.find((z) => z > zoom)
        : [...ZOOM_STEPS].reverse().find((z) => z < zoom);
  if (!next || next === zoom) return;
  const before = shownZoom();
  const top = desk.scrollTop;
  setZoom(next);
  desk.scrollTop = (top * shownZoom()) / before;
}

$<HTMLSelectElement>("#zoom").addEventListener("change", (e) => {
  setZoom(Number((e.target as HTMLSelectElement).value));
  editor.commands.focus();
});

// --- Images ----------------------------------------------------------------

// Hors de la page, un fichier déposé est ignoré : le moteur web l'ouvrirait à
// la place de l'application.
for (const type of ["dragover", "drop"] as const) {
  window.addEventListener(type, (event) => {
    if (!(event.target as HTMLElement).closest?.(".tiptap")) event.preventDefault();
  });
}

/** Images stockées dans le document (`data:` en base64). */
function insertImageFile(file: File, pos?: number) {
  const reader = new FileReader();
  reader.onload = () => {
    const image = { type: "image", attrs: { src: String(reader.result), alt: file.name } };
    const c = editor.chain().focus();
    if (pos === undefined) c.insertContent(image).run();
    else c.insertContentAt(pos, image).run();
  };
  reader.readAsDataURL(file);
}

// --- Nombre de mots et de signes ------------------------------------------------

interface TextStats {
  words: number;
  characters: number;
  charactersNoSpaces: number;
}

const wordBox = $<HTMLButtonElement>("#word-box");
let showWordBox = prefs.get("wordBox", "0") === "1";
let tabStats: TextStats = { words: 0, characters: 0, charactersNoSpaces: 0 };
let selectionStats: TextStats | null = null;
let countTimer: number | undefined;
/**
 * Document correspondant à `tabStats` : évite un nouveau comptage quand seule
 * la sélection change.
 */
let countedDoc: typeof editor.state.doc | null = null;

const stats = (doc: JSONContent) =>
  invoke<TextStats>("text_stats", { doc }).catch(() => ({ words: 0, characters: 0, charactersNoSpaces: 0 }));

function selectionDoc(): JSONContent | null {
  const { from, to, empty } = editor.state.selection;
  if (empty) return null;
  return editor.state.doc.cut(from, to).toJSON();
}

/** Contenu de tous les onglets, pour compter le document entier. */
function allTabsDoc(): JSONContent {
  return {
    type: "doc",
    content: tabs.flat().flatMap(({ node }) => tabs.documentOf(node).content ?? []),
  };
}

function scheduleCounts() {
  window.clearTimeout(countTimer);
  countTimer = window.setTimeout(updateCounts, 300);
}

async function updateCounts() {
  if (busy) return;
  const sel = selectionDoc();
  // Document compté, pour l'historique d'écriture.
  const counted = currentDoc;
  const key = `${docKey(counted) ?? ""}#${tabs.activeId}`;
  const tabId = tabs.activeId;
  const counting = !guide && !loading;
  const doc = editor.state.doc;
  const sameText = doc === countedDoc;
  [tabStats, selectionStats] = await Promise.all([
    sameText ? tabStats : stats(doc.toJSON()),
    sel ? stats(sel) : null,
  ]);
  // Un autre document a été affiché pendant le calcul : résultat ignoré.
  if (counted !== currentDoc) return;
  countedDoc = doc;
  goalWords.set(tabId, tabStats.words);
  planView.refresh();
  if (counting) noteWriting(key, tabStats.words);
  renderWordBox();
}

/** « 12 mots », « 1 signe », « 3 pages », dans la langue de l'interface. */
const plural = (n: number, word: "mot" | "signe" | "page") =>
  word === "mot"
    ? tp(n, "{0} mot", "{0} mots", num(n))
    : word === "signe"
      ? tp(n, "{0} signe", "{0} signes", num(n))
      : tp(n, "{0} page", "{0} pages", num(n));

function renderWordBox() {
  // Le plan affiche déjà l'objectif de l'onglet.
  const tabGoal = planView.visible ? 0 : (tabs.find(tabs.activeId)?.node.goal ?? 0);
  const dayGoal = guide ? 0 : writingLog.dailyGoal;
  // Un objectif affiche le compteur même s'il est masqué.
  wordBox.hidden = !showWordBox && !tabGoal && !dayGoal;
  if (wordBox.hidden) return;
  const s = selectionStats ?? tabStats;
  const parts: string[] = [];
  if (showWordBox || tabGoal) {
    parts.push(
      selectionStats ? t("{0} sur {1}", plural(s.words, "mot"), tabStats.words.toLocaleString(LOCALE)) : plural(s.words, "mot"),
    );
  }
  if (showWordBox) {
    parts.push(plural(s.characters, "signe"));
    if (!isPageless()) parts.push(plural(pageCount, "page"));
  }
  const lines = [`<span>${parts.join(" · ")}</span>`];
  if (tabGoal) lines.push(goalLine(t("Onglet"), tabStats.words, tabGoal));
  if (dayGoal) lines.push(goalLine(t("Aujourd'hui"), writingLog.today(), dayGoal));
  wordBox.innerHTML = lines.filter((l) => l !== "<span></span>").join("");
}

/** Ligne « Onglet 1 200 / 2 000 » avec sa barre de progression. */
function goalLine(label: string, words: number, goal: number) {
  const p = percent(words, goal);
  return `<span class="goal-line${p >= 100 ? " done" : ""}"><span class="goal-label">${label}</span>
    <span class="goal-bar"><span style="width:${p}%"></span></span>
    <span class="goal-numbers">${words.toLocaleString(LOCALE)} / ${goal.toLocaleString(LOCALE)}</span></span>`;
}

function setShowWordBox(on: boolean) {
  showWordBox = on;
  prefs.set("wordBox", on ? "1" : "0");
  renderWordBox();
}

const countDialog = $<HTMLDialogElement>("#count-dialog");

async function openCountDialog() {
  const sel = selectionDoc();
  const several = tabs.count() > 1;
  const [tab, all, selection] = await Promise.all([
    stats(editor.getJSON()),
    several ? stats(allTabsDoc()) : null,
    sel ? stats(sel) : null,
  ]);
  const columns: [string, TextStats | null][] = [
    [t("Sélection"), selection],
    [several ? t("Onglet") : t("Document"), tab],
    [t("Tous les onglets"), all],
  ];
  const shown = columns.filter(([, s]) => s) as [string, TextStats][];
  const row = (label: string, cells: string[]) =>
    `<tr><th>${label}</th>${cells.map((c) => `<td>${c}</td>`).join("")}</tr>`;
  const n = (v: number) => v.toLocaleString(LOCALE);
  $("#count-table").innerHTML = [
    shown.length > 1 ? `<tr><th></th>${shown.map(([l]) => `<td class="head">${l}</td>`).join("")}</tr>` : "",
    !isPageless() ? row(t("Pages"), shown.map(([l]) => (l === t("Sélection") || l === t("Tous les onglets") ? "" : n(pageCount)))) : "",
    row(t("Mots"), shown.map(([, s]) => n(s.words))),
    row(t("Signes (espaces compris)"), shown.map(([, s]) => n(s.characters))),
    row(t("Signes (sans les espaces)"), shown.map(([, s]) => n(s.charactersNoSpaces))),
  ].join("");
  $<HTMLInputElement>("#count-live").checked = showWordBox;
  countDialog.showModal();
}

$<HTMLInputElement>("#count-live").addEventListener("change", (e) =>
  setShowWordBox((e.target as HTMLInputElement).checked),
);
countDialog.addEventListener("close", focusText);
wordBox.addEventListener("click", openCountDialog);

// --- Objectifs d'écriture ---------------------------------------------------------
//
// Objectif de chaque onglet (enregistré dans le document), objectif quotidien
// et sessions d'écriture (conservés localement, voir goals.ts).

const writingLog = new WritingLog();
const statsView = new StatsView({
  words: () => writingLog.wordsByDay(),
  time: () => writingLog.timeByDay(),
  goal: () => writingLog.dailyGoal,
});
/** Nombre de mots des onglets ayant un objectif (panneau de gauche). */
const goalWords = new Map<string, number>();
/** Jour où l'objectif quotidien a déjà été annoncé. */
let dayGoalCelebrated = "";

function noteWriting(key: string, words: number) {
  const before = writingLog.today();
  if (!writingLog.observe(key, words, currentPath ? fileName(currentPath) : t("Sans titre"))) return;
  const goal = writingLog.dailyGoal;
  const today = new Date().toDateString();
  if (goal && before < goal && writingLog.today() >= goal && dayGoalCelebrated !== today) {
    dayGoalCelebrated = today;
    setSaveStatus(t("Objectif du jour atteint : {0} mots, bravo !", goal.toLocaleString(LOCALE)));
  }
  if (goalsDialog.open) renderGoalsDialog();
}

/** Barre de progression sous un onglet ayant un objectif. */
function tabGoalBar(node: TabNode): HTMLElement {
  const bar = document.createElement("span");
  bar.className = "tab-goal";
  const fill = document.createElement("span");
  bar.append(fill);
  const show = (words: number) => {
    const p = percent(words, node.goal);
    fill.style.width = `${p}%`;
    bar.classList.toggle("done", p >= 100);
    bar.title = t("{0} mots sur {1} ({2} %)", words.toLocaleString(LOCALE), node.goal.toLocaleString(LOCALE), p);
  };
  const known = goalWords.get(node.id);
  if (known !== undefined) show(known);
  else
    stats(tabs.documentOf(node)).then((s) => {
      goalWords.set(node.id, s.words);
      show(s.words);
    });
  return bar;
}

const goalsDialog = $<HTMLDialogElement>("#goals-dialog");
const tabGoalInput = $<HTMLInputElement>("#goal-tab");
const dayGoalInput = $<HTMLInputElement>("#goal-day");
/** Onglet dont l'objectif est en cours de réglage. */
let goalTab: TabNode | null = null;

function openGoalsDialog(node?: TabNode) {
  goalTab = node ?? tabs.find(tabs.activeId)?.node ?? null;
  $("#goal-tab-name").textContent = goalTab ? `« ${goalTab.title} »` : "";
  tabGoalInput.value = goalTab?.goal ? String(goalTab.goal) : "";
  dayGoalInput.value = writingLog.dailyGoal ? String(writingLog.dailyGoal) : "";
  goalsDialog.returnValue = "";
  renderGoalsDialog();
  if (goalTab && !goalWords.has(goalTab.id)) {
    const node = goalTab;
    stats(tabs.documentOf(node)).then((s) => {
      goalWords.set(node.id, s.words);
      if (goalsDialog.open) renderGoalsDialog();
    });
  }
  goalsDialog.showModal();
  (node ? tabGoalInput : dayGoalInput).select();
}

function renderGoalsDialog() {
  const n = (v: number) => v.toLocaleString(LOCALE);
  const tabWords = goalTab ? (goalWords.get(goalTab.id) ?? 0) : 0;
  const tabGoal = Number(tabGoalInput.value) || 0;
  const dayGoal = Number(dayGoalInput.value) || 0;
  const progress = (words: number, goal: number) =>
    goal > 0
      ? `<span class="goal-bar"><span style="width:${percent(words, goal)}%"></span></span> ${n(words)} / ${n(goal)} (${percent(words, goal)} %)`
      : tp(words, "{0} mot", "{0} mots", n(words));
  $("#goal-tab-progress").innerHTML = progress(tabWords, tabGoal);
  $("#goal-day-progress").innerHTML = progress(writingLog.today(), dayGoal);

  // Histogramme des 14 derniers jours.
  const days = writingLog.lastDays(14);
  const max = Math.max(dayGoal, ...days.map((d) => d.words), 1);
  $("#goal-days").innerHTML = days
    .map(({ day, words }) => {
      const date = new Date(`${day}T12:00:00`);
      const label = date.toLocaleDateString(LOCALE, { weekday: "short", day: "numeric" });
      const reached = dayGoal > 0 && words >= dayGoal;
      return `<div class="goal-day${reached ? " done" : ""}" title="${t("{0} : {1}", label, tp(words, "{0} mot", "{0} mots", n(words)))}">
        <span class="goal-day-bar" style="height:${Math.round((words / max) * 100)}%"></span>
        <span class="goal-day-label">${date.getDate()}</span></div>`;
    })
    .join("");

  const sessions = writingLog.sessions().slice(0, 30);
  const time = (t: number) => new Date(t).toLocaleTimeString(LOCALE, { hour: "2-digit", minute: "2-digit" });
  const escape = (text: string) => text.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
  $("#goal-sessions").innerHTML = sessions.length
    ? `<tr>${[t("Jour"), t("Heure"), t("Durée"), t("Document"), t("Mots")].map((h) => `<td class="head">${h}</td>`).join("")}</tr>` +
      sessions
        .map((s) => {
          const minutes = Math.max(1, Math.round((s.end - s.start) / 60000));
          const day = new Date(s.start).toLocaleDateString(LOCALE, { weekday: "short", day: "numeric", month: "short" });
          return `<tr><td>${day}</td><td>${time(s.start)}</td><td>${t("{0} min", minutes)}</td><td class="doc">${escape(s.document)}</td><td>${s.words > 0 ? "+" : ""}${n(s.words)}</td></tr>`;
        })
        .join("")
    : `<tr><td class="empty">${t("Les sessions d'écriture s'afficheront ici dès que vous écrirez.")}</td></tr>`;
}

tabGoalInput.addEventListener("input", renderGoalsDialog);
dayGoalInput.addEventListener("input", renderGoalsDialog);

$("#goal-clear").addEventListener("click", async () => {
  if (!(await confirmDialog(t("Effacer l'historique des jours et des sessions d'écriture ?"), t("Effacer")))) return;
  writingLog.clear();
  renderGoalsDialog();
});

goalsDialog.addEventListener("close", () => {
  if (goalsDialog.returnValue === "ok") {
    writingLog.dailyGoal = Number(dayGoalInput.value) || 0;
    const goal = Number(tabGoalInput.value) || 0;
    if (goalTab && goal !== goalTab.goal) tabs.setGoal(goalTab.id, goal);
    renderWordBox();
  }
  goalTab = null;
  focusText();
});

// --- Dossier wiki ------------------------------------------------------------------
//
// Pages Markdown d'un dossier, listées dans le panneau de gauche (wiki.ts).

async function openWikiFolder() {
  const folder = await open({ directory: true, multiple: false, defaultPath: wiki?.folder ?? (saveFolder() || undefined) });
  if (typeof folder === "string") await wiki?.open(folder);
}

// --- Fichiers ---------------------------------------------------------------

// Document échangé avec Rust à l'enregistrement et à l'ouverture. Structure
// identique à `NativeFile` (crates/tm-io-native).
interface NativeFile {
  tabs: TabData[];
  page: PageSetup;
  styles?: StyleSheet;
}

interface Session {
  recent: string[];
  lastFile: string | null;
  defaultStyles: StyleSheet | null;
  /** Dernier fichier, s'il est introuvable au lancement. */
  missingFile?: string | null;
  /** Documents de la session précédente, par fenêtre. */
  windows?: Record<string, { docs: { path?: string; draft?: string }[]; active: number }>;
}

/** Modifications non enregistrées. */
let dirty = false;
/**
 * Compteur de modifications : distingue celles faites pendant un
 * enregistrement, qui restent à enregistrer.
 */
let edits = 0;
/** Le guide intégré est affiché ; il n'est jamais enregistré. */
let guide = false;
const GUIDE_STATUS = t("Guide : les modifications ne sont pas enregistrées");
/** Vrai pendant le chargement d'un document, qui n'est pas une modification. */
let loading = false;
let autosaveTimer: number | undefined;
const AUTOSAVE_DELAY_MS = 1500;
const fileName = (path: string) => path.split(/[\\/]/).pop()!;
let recentFiles: string[] = [];

/** Document complet (onglets, format de page, styles), prêt à être enregistré. */
function fileData(): NativeFile {
  return { tabs: tabs.toData(), page: pageSetup, styles };
}

function setPath(path: string | null) {
  currentPath = path;
  currentDoc.path = path;
  const name = path ? fileName(path) : t("Sans titre");
  $("#file-name").textContent = name;
  $("#file-name").title = path ? `${path}\n${t("Cliquer pour renommer")}` : t("Document pas encore enregistré");
  document.title = `${name} — Typing Machine`;
  // Titre de la fenêtre, utile quand il y en a plusieurs.
  void appWindow.setTitle(document.title).catch(() => {});
  docsChanged();
  wiki?.render();
}

function setSaveStatus(text: string) {
  $("#save-status").textContent = text;
}

/** Appelé à chaque modification du document ou de ses réglages. */
function markDirty() {
  if (loading) return;
  dirty = true;
  welcome = false;
  edits++;
  setSaveStatus(guide ? GUIDE_STATUS : t("Modifications non enregistrées"));
  window.clearTimeout(autosaveTimer);
  autosaveTimer = window.setTimeout(autosave, AUTOSAVE_DELAY_MS);
}

/**
 * Enregistrement automatique : dans le fichier, ou dans un brouillon pour un
 * document sans titre.
 */
async function autosave() {
  if (!dirty) return;
  if (guide) {
    // Le guide n'est jamais enregistré.
    dirty = false;
    setSaveStatus(GUIDE_STATUS);
    return;
  }
  if (conflict) return setSaveStatus(conflictStatus());
  if (busy) {
    // Export en cours : l'éditeur affiche un document temporaire.
    window.clearTimeout(autosaveTimer);
    autosaveTimer = window.setTimeout(autosave, AUTOSAVE_DELAY_MS);
    return;
  }
  try {
    if (currentPath) {
      await writeFile(currentPath);
    } else {
      const at = edits;
      const doc = currentDoc;
      await invoke("save_draft", { id: doc.id, file: fileData() });
      if (!stillDirty(at, doc)) setSaveStatus(t("Brouillon enregistré"));
    }
  } catch (e) {
    setSaveStatus(t("Échec de l'enregistrement : {0}", tMessage(e)));
  }
}

/**
 * Appelé après un enregistrement de `doc` commencé au compteur `at`. Renvoie
 * vrai si des modifications restent à enregistrer (un nouvel enregistrement est
 * alors planifié) ou si un autre document est affiché.
 */
function stillDirty(at: number, doc: OpenDoc) {
  if (doc !== currentDoc) {
    if (doc.parked?.edits === at) doc.parked.dirty = false;
    docsChanged();
    return true;
  }
  dirty = edits !== at;
  if (dirty) {
    setSaveStatus(t("Modifications non enregistrées"));
    window.clearTimeout(autosaveTimer);
    autosaveTimer = window.setTimeout(autosave, AUTOSAVE_DELAY_MS);
  }
  return dirty;
}

/**
 * Enregistre le document dans `path` avec la commande `save_document`. Un autre
 * document peut être affiché pendant l'attente : utiliser `doc`, pas
 * `currentDoc`.
 */
async function writeFile(path: string, force = false) {
  setSaveStatus(t("Enregistrement…"));
  const at = edits;
  const doc = currentDoc;
  try {
    // Nouveau chemin : « Enregistrer sous » a déjà demandé confirmation avant
    // de remplacer un fichier.
    await invoke("save_document", { path, file: fileData(), force: force || path !== doc.path });
  } catch (e) {
    if (String(e) !== FILE_CHANGED) throw e;
    if (doc === currentDoc) void askConflict();
    else if (doc.parked) doc.parked.conflict = true;
    return;
  }
  if (doc === currentDoc) conflict = false;
  else if (doc.parked) doc.parked.conflict = false;
  if (doc.guide) {
    // « Enregistrer sous » depuis le guide : la copie devient un document
    // ordinaire.
    doc.guide = false;
    if (doc === currentDoc) setGuide(false);
  } else if (path !== doc.path) {
    // Nouveau chemin : les versions suivent le document.
    await invoke("copy_versions", { from: docKey(doc), to: path }).catch(() => {});
    if (!doc.path) forgetDraft(doc);
    window.setTimeout(refreshVersions, 0);
  }
  doc.path = path;
  if (doc === currentDoc) setPath(path);
  if (!stillDirty(at, doc)) setSaveStatus(savedLabel(path));
  refreshRecent();
  // Sauvegarde de sécurité quotidienne.
  backups.afterSave(path);
  // Le titre de la page a pu changer : mise à jour de la liste du wiki.
  if (wiki?.contains(path)) wiki.scheduleRefresh();
}

// --- Fichier modifié par un autre programme ---
//
// L'enregistrement est suspendu et l'utilisateur choisit le texte à garder ;
// l'autre est conservé dans l'historique des versions. Détection :
// src-tauri/src/empreinte.rs.

const FILE_CHANGED = "TM_FICHIER_MODIFIE_AILLEURS";
/** Conflit en attente de réponse. */
let conflict = false;
/** Fermeture en cours : aucune question ne peut être posée. */
let closing = false;
let conflictQuestion: Promise<void> | null = null;
const conflictDialog = $<HTMLDialogElement>("#conflict-dialog");
const conflictStatus = () => t("Pas enregistré : le fichier a été modifié ailleurs ({0} pour choisir)", shortcutLabel("⌘S"));

/**
 * Rend le curseur au texte après une boîte de dialogue. « blur » est
 * nécessaire : à sa fermeture, le texte récupère le focus mais pas le curseur.
 */
function focusText() {
  setTimeout(() => {
    editor.view.dom.blur();
    editor.commands.focus(null, { scrollIntoView: false });
  });
}

/** Affiche la question (une seule à la fois) et applique la réponse. */
function askConflict(): Promise<void> {
  conflict = true;
  setSaveStatus(conflictStatus());
  if (closing) return Promise.resolve();
  conflictQuestion ??= (async () => {
    const path = currentPath!;
    $("#conflict-name").textContent = t("« {0} » a changé depuis que Typing Machine l'a ouvert ou enregistré : un autre programme, ou une synchronisation, l'a modifié.", fileName(path));
    const choice = await new Promise<string>((resolve) => {
      conflictDialog.returnValue = "";
      conflictDialog.addEventListener("close", () => resolve(conflictDialog.returnValue), { once: true });
      conflictDialog.showModal();
    });
    try {
      if (choice === "reload") await reloadFromDisk(path);
      else if (choice === "keep") await keepMine(path);
      else if (choice === "copy") await saveFileAs();
    } catch (e) {
      alert(tMessage(e));
    }
    if (conflict) setSaveStatus(conflictStatus());
    // Rend le curseur au texte.
    focusText();
  })().finally(() => (conflictQuestion = null));
  return conflictQuestion;
}

/** Ajoute un texte à l'historique des versions de `path`. */
async function keepAsVersion(path: string, name: string, data: TabData[]) {
  await invoke("save_version", { path, name, date: new Date().toISOString(), tabs: data });
}

/** Recharge le fichier ; le texte affiché devient une version. */
async function reloadFromDisk(path: string) {
  // Version enregistrée en premier : en cas d'échec, rien ne change.
  await keepAsVersion(path, t("Avant rechargement ({0})", versionDate(new Date().toISOString())), tabs.toData());
  const file = await invoke<NativeFile>("open_document", { path });
  places.save();
  loadFile(file, path);
  setSaveStatus(t("Fichier rechargé. Votre texte d'avant est dans l'historique des versions."));
}

/** Garde le texte affiché ; celui du fichier devient une version. */
async function keepMine(path: string) {
  const other = await invoke<NativeFile>("open_document", { path, aside: true }).catch(() => null);
  if (other) await keepAsVersion(path, t("Modifié ailleurs ({0})", versionDate(new Date().toISOString())), other.tabs);
  await writeFile(path, true);
  await refreshVersions();
}

/**
 * Règle un conflit en attente avant de changer de document. Faux : le document
 * reste affiché.
 */
async function settleConflict() {
  if (conflict && dirty) await askConflict();
  return !(conflict && dirty);
}

/** Au retour dans la fenêtre : vérifie si le fichier a changé. */
async function checkFileChanged() {
  if (!currentPath || guide || busy || conflict || closing) return;
  const path = currentPath;
  const changed = await invoke<boolean>("file_changed", { path }).catch(() => false);
  if (changed && path === currentPath && !guide && !busy && !conflict) await askConflict();
}
window.addEventListener("focus", () => void checkFileChanged());

/**
 * Dernier enregistrement avant de quitter. Un conflit non réglé est conservé
 * dans l'historique des versions et signalé au prochain lancement.
 */
async function saveBeforeExit() {
  closing = true;
  try {
    await flush();
    // Modifications faites pendant l'enregistrement : second passage.
    if (dirty) await flush();
    if (conflict && dirty && currentPath) {
      const name = t("Pas enregistré à la fermeture ({0})", versionDate(new Date().toISOString()));
      await keepAsVersion(currentPath, name, tabs.toData());
      prefs.set("conflictNotice", currentPath);
    }
    // Documents d'autres onglets dont l'enregistrement avait échoué.
    for (const doc of docs) {
      await saveParked(doc);
      if (!doc.parked?.dirty || !doc.path) continue;
      const name = t("Pas enregistré à la fermeture ({0})", versionDate(new Date().toISOString()));
      await keepAsVersion(doc.path, name, tabsToData(doc.parked.tabs.roots)).then(
        () => prefs.set("conflictNotice", doc.path!),
        () => {},
      );
    }
    await savingDocs;
  } finally {
    closing = false;
  }
}

/**
 * Message d'enregistrement ; rappelle que Markdown et le texte brut ne gardent
 * pas toute la mise en forme.
 */
function savedLabel(path: string) {
  if (/\.(md|markdown)$/i.test(path)) return t("Enregistré en Markdown (sans couleurs, polices ni styles)");
  if (/\.txt$/i.test(path)) return t("Enregistré en texte brut (sans mise en forme)");
  return t("Enregistré");
}

/**
 * Styles d'un fichier ouvert. Markdown et texte brut : styles par défaut de
 * l'utilisateur. Sans police pour le texte normal, ou avec Georgia (ancienne
 * valeur par défaut) : police des styles par défaut.
 */
function stylesForFile(file: NativeFile, path: string | null): StyleSheet {
  const fallback = defaultStyles ?? DEFAULT_STYLES;
  if (path && /\.(md|markdown|txt|text)$/i.test(path)) return structuredClone(fallback);
  if (!file.styles) return structuredClone(fallback);
  const font = file.styles.normal?.fontFamily;
  if (font && font !== OLD_DEFAULT_FONT) return file.styles;
  return {
    ...file.styles,
    normal: {
      ...file.styles.normal,
      fontFamily: fallback.normal.fontFamily,
      fontWeight: file.styles.normal?.fontWeight ?? fallback.normal.fontWeight,
    },
  };
}

/**
 * Affiche un document reçu de Rust (fichier, brouillon, guide) : remplace les
 * onglets, les styles et le format de page.
 */
function loadFile(file: NativeFile, path: string | null) {
  compare?.close();
  places.cancel();
  if (guide) setGuide(false);
  conflict = false;
  welcome = false;
  loading = true;
  writingLog.reset();
  goalWords.clear();
  tabs.load(file.tabs);
  setStyles(stylesForFile(file, path), false);
  setPageSetup(file.page, false);
  loading = false;
  dirty = false;
  setPath(path);
  // Copie du fichier d'origine, avant toute réécriture.
  if (path) backups.afterOpen(path);
  refreshVersions();
  setSaveStatus(path ? savedLabel(path) : "");
  updateCounts();
  renderPanel();
  if (path) places.restore(path);
  links?.documentChanged();
}

// --- Documents ouverts ---
//
// Un seul document est dans l'éditeur. Au changement, le document quitté est
// enregistré puis conservé avec son historique d'annulation (documents.ts).
// Aucun `await` entre la dernière attente et la fin de l'échange : un document
// ne peut pas être enregistré sous le nom d'un autre.

/** Texte d'accueil du premier lancement, non modifié. */
let welcome = true;
/** Vrai une fois la session restaurée. */
let docsReady = false;
let savedDocs = "";
let savingDocs: Promise<void> = Promise.resolve();
let visits = 0;

const docBar = new DocBar({
  docs: () => docs,
  current: () => currentDoc,
  show: (doc) => void showDoc(doc).then(focusText),
  close: (doc) => void closeDoc(doc),
  create: () => void newFile(),
  moved: () => docsChanged(),
  menu: (doc, tab) =>
    popup(tab, [
      { label: t("Fermer"), action: () => void closeDoc(doc) },
      { label: t("Fermer les autres"), disabled: docs.length < 2, action: () => void closeOthers(doc) },
      SEP,
      {
        label: otherWindows ? t("Mettre dans l'autre fenêtre") : t("Afficher à côté"),
        disabled: doc.guide || (docs.length < 2 && !otherWindows),
        action: () => void sendBeside(doc),
      },
      {
        label: revealLabel(),
        disabled: !doc.path,
        action: () => void invoke("montrer_fichier", { path: doc.path }).catch((e) => alert(tMessage(e))),
      },
    ]),
});

/**
 * Met à jour les onglets de documents et enregistre leur liste pour le prochain
 * lancement.
 */
function docsChanged() {
  docBar.render();
  if (!docsReady) return;
  // Écritures en série, pour que la dernière l'emporte.
  savingDocs = savingDocs.then(async () => {
    const kept = docs.filter((d) => !d.guide);
    const open = {
      docs: kept.map((d) => (d.path ? { path: d.path } : { draft: d.id })),
      // Guide affiché : la session retient le document précédent.
      active: Math.max(0, kept.indexOf(guide ? recentDocs(kept)[0] : currentDoc)),
    };
    const json = JSON.stringify(open);
    if (json === savedDocs) return;
    await invoke("save_open_docs", { open }).then(() => (savedDocs = json), () => {});
  });
}

/** Documents, du plus récemment consulté au plus ancien. */
const recentDocs = (list: OpenDoc[]) => [...list].sort((a, b) => b.visit - a.visit);

/** Attend la fin d'un export en cours. */
async function whenIdle() {
  while (busy) await new Promise((resolve) => window.setTimeout(resolve, 100));
}

/** Enregistre le document affiché avant d'en changer. Faux : il reste affiché. */
async function leaveCurrent(): Promise<boolean> {
  await whenIdle();
  if (guide) return true;
  await flush();
  // Modifications faites pendant l'enregistrement : second passage.
  if (dirty && !conflict) await flush();
  if (!(await settleConflict())) return false;
  await whenIdle();
  return true;
}

/** Met de côté le document affiché, avec son état. */
function park() {
  // Ferme la comparaison en premier : ses surlignages sont dans l'état de
  // l'éditeur.
  compare?.close();
  places.save();
  window.clearTimeout(autosaveTimer);
  currentDoc.parked = {
    tabs: tabs.snapshot(),
    page: pageSetup,
    styles,
    dirty: dirty && !guide,
    edits,
    conflict,
    scroll: desk.scrollTop,
  };
  void saveParked(currentDoc);
}

/** Réaffiche un document mis de côté. */
function unpark(doc: OpenDoc) {
  const parked = doc.parked!;
  doc.parked = null;
  currentDoc = doc;
  doc.visit = ++visits;
  guide = doc.guide;
  places.cancel();
  loading = true;
  writingLog.reset();
  goalWords.clear();
  tabs.restore(parked.tabs);
  setStyles(parked.styles, false);
  setPageSetup(parked.page, false);
  loading = false;
  ({ dirty, edits, conflict } = parked);
  setPath(doc.path);
  setGuide(doc.guide);
  if (!guide) setSaveStatus(conflict ? conflictStatus() : doc.path ? savedLabel(doc.path) : t("Brouillon enregistré"));
  if (dirty) {
    setSaveStatus(t("Modifications non enregistrées"));
    autosaveTimer = window.setTimeout(autosave, AUTOSAVE_DELAY_MS);
  }
  void refreshVersions();
  void updateCounts();
  renderPanel();
  desk.scrollTop = parked.scroll;
  if (!guide) places.restore(docKey(doc) ?? "");
  links?.documentChanged();
}

/** Nouvel essai pour un document mis de côté dont l'enregistrement a échoué. */
async function saveParked(doc: OpenDoc) {
  const parked = doc.parked;
  if (!parked?.dirty || parked.conflict) return;
  const file: NativeFile = { tabs: tabsToData(parked.tabs.roots), page: parked.page, styles: parked.styles };
  try {
    if (doc.path) await invoke("save_document", { path: doc.path, file, force: false });
    else await invoke("save_draft", { id: doc.id, file });
    parked.dirty = false;
  } catch (e) {
    if (String(e) === FILE_CHANGED) parked.conflict = true;
  }
  docBar.render();
}

/** Supprime le brouillon d'un document fermé ou enregistré dans un fichier. */
function forgetDraft(doc: OpenDoc) {
  void invoke("delete_draft", { id: doc.id }).catch(() => {});
  void invoke("clear_versions", { path: docKey({ ...doc, path: null }) }).catch(() => {});
}

/**
 * Prépare l'onglet d'un document avant `loadFile` : à la place d'une page vide,
 * sinon à droite de l'onglet affiché. `replace` : toujours à la place du
 * document affiché.
 */
function placeNew(replace = false) {
  const old = currentDoc;
  const doc = newDoc();
  const index = docs.indexOf(old);
  if (replace || (!guide && !currentPath && (welcome || !hasText()))) {
    window.clearTimeout(autosaveTimer);
    places.save();
    docs[index] = doc;
    if (!old.path && !old.guide) forgetDraft(old);
  } else {
    park();
    docs.splice(index + 1, 0, doc);
  }
  currentDoc = doc;
  doc.visit = ++visits;
  dirty = false;
  edits = 0;
}

/** Document déjà ouvert pour ce fichier, même si son chemin est écrit autrement. */
async function findOpen(path: string): Promise<OpenDoc | undefined> {
  const exact = docs.find((d) => d.path === path);
  if (exact) return exact;
  const named = docs.filter((d) => d.path);
  const rank = await invoke<number | null>("same_file", { path, others: named.map((d) => d.path) }).catch(() => null);
  return typeof rank === "number" ? named[rank] : undefined;
}

/** Affiche un document ouvert. Faux : le document courant reste affiché. */
async function showDoc(doc: OpenDoc): Promise<boolean> {
  if (doc === currentDoc) return true;
  let file: NativeFile | null = null;
  if (!doc.parked) {
    // Restauré au lancement, mais pas encore lu.
    try {
      if (doc.path) file = await invoke<NativeFile>("open_document", { path: doc.path });
      else file = await invoke<NativeFile | null>("load_draft", { id: doc.id });
      if (!file) throw t("Ce brouillon ne peut pas être lu.");
    } catch (e) {
      // Un autre clic a pu le retirer entre-temps.
      if (docs.includes(doc) && doc !== currentDoc) {
        docs.splice(docs.indexOf(doc), 1);
        docsChanged();
        alert(tMessage(e));
      }
      return false;
    }
  }
  if (!(await leaveCurrent())) return false;
  // Il a pu être affiché ou fermé pendant l'attente.
  if (doc === currentDoc) return true;
  if (!docs.includes(doc)) return false;
  park();
  if (doc.parked) unpark(doc);
  else {
    currentDoc = doc;
    doc.visit = ++visits;
    edits = 0;
    loadFile(file!, doc.path);
    if (!doc.path) places.restore(docKey(doc) ?? "");
  }
  // Vérifie s'il a été modifié par un autre programme entre-temps.
  if (conflict) void askConflict();
  else void checkFileChanged();
  return true;
}

/** ⌃⇥ et ⇧⌃⇥ : le document suivant ou précédent. */
function stepDoc(direction: 1 | -1) {
  const index = docs.indexOf(currentDoc);
  void showDoc(docs[(index + direction + docs.length) % docs.length]).then(focusText);
}

/**
 * Ferme un document après l'avoir enregistré, avec confirmation s'il n'a pas de
 * nom. Faux : fermeture annulée.
 */
async function closeDoc(doc: OpenDoc): Promise<boolean> {
  if (!docs.includes(doc)) return true;
  if (doc !== currentDoc) {
    const safe = doc.guide || (doc.path && (!doc.parked || (!doc.parked.dirty && !doc.parked.conflict)));
    if (safe) {
      docs.splice(docs.indexOf(doc), 1);
      docsChanged();
      return true;
    }
    // Une question est nécessaire : le document est d'abord affiché.
    if (!(await showDoc(doc))) return false;
  }
  if (!guide) {
    if (!(await leaveCurrent()) || doc !== currentDoc) return false;
    if (!currentPath && hasText() && !welcome) {
      const labels = { yes: t("Enregistrer…"), no: t("Ne pas enregistrer"), cancel: t("Annuler") };
      const answer = await message(t("Ce document n'a pas encore de nom. Voulez-vous l'enregistrer ?"), {
        title: "Typing Machine",
        kind: "warning",
        buttons: labels,
      });
      if (answer === labels.yes || answer === "Yes") {
        await saveFileAs();
        if (!currentPath) return false;
      } else if (answer !== labels.no && answer !== "No") return false;
    } else if (dirty && currentPath) {
      const lose = await ask(t("« {0} » n'a pas pu être enregistré. Le fermer quand même ? Les dernières modifications seront perdues.", fileName(currentPath)), {
        title: "Typing Machine",
        kind: "warning",
        okLabel: t("Fermer quand même"),
        cancelLabel: t("Annuler"),
      });
      if (!lose) return false;
    }
    if (doc !== currentDoc) return false;
  }
  // Affiche le document consulté juste avant, sinon un voisin.
  const index = docs.indexOf(doc);
  const near = (d: OpenDoc) => Math.abs(docs.indexOf(d) - index);
  const others = docs.filter((d) => d !== doc).sort((a, b) => b.visit - a.visit || near(a) - near(b));
  let left = false;
  for (const next of others) if ((left = await showDoc(next))) break;
  if (!left) {
    if (docs.length > 1 && docs.some((d) => d !== doc)) return false;
    placeNew(true);
    loadFile(emptyFile(), null);
    void invoke("save_draft", { id: currentDoc.id, file: fileData() }).catch(() => {});
    return true;
  }
  if (docs.includes(doc) && doc !== currentDoc) {
    docs.splice(docs.indexOf(doc), 1);
    if (!doc.path && !doc.guide) forgetDraft(doc);
    docsChanged();
  }
  return true;
}

// --- Deux documents côte à côte ---
//
// Chaque côté est une fenêtre indépendante, avec ses propres onglets.

/** Nombre d'autres fenêtres, mis à jour quand celle-ci reprend le focus. */
let otherWindows = 0;
async function countWindows() {
  otherWindows = (await invoke<number>("autres_fenetres").catch(() => 0)) ?? 0;
}
window.addEventListener("focus", () => void countWindows());

/** Référence transmise à l'autre fenêtre pour ouvrir ce document. */
const docRef = (doc: OpenDoc) => (doc.path ? { path: doc.path } : { draft: doc.id });

/** Déplace un document dans l'autre fenêtre, créée si nécessaire. */
async function sendBeside(doc: OpenDoc) {
  await countWindows();
  if (doc.guide || !docs.includes(doc) || (docs.length < 2 && !otherWindows)) return;
  // Non enregistré ou en conflit : le document est affiché et reste ici.
  if (doc.parked?.dirty || doc.parked?.conflict) return void (await showDoc(doc));
  if (doc === currentDoc) {
    if (!(await leaveCurrent()) || dirty || doc !== currentDoc) return;
    if (!doc.path) await invoke("save_draft", { id: doc.id, file: fileData() });
    if (docs.length === 1) {
      // Dernier document de cette fenêtre : elle se ferme.
      await savingDocs;
      return void (await invoke("close_now", { docs: [docRef(doc)], vides: [] }));
    }
    const index = docs.indexOf(doc);
    if (!(await showDoc(recentDocs(docs.filter((d) => d !== doc))[0] ?? docs[index - 1]))) return;
  }
  const index = docs.indexOf(doc);
  if (index < 0) return;
  docs.splice(index, 1);
  docsChanged();
  // L'autre fenêtre n'ouvre le document qu'une fois retiré de la session de
  // celle-ci.
  await savingDocs;
  await openBeside(docRef(doc)).catch((e) => {
    docs.splice(index, 0, doc);
    docsChanged();
    alert(tMessage(e));
  });
}

async function openBeside(doc: { path?: string; draft?: string }) {
  await invoke("ouvrir_a_cote", { doc });
  await countWindows();
}

/** Menu du bouton à droite des onglets : document à afficher à côté. */
async function besideMenu(anchor: HTMLElement) {
  await countWindows();
  const labels = docLabels(docs);
  const others = docs.map((doc, i) => ({ doc, label: labels[i] })).filter(({ doc }) => doc !== currentDoc && !doc.guide);
  popup(
    anchor,
    [
      { label: t("Afficher à côté :"), disabled: true },
      ...others.map(({ doc, label }) => ({ label, action: () => void sendBeside(doc) })),
      SEP,
      {
        label: t("Nouveau document"),
        action: async () => {
          const doc = newDoc();
          try {
            await invoke("save_draft", { id: doc.id, file: emptyFile() });
            await openBeside(docRef(doc));
          } catch (e) {
            alert(tMessage(e));
          }
        },
      },
      {
        label: t("Ouvrir…"),
        action: async () => {
          const path = await open({ multiple: false, filters: OPEN_FILTERS, defaultPath: saveFolder() || undefined });
          if (typeof path !== "string") return;
          const known = await findOpen(path);
          if (known) return known === currentDoc ? undefined : sendBeside(known);
          if (await openElsewhere(path, true)) return;
          await openBeside({ path }).catch((e) => alert(tMessage(e)));
        },
      },
    ],
    { root: anchor, align: "right" },
  );
}
$("#doc-beside").addEventListener("click", (e) => void besideMenu(e.currentTarget as HTMLElement));

/**
 * Indique si le fichier est ouvert dans une autre fenêtre. `show` : la met au
 * premier plan.
 */
const openElsewhere = async (path: string, show: boolean) =>
  (await invoke<boolean>("ouvert_ailleurs", { path, montrer: show }).catch(() => false)) === true;

/** Documents reçus d'une autre fenêtre, traités en série. */
let adopting: Promise<unknown> = Promise.resolve();
function adoptDoc({ path, draft }: { path?: string; draft?: string }) {
  adopting = adopting.then(async () => {
    await restored;
    if (path) await openPath(path);
    else if (draft !== undefined) {
      const known = docs.find((d) => !d.path && d.id === draft);
      const doc = known ?? newDoc(null, draft);
      if (!known) docs.splice(docs.indexOf(currentDoc) + 1, 0, doc);
      docsChanged();
      await showDoc(doc);
    }
    focusText();
  });
}

async function closeOthers(doc: OpenDoc) {
  for (const other of docs.filter((d) => d !== doc)) if (!(await closeDoc(other))) return;
  await showDoc(doc);
}

/**
 * Ouvre un fichier dans un nouvel onglet, ou affiche le sien s'il est déjà
 * ouvert (deux copies s'écraseraient). `follow` : ouverture par un lien ; entre
 * deux pages du wiki, la nouvelle remplace l'ancienne.
 */
async function openPath(path: string, follow = false): Promise<boolean> {
  const known = await findOpen(path);
  if (known) return showDoc(known);
  if (await openElsewhere(path, true)) return false;
  let file: NativeFile;
  try {
    file = await invoke<NativeFile>("open_document", { path });
  } catch (e) {
    alert(tMessage(e));
    return false;
  }
  if (!(await leaveCurrent())) return false;
  // Ouvert entre-temps (double-clic).
  const twin = docs.find((d) => d.path === path);
  if (twin) return showDoc(twin);
  placeNew(follow && !dirty && !!wiki?.contains(currentPath) && wiki.contains(path));
  loadFile(file, path);
  refreshRecent();
  // Signale un problème d'encodage à l'ouverture.
  if (/\.(md|markdown|txt)$/i.test(path)) {
    const issue = await invoke<string | null>("text_encoding_issue", { path }).catch(() => null);
    if (issue) alert(issue);
  }
  return true;
}

async function openFile() {
  const path = await open({ multiple: false, filters: OPEN_FILTERS, defaultPath: saveFolder() || undefined });
  if (typeof path === "string") await openPath(path);
}

async function saveFile() {
  if (currentPath) return writeFile(currentPath).catch((e) => alert(tMessage(e)));
  return saveFileAs();
}

async function saveFileAs() {
  let path = await save({
    filters: SAVE_FILTERS,
    defaultPath: currentPath?.replace(/\.tmd$/i, ".docx") ?? inSaveFolder(`${suggestedName()}.docx`),
  });
  if (!path) return;
  path = withExtension(path, "docx", ["docx", "odt", "md", "markdown", "txt", "tmd"]);
  const other = await findOpen(path);
  if (other ? other !== currentDoc : await openElsewhere(path, false)) {
    alert(t("« {0} » est déjà ouvert dans Typing Machine. Fermez-le d'abord, ou choisissez un autre nom.", fileName(path)));
    return;
  }
  try {
    await writeFile(path);
  } catch (e) {
    alert(tMessage(e));
  }
}

/**
 * Fichier > Renommer… (ou clic sur le nom) : renomme le fichier avec ses
 * versions, ses sauvegardes et sa position (src-tauri/src/renommer.rs).
 */
async function renameDocument() {
  if (guide || busy) return;
  // Sans fichier : équivaut à « Enregistrer sous ».
  if (!currentPath) return saveFileAs();
  const path = currentPath;
  const [, stem, extension] = /^(.+?)(\.[^.]*)?$/.exec(fileName(path))!;
  const name = await askText(
    t("Renommer le fichier"),
    extension ? t("Nouveau nom (l'extension {0} est gardée)", extension) : t("Nouveau nom"),
    stem,
    t("Renommer"),
  );
  if (!name || name === stem || currentPath !== path || busy) return;
  await flush();
  if (!(await settleConflict()) || currentPath !== path) return;
  // Bloque l'enregistrement sous l'ancien nom pendant le renommage.
  busy = true;
  try {
    const renamed = await invoke<string>("renommer_document", { path, name, folder: backups.folder() });
    places.rename(path, renamed);
    setPath(renamed);
    setSaveStatus(t("Fichier renommé"));
    links?.renamed(path, renamed);
    if (wiki?.contains(renamed)) {
      wiki.scheduleRefresh();
      setSaveStatus(t("Fichier renommé. Les liens des autres pages vers celle-ci sont à refaire."));
    }
  } catch (e) {
    alert(tMessage(e));
  } finally {
    busy = false;
  }
  await refreshRecent();
  await refreshVersions();
}

const revealLabel = () =>
  isMac ? t("Montrer dans le Finder") : isLinux ? t("Montrer dans le gestionnaire de fichiers") : t("Montrer dans l'Explorateur");

/** Ouvre le dossier du document et sélectionne le fichier. */
function revealDocument() {
  if (currentPath) void invoke("montrer_fichier", { path: currentPath }).catch((e) => alert(tMessage(e)));
}

$("#file-name").addEventListener("click", () => void renameDocument());
$("#file-name").addEventListener("keydown", (e) => {
  if (e.key !== "Enter" && e.key !== " ") return;
  e.preventDefault();
  void renameDocument();
});

/** Nom proposé : premier titre ou première ligne du premier onglet. */
function suggestedName() {
  let text = "";
  try {
    text = editor.schema.nodeFromJSON(tabs.documentOf(tabs.roots[0])).firstChild?.textContent.trim() ?? "";
  } catch {
    /* nom par défaut */
  }
  return text.replace(/[\\/:*?"<>|]/g, "").slice(0, 60) || t("Sans titre");
}

/** Termine l'enregistrement automatique en attente. */
async function flush() {
  window.clearTimeout(autosaveTimer);
  places.save();
  await autosave();
}

/** Indique si un onglet du document a un contenu. */
function hasText() {
  return tabsHaveText(tabs.toData());
}

function tabsHaveText(list: TabData[]): boolean {
  return list.some((tab) => {
    let found = false;
    try {
      editor.schema.nodeFromJSON(tab.document).descendants((n) => {
        if (n.isText ? n.text!.trim() : n.isAtom && n.type.name !== "hardBreak") found = true;
        return !found;
      });
    } catch {
      return true; // en cas de doute, considéré comme non vide
    }
    return found || !!tab.description?.trim() || tabsHaveText(tab.children ?? []);
  });
}

/** Page vide, avec les styles par défaut. */
const emptyFile = (): NativeFile => ({
  tabs: [{ title: t("Onglet 1"), document: { type: "doc", content: [{ type: "paragraph" }] } }],
  page: structuredClone(DEFAULT_PAGE_SETUP),
  styles: structuredClone(defaultStyles ?? DEFAULT_STYLES),
});

async function newFile() {
  if (await showUntitled(emptyFile())) editor.commands.focus();
}

/** Affiche un nouveau document sans nom, dans son onglet. */
async function showUntitled(file: NativeFile): Promise<boolean> {
  if (!(await leaveCurrent())) return false;
  placeNew();
  loadFile(file, null);
  await invoke("save_draft", { id: currentDoc.id, file: fileData() }).catch(() => {});
  return true;
}

/** Fichier > Nouveau à partir d'un modèle… : ouvre une copie du modèle. */
const templates = new Templates({
  create: async (list, cursor) => {
    if (await showUntitled({ ...emptyFile(), tabs: list })) editor.commands.focus(cursor);
  },
  openCopy: async (path) => {
    try {
      const file = await invoke<NativeFile>("open_document", { path, aside: true });
      if (await showUntitled({ ...file, styles: stylesForFile(file, path) })) editor.commands.focus("start");
    } catch (e) {
      alert(tMessage(e));
    }
  },
});

/** Fichier > Enregistrer comme modèle… : copie dans le dossier des modèles. */
async function saveAsTemplate() {
  if (guide) return;
  const suggestion = currentPath ? fileName(currentPath).replace(/\.[^.]*$/, "") : suggestedName();
  const name = await askText(t("Enregistrer comme modèle"), t("Nom du modèle"), suggestion, t("Enregistrer"));
  if (!name) return;
  const file = fileData();
  try {
    await invoke("modeles_enregistrer", { name, file, replace: false }).catch(async (e) => {
      if (e !== "TM_MODELE_EXISTE") throw e;
      const replace = await ask(t("Un modèle « {0} » existe déjà. Le remplacer ?", name), {
        title: t("Typing Machine"),
        kind: "warning",
        okLabel: t("Remplacer"),
        cancelLabel: t("Annuler"),
      });
      if (!replace) return Promise.reject(null);
      await invoke("modeles_enregistrer", { name, file, replace: true });
    });
    setSaveStatus(t("Modèle « {0} » enregistré", name));
  } catch (e) {
    if (e !== null) alert(tMessage(e));
  }
}

/**
 * Fichier > Fermer (⌘W) : enregistre le document et ferme son onglet. Le
 * dernier est remplacé par une page vide.
 */
async function closeDocument() {
  if (docs.length === 1 && !guide && !currentPath && !hasText()) return; // aucun document à fermer
  if (await closeDoc(currentDoc)) focusText();
}

/** Fichier > Quitter (⌘Q) : quitte après enregistrement (voir « before-close »). */
function quitApp() {
  void invoke("quitter").catch(() => {});
}

/**
 * Ouvre une sauvegarde de sécurité comme un document sans nom ; le document
 * d'origine n'est pas modifié.
 */
async function openBackupCopy(path: string, label: string) {
  try {
    const file = await invoke<NativeFile>("ouvrir_sauvegarde", { path });
    if (!(await showUntitled(file))) return;
    setSaveStatus(t("Copie de la sauvegarde ({0}) : « Enregistrer sous… » pour la garder", label));
  } catch (e) {
    alert(tMessage(e));
  }
}

const backups = new Backups({ currentPath: () => currentPath, openCopy: openBackupCopy });
const uninstall = new Uninstall({
  prepare: async () => {
    await flush();
    return docs.some((d) => !d.path && !d.guide && (d !== currentDoc || hasText()));
  },
});

// --- Impression, PDF, export ---------------------------------------------------

/** Impression du système ; sur Mac, « PDF > Enregistrer au format PDF ». */
async function printDocument() {
  // Calcul immédiat des pages en attente.
  flushPagination(editor.view);
  // Notes de travail masquées pendant l'impression, sauf demande explicite ;
  // les pages sont recalculées sans elles.
  if (!includeNotes && !document.body.classList.contains("notes-out")) {
    document.body.classList.add("notes-out");
    refreshPagination(editor.view);
    await waitForLayout();
    window.addEventListener(
      "afterprint",
      () => {
        document.body.classList.remove("notes-out");
        refreshPagination(editor.view);
      },
      { once: true },
    );
  }
  if (pageSetup.pageless) {
    // Active la pagination pendant l'impression.
    forcePaged = true;
    applyPageSetup();
    refreshPagination(editor.view);
    await waitForLayout();
    window.addEventListener("afterprint", leavePages, { once: true });
  }
  try {
    await invoke("print_document");
  } catch {
    window.print();
  }
}

const EXPORTS: Record<"docx" | "odt" | "md" | "txt", { name: string; extensions: string[] }> = {
  docx: { name: t("Document Word"), extensions: ["docx"] },
  odt: { name: t("Document LibreOffice"), extensions: ["odt"] },
  md: { name: t("Markdown"), extensions: ["md"] },
  txt: { name: t("Texte brut"), extensions: ["txt"] },
};

/**
 * Export Word, LibreOffice, Markdown ou texte : tous les onglets, avec leur
 * titre.
 */
async function exportAs(kind: keyof typeof EXPORTS) {
  const filter = EXPORTS[kind];
  const chosen = await save({ filters: [filter], defaultPath: inSaveFolder(`${suggestedName()}.${filter.extensions[0]}`) });
  if (!chosen) return;
  const path = withExtension(chosen, filter.extensions[0]);
  try {
    await invoke("export_document", { path, file: fileData(), includeNotes });
    setSaveStatus(t("Exporté : {0}", fileName(path)));
  } catch (e) {
    alert(tMessage(e));
  }
}

/** Export EPUB : demande le titre et l'auteur, puis l'emplacement. */
async function exportEpub() {
  const dialog = $<HTMLDialogElement>("#epub-dialog");
  const title = $<HTMLInputElement>("#epub-title");
  const author = $<HTMLInputElement>("#epub-author");
  title.value = suggestedName();
  author.value = localStorage.getItem("tm.epubAuthor") ?? (authorName === t("Moi") ? "" : authorName);
  dialog.returnValue = "";
  dialog.showModal();
  title.select();
  const ok = await new Promise<boolean>((resolve) =>
    dialog.addEventListener("close", () => resolve(dialog.returnValue === "ok"), { once: true }),
  );
  if (!ok || !title.value.trim()) return;
  localStorage.setItem("tm.epubAuthor", author.value.trim());
  const chosen = await save({
    filters: [{ name: t("Livre numérique EPUB"), extensions: ["epub"] }],
    defaultPath: inSaveFolder(`${title.value.trim()}.epub`),
  });
  if (!chosen) return;
  const path = withExtension(chosen, "epub");
  try {
    await invoke("export_epub", { path, file: fileData(), title: title.value.trim(), author: author.value.trim(), includeNotes });
    setSaveStatus(t("Exporté : {0}", fileName(path)));
  } catch (e) {
    alert(tMessage(e));
  }
}

/** Tous les onglets à la suite, chacun sur une nouvelle page avec son titre. */
function printableAllTabs(): JSONContent {
  const content: JSONContent[] = [];
  tabs.flat().forEach(({ node, depth }, i) => {
    if (i > 0) content.push({ type: "pageBreak" });
    content.push({
      type: "heading",
      attrs: { level: depth + 1 },
      content: [{ type: "text", text: node.title, marks: [{ type: "bold" }] }],
    });
    content.push(...(tabs.documentOf(node).content ?? []));
  });
  return { type: "doc", content };
}

/** Choix du fichier PDF ; null en cas d'annulation. */
async function choosePdfPath(several: boolean): Promise<string | null> {
  const path = await save({
    filters: [{ name: "PDF", extensions: ["pdf"] }],
    defaultPath: inSaveFolder(several || tabs.count() === 1 ? `${suggestedName()}.pdf` : `${tabs.active().title}.pdf`),
  });
  return path ? withExtension(path, "pdf") : null;
}

/**
 * Export PDF avec Typst (par défaut). En cas d'échec : export depuis l'écran
 * (Mac, Windows) ou fenêtre d'impression (Linux).
 */
async function exportPdf(allTabs: boolean) {
  const several = allTabs && tabs.count() > 1;
  const path = await choosePdfPath(several);
  if (!path) return;
  await flush();
  const file = fileData();
  if (!several) {
    const active = tabs.active();
    file.tabs = [{ id: active.id, title: active.title, document: tabs.documentOf(active), children: [] }];
  }
  setSaveStatus(t("Création du PDF…"));
  try {
    await invoke("export_pdf_typst", { path, file, includeNotes });
    setSaveStatus(t("PDF enregistré : {0}", fileName(path)));
  } catch (e) {
    setSaveStatus("");
    if (canExportScreenPdf) {
      alert(t("{0}\nLe PDF va être fait à partir de l'écran.", tMessage(e)));
      await writeScreenPdf(path, several);
    } else {
      alert(t("{0}\nLa fenêtre d'impression va s'ouvrir : choisissez « Enregistrer au format PDF ».", tMessage(e)));
      printDocument();
    }
  }
}

/** L'export « tel qu'à l'écran » n'existe que sur Mac et Windows. */
const canExportScreenPdf = !isLinux;

/** Export PDF « tel qu'à l'écran » (Mac et Windows). */
async function exportScreenPdf(allTabs: boolean) {
  const several = allTabs && tabs.count() > 1;
  const path = await choosePdfPath(several);
  if (path) await writeScreenPdf(path, several);
}

/**
 * Écrit les feuilles affichées dans un PDF avec le moteur web. En cas d'échec,
 * passe par l'impression.
 */
async function writeScreenPdf(path: string, several: boolean) {
  await flush();
  busy = true;
  // Curseur et sélection retirés pendant l'export, puis rétablis.
  const saved = editor.state;
  const selection = saved.selection;
  editor.commands.blur();
  window.getSelection()?.removeAllRanges();
  const scroll = desk.scrollTop;
  let failure: unknown = null;
  try {
    if (several) {
      const doc = createDocument(printableAllTabs(), editor.schema);
      editor.view.updateState(EditorState.create({ doc, plugins: saved.plugins }));
    }
    await withPages(async () => {
      // Mode export : feuilles seules, en haut à gauche (styles.css).
      document.body.classList.add("exporting");
      // Notes de travail exclues, sauf demande explicite.
      document.body.classList.toggle("notes-out", !includeNotes);
      refreshPagination(editor.view);
      await waitForLayout();
      try {
        await invoke("export_pdf", { path, page: pageSetup, pages: pageCount || 1 });
      } finally {
        document.body.classList.remove("exporting", "notes-out");
      }
    });
    setSaveStatus(t("PDF enregistré : {0}", fileName(path)));
  } catch (e) {
    failure = e;
  } finally {
    if (several) editor.view.updateState(saved);
    busy = false;
    refreshPagination(editor.view);
    desk.scrollTop = scroll;
  }
  if (failure) {
    alert(t("{0}\nLa fenêtre d'impression va s'ouvrir : choisissez « Enregistrer au format PDF ».", failure));
    printDocument();
    return;
  }
  editor.chain().setTextSelection({ from: selection.from, to: selection.to }).focus().run();
}

function exportMenu(): MenuItem[] {
  const several = tabs.count() > 1;
  return [
    ...(several
      ? [
          { label: t("PDF, tous les onglets (.pdf)…"), action: () => exportPdf(true) },
          { label: t("PDF, onglet actuel (.pdf)…"), action: () => exportPdf(false) },
        ]
      : [{ label: t("PDF (.pdf)…"), action: () => exportPdf(false) }]),
    // Alternative : PDF produit par le moteur web, identique à l'écran.
    ...(canExportScreenPdf
      ? [{ label: t("PDF tel qu'à l'écran (.pdf)…"), action: () => exportScreenPdf(several) }]
      : []),
    { label: t("Word (.docx)…"), action: () => exportAs("docx") },
    { label: t("LibreOffice (.odt)…"), action: () => exportAs("odt") },
    { label: t("Livre numérique EPUB (.epub)…"), action: exportEpub },
    { label: t("Markdown (.md)…"), action: () => exportAs("md") },
    { label: t("Texte brut (.txt)…"), action: () => exportAs("txt") },
    SEP,
    {
      label: t("Inclure les notes de travail à l'export et à l'impression"),
      checked: includeNotes,
      action: () => {
        includeNotes = !includeNotes;
        document.body.classList.toggle("print-notes", includeNotes);
        setSaveStatus(includeNotes ? t("Les notes de travail seront incluses à l'export et à l'impression") : "");
      },
    },
  ];
}

// Met à jour les fichiers récents.
async function refreshRecent() {
  const session = await invoke<Session>("load_session").catch(() => null);
  recentFiles = session?.recent ?? [];
}

function recentMenu(): MenuItem[] {
  if (!recentFiles.length) return [{ label: t("Aucun fichier récent"), disabled: true }];
  return [
    ...recentFiles.map((path) => ({
      label: fileName(path),
      detail: shortFolder(path),
      title: path,
      action: () => openPath(path),
    })),
    SEP,
    { label: t("Vider la liste"), action: clearRecent },
  ];
}

/** Fichier > Documents ouverts. */
function openDocsMenu(): MenuItem[] {
  const labels = docLabels(docs);
  return [
    ...docs.map((doc, i) => ({ label: labels[i], checked: doc === currentDoc, action: () => void showDoc(doc).then(focusText) })),
    SEP,
    { label: t("Document suivant"), shortcut: "⌃⇥", disabled: docs.length < 2, action: () => stepDoc(1) },
    { label: t("Document précédent"), shortcut: "⌃⇧⇥", disabled: docs.length < 2, action: () => stepDoc(-1) },
  ];
}

/** Dossier d'un fichier, abrégé avec « ~ » : « ~/Documents/Roman ». */
function shortFolder(path: string) {
  const folder = path.slice(0, path.length - fileName(path).length).replace(/(.)[\\/]$/, "$1");
  return folder.replace(/^(\/Users\/[^/]+|\/home\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)(?=[\\/]|$)/, "~");
}

/** Vide la liste des fichiers récents, sans toucher aux fichiers. */
async function clearRecent() {
  await invoke("clear_recent").catch((e) => alert(tMessage(e)));
  await refreshRecent();
}

/**
 * Au lancement : dernier fichier s'il a disparu, ou raison de l'échec
 * d'ouverture.
 */
let missingFile: string | null = null;
let unreadable: string | null = null;

/** Indique pourquoi le dernier document n'est pas affiché. */
async function explainStart(openedFile: boolean) {
  const notice = prefs.get("conflictNotice", "");
  if (notice) {
    prefs.set("conflictNotice", "");
    alert(t("« {0} » avait été modifié par un autre programme quand Typing Machine s'est fermé. Vos dernières modifications sont gardées dans Fichier > Versions > Historique des versions de ce document.", fileName(notice)));
  }
  if (openedFile) return;
  if (unreadable) return alert(unreadable);
  if (!missingFile) return;
  const path = missingFile;
  const search = await ask(
    t("« {0} », le dernier document ouvert, est introuvable. Il a peut-être été déplacé, renommé ou supprimé, ou son disque n'est pas branché.\n\nIl était ici : {1}", fileName(path), path),
    { title: "Typing Machine", kind: "warning", okLabel: t("Chercher le fichier…"), cancelLabel: t("Continuer sans lui") },
  );
  if (search) await openFile();
}

/**
 * Au lancement : restaure les onglets de documents. Seul le document affiché
 * est lu.
 */
async function restoreSession() {
  try {
    const session = await invoke<Session>("load_session");
    missingFile = session.missingFile ?? null;
    recentFiles = session.recent ?? [];
    defaultStyles = session.defaultStyles ? normalizeStyles(session.defaultStyles) : null;
    // Georgia, ancienne police par défaut, est remplacée par Lexend.
    if (defaultStyles?.normal.fontFamily === OLD_DEFAULT_FONT) defaultStyles.normal.fontFamily = DEFAULT_STYLES.normal.fontFamily;
    // Migration unique : les styles par défaut en Lexend normal passent en
    // Lexend Light. Un choix ultérieur de « Regular » est respecté.
    if (!localStorage.getItem("tm.lexendLight")) {
      localStorage.setItem("tm.lexendLight", "1");
      if (defaultStyles?.normal.fontFamily === DEFAULT_FONT && !defaultStyles.normal.fontWeight) {
        defaultStyles.normal.fontWeight = DEFAULT_STYLES.normal.fontWeight;
      }
    }
    // Pas de confirmation d'enregistrement : le texte d'accueil n'appartient
    // pas à l'utilisateur.
    const saved = session.windows?.[appWindow.label];
    const opened = (saved?.docs ?? []).map((d) => newDoc(d.path ?? null, d.path ? undefined : (d.draft ?? "")));
    let first: OpenDoc | undefined = opened[saved?.active ?? 0] ?? opened[0];
    if (!saved) {
      // Session sans liste de documents (ancienne version ou premier
      // lancement) : dernier fichier, sinon ancien brouillon unique.
      if (session.lastFile) opened.push(newDoc(session.lastFile));
      opened.push(newDoc(null, ""));
      first = opened[0];
    } else missingFile = null;
    while (first) {
      const doc: OpenDoc = first;
      const file = doc.path
        ? await invoke<NativeFile>("open_document", { path: doc.path }).catch(async (e) => {
            const [exists] = await invoke<boolean[]>("paths_exist", { paths: [doc.path] }).catch(() => [true]);
            if (exists) unreadable ??= tMessage(e);
            else missingFile ??= doc.path;
            return null;
          })
        : await invoke<NativeFile | null>("load_draft", { id: doc.id }).catch(() => null);
      if (file) {
        // L'ancien brouillon n'est utilisé que s'il n'y a rien d'autre à
        // rouvrir.
        docs.splice(0, docs.length, ...(saved ? opened : [doc]));
        currentDoc = doc;
        doc.visit = ++visits;
        loadFile(file, doc.path);
        if (!doc.path) places.restore(docKey(doc) ?? "");
        return;
      }
      // Fichier déplacé ou supprimé : affiche un autre document.
      opened.splice(opened.indexOf(doc), 1);
      first = opened[0];
    }
    if (defaultStyles) setStyles(defaultStyles, false);
  } catch {
    // Aucune session (premier lancement) : garde le texte d'accueil.
  } finally {
    docsReady = true;
    docsChanged();
  }
}

/**
 * Fichiers ouverts depuis le système, au lancement ou ensuite. Chacun a son
 * onglet.
 */
async function openRequestedFiles(): Promise<boolean> {
  const paths = await invoke<string[]>("take_opened_files").catch(() => [] as string[]);
  for (const path of paths) await openPath(path);
  return paths.length > 0;
}

// --- Guide intégré -------------------------------------------------------------

function setGuide(state: boolean) {
  guide = state;
  currentDoc.guide = state;
  docsChanged();
  $("#guide-bar").hidden = !state;
  document.body.classList.toggle("guide", state);
  if (state) {
    $("#file-name").textContent = t("Guide de Typing Machine");
    $("#file-name").title = t("Guide intégré : rien n'y est enregistré");
    document.title = t("Guide — Typing Machine");
    void appWindow.setTitle(document.title).catch(() => {});
    setSaveStatus(GUIDE_STATUS);
  }
}

/** Ouvre le guide dans son onglet, à la présentation ou aux nouveautés. */
async function openGuide(news = false) {
  const known = docs.find((d) => d.guide);
  if (known) {
    if (!(await showDoc(known))) return;
  } else {
    let file: NativeFile;
    try {
      file = await invoke<NativeFile>("open_guide");
    } catch (e) {
      alert(tMessage(e));
      return;
    }
    if (!(await leaveCurrent())) return;
    placeNew();
    loadFile(file, null);
    setGuide(true);
  }
  // Le guide se consulte par ses onglets : affiche le panneau.
  setPanelVisible(true);
  const target = news
    ? tabs.roots.find((t) => t.title === "Nouveautés")
    : (tabs.roots.find((t) => t.title === "Présentation") ?? tabs.roots[0]);
  if (target) tabs.activate(target.id);
  editor.commands.focus("start");
}

/** Ferme le guide et réaffiche le document précédent. */
async function closeGuide() {
  if (guide && (await closeDoc(currentDoc))) focusText();
}

/**
 * Ouvre le guide au premier lancement, et ses nouveautés après une mise à jour,
 * sauf si l'application a été ouverte avec un fichier.
 */
async function showGuideIfNew(openedFile: boolean) {
  if (!("__TAURI_INTERNALS__" in window)) return;
  const version = await getVersion().catch(() => null);
  if (!version) return;
  const seen = prefs.get("guideVersion", "");
  prefs.set("guideVersion", version);
  if (seen === version || openedFile) return;
  await openGuide(seen !== "");
}

$("#guide-close").addEventListener("click", () => void closeGuide());

// Fermeture de la fenêtre : enregistre les modifications restantes.
window.addEventListener("beforeunload", () => {
  if (dirty) autosave();
});
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") flush();
});

// Entrée dans un champ valide le bouton principal. Par défaut, ce serait le
// premier bouton du formulaire, « Annuler ».
document.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" || e.defaultPrevented || e.isComposing) return;
  const field = e.target as HTMLElement;
  if (!(field instanceof HTMLInputElement) || field.type === "button") return;
  const primary = field.closest("dialog")?.querySelector<HTMLButtonElement>("form menu button.primary");
  if (!primary || primary.form !== field.form) return;
  e.preventDefault();
  primary.click();
});

// --- À propos ----

const aboutDialog = $<HTMLDialogElement>("#about-dialog");

/** Aide > À propos de Typing Machine (et menu de l'application sur Mac). */
async function openAbout() {
  if (aboutDialog.open) return;
  const version = await getVersion().catch(() => "");
  $("#about-version").textContent = version ? t("Version {0}", version) : "";
  $("#about-signature").textContent = SIGNATURE ? t("Créé par {0}", SIGNATURE) : "";
  aboutDialog.showModal();
}
aboutDialog.addEventListener("close", focusText);
$("#about-licences").addEventListener("click", async () => {
  aboutDialog.close();
  await openGuide(false);
  // Le guide est en français dans toutes les langues.
  const licences = guide && tabs.flat().find(({ node }) => node.title === "Licences");
  if (licences) tabs.activate(licences.node.id);
});
$("#about-news").addEventListener("click", () => {
  aboutDialog.close();
  void openGuide(true);
});
$("#about-project").addEventListener("click", () => {
  void invoke("open_link", { target: SITE || DEPOT }).catch((e) => alert(tMessage(e)));
});

const report = new ReportDialog();
$("#report-dialog").addEventListener("close", focusText);

// --- Coller depuis le menu, liste des raccourcis ---

function pasteFromMenu(plain: boolean) {
  return paste(editor, plain).catch((e) => setSaveStatus(t("Impossible de coller : {0}", tMessage(e))));
}

const showShortcuts = () => openShortcuts(MENUS);
$("#shortcuts-dialog").addEventListener("close", focusText);


const LINE_HEIGHTS: [string, string][] = [
  ["1", t("Simple")],
  ["1.15", "1,15"],
  ["1.5", "1,5"],
  ["2", t("Double")],
];

function lineHeightMenu(): MenuItem[] {
  const current = blockAttrs().lineHeight ?? null;
  return [
    ...LINE_HEIGHTS.map(([value, label]) => ({
      label,
      checked: current === value,
      action: () => chain().setBlockLineHeight(value).run(),
    })),
    SEP,
    {
      label: t("Celui du style ({0})", String(getStyle(styles, currentStyleKey()).lineHeight).replace(".", ",")),
      checked: current === null,
      action: () => chain().setBlockLineHeight(null).run(),
    },
  ];
}

function insertTable(rows: number, cols: number, withHeaderRow: boolean) {
  chain().insertTable({ rows, cols, withHeaderRow }).run();
}
$("#table-dialog").addEventListener("close", focusText);

function tableMenu(): MenuItem[] {
  return [
    { label: t("Insérer une ligne au-dessus"), action: () => chain().addRowBefore().run() },
    { label: t("Insérer une ligne en dessous"), action: () => chain().addRowAfter().run() },
    { label: t("Insérer une colonne à gauche"), action: () => chain().addColumnBefore().run() },
    { label: t("Insérer une colonne à droite"), action: () => chain().addColumnAfter().run() },
    SEP,
    { label: t("Supprimer la ligne"), action: () => chain().deleteRow().run() },
    { label: t("Supprimer la colonne"), action: () => chain().deleteColumn().run() },
    { label: t("Première ligne en en-tête"), action: () => chain().toggleHeaderRow().run() },
    SEP,
    { label: t("Supprimer le tableau"), action: () => chain().deleteTable().run() },
  ];
}

/**
 * « Annuler » a deux traductions selon le sens : défaire (Undo) et renoncer
 * (Cancel). Ici, défaire.
 */
const QUOTE_LABELS: [QuoteStyle, string][] = [
  ["french", t("Guillemets « français »")],
  ["english", t("Guillemets “anglais”")],
  ["german", t("Guillemets „allemands“")],
  ["tight", t("Guillemets «sans espaces»")],
];

function setTypographyOn(on: boolean) {
  typographyOn = on;
  prefs.set("typography", on ? "1" : "0");
}

function setQuoteStyle(style: QuoteStyle) {
  quoteStyle = style;
  prefs.set("quotes", style);
}

const specialChars = new SpecialChars(editor);
$("#chars-dialog").addEventListener("close", focusText);
$("#templates-dialog").addEventListener("close", focusText);

// « Annuler » a deux traductions selon le sens : défaire (Undo) et renoncer
// (Cancel). Ici, défaire.
const UNDO_LABEL = t("Annuler (⌘Z)").replace(/\s*[(（].*$/, "");

const MENUS: { label: string; items: () => MenuItem[] }[] = [
  {
    label: t("Fichier"),
    items: () => [
      { label: t("Nouveau document"), shortcut: "⌘N", action: newFile },
      { label: t("Nouveau à partir d'un modèle…"), action: () => void templates.open() },
      { label: t("Ouvrir…"), shortcut: "⌘O", action: openFile },
      { label: t("Ouvrir un dossier (wiki)…"), action: openWikiFolder },
      ...(wiki?.folder
        ? [
            { label: t("Aller à une page…"), shortcut: "⌘P", action: () => wiki?.quickOpen() },
            { label: t("Rechercher dans le dossier…"), shortcut: "⇧⌘F", action: () => wiki?.searchFolder() },
            { label: t("Nouvelle page du wiki…"), action: () => void wiki?.newPage() },
            { label: t("Fermer le dossier"), action: () => wiki?.close() },
          ]
        : []),
      { label: t("Fichiers récents"), submenu: recentMenu() },
      { label: t("Documents ouverts"), submenu: openDocsMenu() },
      SEP,
      { label: t("Enregistrer"), shortcut: "⌘S", action: saveFile },
      { label: t("Enregistrer sous…"), shortcut: "⇧⌘S", action: saveFileAs },
      { label: t("Enregistrer comme modèle…"), disabled: !!guide, action: () => void saveAsTemplate() },
      { label: t("Renommer…"), disabled: !!guide, action: () => void renameDocument() },
      { label: revealLabel(), disabled: !!guide || !currentPath, action: revealDocument },
      { label: t("Exporter"), submenu: exportMenu() },
      SEP,
      { label: t("Versions"), submenu: versionsMenu() },
      { label: t("Sauvegardes de sécurité…"), action: () => backups.openDialog() },
      SEP,
      { label: t("Mise en page…"), action: openPageDialog },
      { label: t("Imprimer…"), shortcut: wiki?.folder ? undefined : "⌘P", action: printDocument },
      SEP,
      { label: t("Réglages…"), action: () => openSettings() },
      SEP,
      { label: t("Fermer"), shortcut: "⌘W", action: closeDocument },
      { label: t("Quitter {0}", "Typing Machine"), shortcut: "⌘Q", action: quitApp },
    ],
  },
  {
    label: t("Édition"),
    items: () => [
      { label: UNDO_LABEL, shortcut: "⌘Z", disabled: !editor.can().undo(), action: () => chain().undo().run() },
      { label: t("Rétablir"), shortcut: "⇧⌘Z", disabled: !editor.can().redo(), action: () => chain().redo().run() },
      SEP,
      { label: t("Couper"), shortcut: "⌘X", disabled: editor.state.selection.empty, action: () => cutOrCopy(editor, "cut") },
      { label: t("Copier"), shortcut: "⌘C", disabled: editor.state.selection.empty, action: () => cutOrCopy(editor, "copy") },
      { label: t("Coller"), shortcut: "⌘V", action: () => pasteFromMenu(false) },
      { label: t("Coller sans mise en forme"), shortcut: "⇧⌘V", action: () => pasteFromMenu(true) },
      SEP,
      { label: t("Tout sélectionner"), shortcut: "⌘A", action: () => chain().selectAll().run() },
      SEP,
      { label: t("Rechercher et remplacer"), shortcut: "⌘F", action: openFind },
    ],
  },
  {
    label: t("Affichage"),
    items: () => [
      { label: t("Mode page"), checked: !pageSetup.pageless, action: () => setPageless(false) },
      { label: t("Sans pagination (défilement continu)"), checked: pageSetup.pageless, action: () => setPageless(true) },
      SEP,
      {
        label: t("Afficher le panneau de gauche"),
        shortcut: "⇧⌘O",
        checked: !sidePanel.hidden,
        action: () => setPanelVisible(sidePanel.hidden),
      },
      {
        label: t("Plan à côté du texte"),
        checked: planView.visible,
        disabled: guide,
        action: () => setPanelView(planView.visible ? "tabs" : "plan"),
      },
      { label: t("Afficher le nombre de mots"), checked: showWordBox, action: () => setShowWordBox(!showWordBox) },
      { label: t("Afficher les notes de travail"), checked: showNotes, action: () => setShowNotes(!showNotes) },
      {
        label: t("Afficher les commentaires résolus"),
        checked: !!commentsView?.showResolved,
        disabled: !commentsView?.resolvedCount && !commentsView?.showResolved,
        action: () => commentsView?.setShowResolved(!commentsView.showResolved),
      },
      SEP,
      { label: t("Plein écran"), shortcut: isMac ? "⌃⌘F" : "F11", checked: document.body.classList.contains("fullscreen"), action: toggleFullscreen },
      { label: t("Mode sans distraction"), shortcut: "⇧⌘D", checked: !!focusMode?.on, action: () => focusMode?.toggle() },
      SEP,
      {
        label: t("Thème"),
        submenu: [
          ...THEME_LABELS.map(([value, label]) => ({
            label,
            checked: themeChoice() === value,
            action: () => setTheme(value),
          })),
          SEP,
          { label: t("Garder la page blanche en mode sombre"), checked: keepPageLight(), action: () => setKeepPageLight(!keepPageLight()) },
        ],
      },
      { label: t("Langue"), submenu: languageMenu() },
      {
        label: t("Zoom"),
        submenu: [
          { label: t("Zoom avant"), shortcut: "⌘+", disabled: zoom >= ZOOM_STEPS.at(-1)!, action: () => stepZoom(1) },
          { label: t("Zoom arrière"), shortcut: "⌘-", disabled: zoom <= ZOOM_STEPS[0], action: () => stepZoom(-1) },
          { label: t("Taille réelle"), shortcut: "⌘0", action: () => stepZoom(0) },
          SEP,
          ...ZOOM_STEPS.map((z) => ({ label: `${z * 100} %`, checked: z === zoom, action: () => setZoom(z) })),
        ],
      },
    ],
  },
  {
    label: t("Insertion"),
    items: () => [
      { label: t("Image…"), action: () => imageInput.click() },
      { label: t("Tableau"), submenu: tableSizeMenu(insertTable) },
      { label: t("Lien…"), shortcut: "⌘K", action: openLinkDialog },
      { label: t("Ligne horizontale"), action: () => chain().setHorizontalRule().run() },
      { label: t("Saut de page"), shortcut: "⌘↩", action: () => chain().setPageBreak().run() },
      { label: t("Date du jour"), action: insertDate },
      { label: t("Caractères spéciaux…"), action: () => specialChars.open() },
      SEP,
      { label: t("Commentaire"), shortcut: "⌥⌘M", action: () => commentsView?.start() },
      { label: t("Notes de travail"), submenu: notesMenu() },
      { label: t("Note de bas de page"), shortcut: "⌥⌘F", action: insertFootnote },
      SEP,
      { label: t("Table des matières"), action: () => chain().insertTableOfContents().run() },
      { label: t("En-tête"), action: () => editMargin("header") },
      { label: t("Pied de page"), action: () => editMargin("footer") },
      SEP,
      { label: t("Onglet"), action: () => tabs.add({ afterId: tabs.activeId }) },
      { label: t("Onglet Post-it"), action: () => addPostitTab({ afterId: tabs.activeId }) },
      {
        label: t("Sous-onglet"),
        disabled: (tabs.find(tabs.activeId)?.depth ?? 0) >= MAX_TAB_LEVEL - 1,
        action: () => tabs.add({ parentId: tabs.activeId }),
      },
    ],
  },
  {
    label: t("Format"),
    items: () => [
      {
        label: t("Texte"),
        submenu: [
          { label: t("Gras"), shortcut: "⌘B", checked: editor.isActive("bold"), action: () => chain().toggleBold().run() },
          { label: t("Italique"), shortcut: "⌘I", checked: editor.isActive("italic"), action: () => chain().toggleItalic().run() },
          { label: t("Souligné"), shortcut: "⌘U", checked: editor.isActive("underline"), action: () => chain().toggleUnderline().run() },
          { label: t("Barré"), shortcut: "⇧⌘X", checked: editor.isActive("strike"), action: () => chain().toggleStrike().run() },
          { label: t("Exposant"), shortcut: "⌘.", checked: editor.isActive("superscript"), action: actions.superscript },
          { label: t("Indice"), shortcut: "⌘,", checked: editor.isActive("subscript"), action: actions.subscript },
          SEP,
          {
            label: t("Majuscules"),
            submenu: [
              { label: t("minuscules"), action: () => changeCase("lower") },
              { label: t("MAJUSCULES"), action: () => changeCase("upper") },
              { label: t("Majuscule À Chaque Mot"), action: () => changeCase("title") },
            ],
          },
        ],
      },
      { label: t("Polices…"), action: openToolbarFonts },
      { label: t("Styles"), submenu: styleMenu() },
      {
        label: t("Aligner et mettre en retrait"),
        submenu: [
          { label: t("À gauche"), shortcut: "⇧⌘L", action: actions.alignLeft },
          { label: t("Centré"), shortcut: "⇧⌘E", action: actions.alignCenter },
          { label: t("À droite"), shortcut: "⇧⌘R", action: actions.alignRight },
          { label: t("Justifié"), shortcut: "⇧⌘J", action: actions.alignJustify },
          SEP,
          { label: t("Augmenter le retrait"), shortcut: "Tab", action: actions.indent },
          { label: t("Diminuer le retrait"), shortcut: "⇧Tab", action: actions.outdent },
        ],
      },
      { label: t("Interligne"), submenu: lineHeightMenu() },
      {
        label: t("Listes"),
        submenu: [
          { label: t("Liste à puces"), shortcut: "⇧⌘8", checked: editor.isActive("bulletList"), action: actions.bulletList },
          { label: t("Liste numérotée"), shortcut: "⇧⌘7", checked: editor.isActive("orderedList"), action: actions.orderedList },
          { label: t("Cases à cocher"), shortcut: "⇧⌘9", checked: editor.isActive("taskList"), action: actions.taskList },
        ],
      },
      { label: t("Citation"), checked: editor.isActive("blockquote"), action: actions.blockquote },
      ...(editor.isActive("table") ? [{ label: t("Tableau"), submenu: tableMenu() }] : []),
      SEP,
      {
        label: t("Effacer la mise en forme"),
        submenu: [
          { label: t("De la sélection"), shortcut: "⌘\\", action: actions.clearFormat },
          { label: t("De tout l'onglet"), action: () => clearDocumentFormat(false) },
          { label: t("De tout le document (tous les onglets)"), disabled: tabs.count() < 2, action: () => clearDocumentFormat(true) },
        ],
      },
    ],
  },
  {
    label: t("Outils"),
    items: () => [
      { label: t("Nombre de mots…"), shortcut: "⇧⌘C", action: openCountDialog },
      { label: t("Objectifs d'écriture…"), action: () => openGoalsDialog() },
      { label: t("Statistiques d'écriture…"), action: () => statsView.open() },
      SEP,
      {
        label: t("Correcteur du système"),
        checked: spellcheckOn(),
        action: () => {
          setNativeSpellcheck(!nativeSpellcheck);
          applySpellcheck();
        },
      },
      {
        label: t("Correcteur Grammalecte"),
        submenu: grammar?.installed
          ? [
              { label: t("Vérifier pendant la frappe"), checked: grammar.enabled, action: () => grammar?.setEnabled(!grammar.enabled) },
              { label: t("Typographie (apostrophes, tirets…)"), checked: grammar.typography, action: () => grammar?.setTypography(!grammar.typography) },
              { label: t("Espaces insécables"), checked: grammar.nbsp, action: () => grammar?.setNbsp(!grammar.nbsp) },
              SEP,
              { label: t("Réglages du correcteur…"), action: () => void grammar?.openDialog() },
            ]
          : [{ label: t("Installer le correcteur…"), action: () => void grammar?.openDialog() }],
      },
      {
        label: t("Guillemets et tirets automatiques"),
        submenu: [
          {
            label: t("Remplacer pendant la frappe"),
            checked: typographyOn,
            action: () => setTypographyOn(!typographyOn),
          },
          SEP,
          ...QUOTE_LABELS.map(([style, label]) => ({
            label,
            checked: quoteStyle === style,
            disabled: !typographyOn,
            action: () => setQuoteStyle(style),
          })),
        ],
      },
      SEP,
      {
        label: t("Dictée vocale"),
        submenu: [
          dictation?.installed
            ? {
                label: dictation.listening ? t("Arrêter la dictée") : t("Commencer la dictée"),
                shortcut: DICTATION_SHORTCUT,
                action: () => dictation?.toggle(),
              }
            : { label: t("Installer la dictée…"), action: () => dictation?.openSettings() },
          { label: t("Réglages de la dictée…"), action: () => dictation?.openSettings() },
        ],
      },
      {
        label: t("Sons de machine à écrire"),
        submenu: [
          { label: t("Activer les sons"), checked: soundsEnabled(), action: () => setSoundsEnabled(!soundsEnabled()) },
          { label: t("Sonnette au retour à la ligne"), checked: soundsBell(), action: () => setSoundsBell(!soundsBell()) },
          SEP,
          ...VOLUME_LEVELS.map(([value, label]) => ({
            label: t("Volume {0}", label.toLowerCase()),
            checked: soundsVolume() === value,
            action: () => setSoundsVolume(value),
          })),
        ],
      },
      SEP,
      { label: t("Suggestions"), submenu: suggestionsMenu() },
    ],
  },
  {
    label: t("Aide"),
    items: () => [
      { label: t("Guide de Typing Machine"), action: () => openGuide(false) },
      { label: t("Raccourcis clavier"), shortcut: "⌘/", action: showShortcuts },
      { label: t("Nouveautés"), action: () => openGuide(true) },
      ...(guide ? [{ label: t("Fermer le guide"), action: closeGuide }] : []),
      SEP,
      { label: t("Rechercher des mises à jour…"), action: () => updateApp(true) },
      { label: t("Signaler un problème…"), action: () => void report.open() },
      { label: t("Préparer la désinstallation…"), action: () => void uninstall.openDialog() },
      SEP,
      { label: t("À propos de {0}", "Typing Machine"), action: () => void openAbout() },
    ],
  },
];
setupMenubar($("#menubar"), MENUS);

// --- Correcteur orthographique --------------------------------------------

/** Correcteur du système activé (Outils > Correcteur orthographique). */
let nativeSpellcheck = prefs.get("spellcheck", "1") === "1";

function setNativeSpellcheck(on: boolean) {
  nativeSpellcheck = on;
  prefs.set("spellcheck", on ? "1" : "0");
}

function spellcheckOn() {
  return nativeSpellcheck;
}

/**
 * Active ou désactive le correcteur du système (désactivé quand Grammalecte est
 * actif).
 */
function applySpellcheck() {
  const dom = editor.view.dom as HTMLElement;
  const on = nativeSpellcheck && !grammar?.enabled;
  toolbar.querySelector('[data-action="spellcheck"]')?.classList.toggle("active", nativeSpellcheck || !!grammar?.enabled);
  if (dom.spellcheck === on) return;
  dom.spellcheck = on;
  // Force le moteur web à recalculer les soulignements.
  if (editor.isFocused) {
    dom.blur();
    editor.commands.focus();
  }
}

/**
 * Bouton « ABC » : bascule Grammalecte s'il est installé, sinon le correcteur
 * du système.
 */
function toggleSpellcheck() {
  if (grammar?.installed) grammar.setEnabled(!grammar.enabled);
  else setNativeSpellcheck(!nativeSpellcheck);
  applySpellcheck();
  editor.commands.focus();
}

// --- Barre d'outils ---------------------------------------------------------

const toolbar = $<HTMLElement>("#toolbar");
const blockButton = $<HTMLButtonElement>("#block-style");
const blockButtonName = $<HTMLElement>("#block-style-name");
const fontButton = $<HTMLButtonElement>("#font-button");
const fontName = $<HTMLElement>("#font-name");
const fontSizeInput = $<HTMLInputElement>("#font-size");
const textColor = $<HTMLInputElement>("#text-color");
const highlightColor = $<HTMLInputElement>("#highlight-color");
const linkDialog = $<HTMLDialogElement>("#link-dialog");
const linkUrl = $<HTMLInputElement>("#link-url");
const imageInput = $<HTMLInputElement>("#image-file");
const tableTools = $<HTMLElement>("#table-tools");
setupToolbarOverflow(toolbar);

const blockAttrs = () =>
  editor.isActive("heading") ? editor.getAttributes("heading") : editor.getAttributes("paragraph");

/** Taille du texte sous le curseur, en points (celle du style par défaut). */
function currentFontSize() {
  const size = parseFloat(editor.getAttributes("textStyle").fontSize ?? "");
  if (Number.isFinite(size)) return size;
  const char = currentCharStyle();
  const custom = char ? findCustom(styles, customRef(char)) : undefined;
  return custom ? custom.style.fontSize : getStyle(styles, currentStyleKey()).fontSize;
}

/**
 * Efface la mise en forme de l'onglet affiché ou de tous les onglets. Annulable
 * onglet par onglet.
 */
async function clearDocumentFormat(allTabs: boolean) {
  const what = allTabs ? t("de tous les onglets") : t("de tout l'onglet");
  const ok = await confirmDialog(
    t("Effacer la mise en forme {0} ? Le texte reprend le style « Texte normal » ; les titres restent des titres. Annuler (⌘Z) la rétablit.", what),
    t("Effacer"),
  );
  if (!ok) return;
  const tr = clearAllFormatting(editor.state);
  if (tr) editor.view.dispatch(tr);
  const others = allTabs ? tabs.updateHidden(clearAllFormatting) : 0;
  if (others) markDirty();
  editor.commands.focus();
}

function setFontSize(size: number) {
  const clean = Math.round(Math.min(400, Math.max(1, size)) * 2) / 2;
  chain().setFontSize(`${clean}pt`).run();
}

const actions: Record<string, () => unknown> = {
  undo: () => chain().undo().run(),
  redo: () => chain().redo().run(),
  print: printDocument,
  dictation: () => dictation?.toggle(),
  bold: () => chain().toggleBold().run(),
  italic: () => chain().toggleItalic().run(),
  underline: () => chain().toggleUnderline().run(),
  strike: () => chain().toggleStrike().run(),
  superscript: () => chain().unsetSubscript().toggleSuperscript().run(),
  subscript: () => chain().unsetSuperscript().toggleSubscript().run(),
  link: openLinkDialog,
  // Conserve les liens, commentaires, notes de travail et suggestions
  // (clear-format.ts).
  clearFormat: () => chain().command(({ tr, state }) => clearSelectionFormatting(state, tr)).run(),
  comment: () => commentsView?.start(),
  note: () => toggleNote(),
  alignLeft: () => chain().setTextAlign("left").run(),
  alignCenter: () => chain().setTextAlign("center").run(),
  alignRight: () => chain().setTextAlign("right").run(),
  alignJustify: () => chain().setTextAlign("justify").run(),
  indent: () => chain().indent().run(),
  outdent: () => chain().outdent().run(),
  bulletList: () => chain().toggleBulletList().run(),
  orderedList: () => chain().toggleOrderedList().run(),
  taskList: () => chain().toggleTaskList().run(),
  blockquote: () => chain().toggleBlockquote().run(),
  image: () => imageInput.click(),
  rowAfter: () => chain().addRowAfter().run(),
  colAfter: () => chain().addColumnAfter().run(),
  find: openFind,
  spellcheck: toggleSpellcheck,
  sizeDown: () => setFontSize(currentFontSize() - 1),
  sizeUp: () => setFontSize(currentFontSize() + 1),
};

// Mise en page : affichage, format, orientation, marges (en cm), numéros.
const pageDialog = $<HTMLDialogElement>("#page-dialog");
const pageForm = pageDialog.querySelector("form")!;
const field = (name: string) => pageForm.elements.namedItem(name) as HTMLInputElement;
const SIDES = ["top", "bottom", "left", "right"] as const;

/** Marges par défaut de chaque format (cm). */
const usualMargin = (size: string) => (size === "Pocket" ? "1.5" : ["A5", "Digest", "Trade"].includes(size) ? "2" : "2.54");
let sizeBefore = "";

/** Affiche les dimensions (format personnalisé) ou l'orientation. */
function showPageSizeFields() {
  const custom = field("size").value === "Custom";
  $("#page-custom").hidden = !custom;
  $("#page-orientation").hidden = custom;
}

field("size").addEventListener("change", () => {
  const size = field("size").value;
  // Les marges suivent le format tant qu'elles n'ont pas été modifiées.
  if (size !== "Custom" && SIDES.every((s) => field(s).value === usualMargin(sizeBefore))) {
    for (const side of SIDES) field(side).value = usualMargin(size);
  }
  if (size !== "Custom") sizeBefore = size;
  showPageSizeFields();
});

/** Lit un nombre avec virgule ou point ; `fallback` s'il est invalide. */
function numberIn(name: string, fallback: number) {
  const value = parseFloat(field(name).value.replace(",", "."));
  return Number.isFinite(value) ? value : fallback;
}

function openPageDialog() {
  field("size").value = pageSetup.size;
  sizeBefore = pageSetup.size;
  // Le format personnalisé part des dimensions actuelles.
  const mm = pageSizeMm(pageSetup);
  field("customWidth").value = String(+(mm.width / 10).toFixed(2));
  field("customHeight").value = String(+(mm.height / 10).toFixed(2));
  field("firstPageNumber").value = String(pageSetup.firstPageNumber);
  showPageSizeFields();
  for (const radio of pageForm.querySelectorAll<HTMLInputElement>('[name="orientation"]')) {
    radio.checked = radio.value === (pageSetup.landscape ? "landscape" : "portrait");
  }
  for (const radio of pageForm.querySelectorAll<HTMLInputElement>('[name="mode"]')) {
    radio.checked = radio.value === (pageSetup.pageless ? "pageless" : "pages");
  }
  for (const side of SIDES) field(side).value = String(+(pageSetup.margins[side] / 10).toFixed(2));
  field("pageNumbers").checked = pageSetup.pageNumbers;
  field("header").value = pageSetup.header ?? "";
  field("footer").value = pageSetup.footer ?? "";
  field("differentFirstPage").checked = !!pageSetup.differentFirstPage;
  pageDialog.returnValue = "";
  pageDialog.showModal();
}

pageDialog.addEventListener("close", () => {
  focusText();
  if (pageDialog.returnValue !== "ok") return;
  const size = field("size").value as PageSetup["size"];
  // Format personnalisé : petit côté en premier, orientation paysage si la page
  // est plus large que haute.
  const now = pageSizeMm(pageSetup);
  const width = clampSide(numberIn("customWidth", now.width / 10) * 10);
  const height = clampSide(numberIn("customHeight", now.height / 10) * 10);
  const custom = size === "Custom";
  const format = {
    size,
    customWidth: custom ? Math.min(width, height) : pageSetup.customWidth,
    customHeight: custom ? Math.max(width, height) : pageSetup.customHeight,
    landscape: custom
      ? width > height
      : pageForm.querySelector<HTMLInputElement>('[name="orientation"]:checked')?.value === "landscape",
  };
  // Marges de 0 à 10 cm (champ vide : valeur inchangée), en laissant au moins 3
  // cm au texte.
  const page = pageSizeMm(format);
  const pair = (a: (typeof SIDES)[number], b: (typeof SIDES)[number], side: number) => {
    const read = (s: (typeof SIDES)[number]) => Math.min(100, Math.max(0, numberIn(s, pageSetup.margins[s] / 10) * 10));
    const [x, y] = [read(a), read(b)];
    const shrink = Math.min(1, (side - 30) / (x + y || 1));
    return shrink === 1 ? [x, y] : [x, y].map((m) => Math.floor(m * shrink * 10) / 10);
  };
  const [top, bottom] = pair("top", "bottom", page.height);
  const [left, right] = pair("left", "right", page.width);
  setPageSetup({
    ...format,
    margins: { top, bottom, left, right },
    pageNumbers: field("pageNumbers").checked,
    firstPageNumber: Math.min(9999, Math.max(0, Math.round(numberIn("firstPageNumber", pageSetup.firstPageNumber)))),
    header: field("header").value.replace(/\s+$/, ""),
    footer: field("footer").value.replace(/\s+$/, ""),
    differentFirstPage: field("differentFirstPage").checked,
    pageless: pageForm.querySelector<HTMLInputElement>('[name="mode"]:checked')?.value === "pageless",
  });
});

imageInput.addEventListener("change", () => {
  const file = imageInput.files?.[0];
  if (file) insertImageFile(file);
  imageInput.value = "";
});

// Les boutons ne prennent pas le focus : le curseur reste dans le texte.
toolbar.addEventListener("mousedown", (event) => {
  if ((event.target as HTMLElement).closest("button")) event.preventDefault();
});

toolbar.addEventListener("click", (event) => {
  const button = (event.target as HTMLElement).closest("button");
  const action = button?.dataset.action;
  if (action === "lineHeight") popup(button!, lineHeightMenu());
  else if (action === "table") popup(button!, tableSizeMenu(insertTable));
  else if (action === "tableMenu") popup(button!, tableMenu());
  else if (action && actions[action]) actions[action]();
});

blockButton.addEventListener("mousedown", (e) => {
  // Le curseur reste dans le texte.
  e.preventDefault();
  if (isMenuOpen()) return closeMenus();
  popup(blockButton, toolbarStyleMenu(), { root: blockButton, className: "style-menu" });
});

/** Police et graisse du style sous le curseur. */
function styleFontAt(): FontChoice {
  const key = currentStyleKey();
  const char = currentCharStyle();
  const charStyle = char ? findCustom(styles, customRef(char))?.style : undefined;
  const base = getStyle(styles, key);
  return {
    family: charStyle?.fontFamily ?? fontOf(styles, key),
    weight: charStyle ? weightOf(charStyle) : weightOf(base),
  };
}

/** Police et graisse du texte sous le curseur. */
function currentFont(): FontChoice {
  const style = editor.getAttributes("textStyle");
  const fromStyle = styleFontAt();
  const family = style.fontFamily ? String(style.fontFamily).replace(/["']/g, "") : fromStyle.family;
  const weight = style.fontWeight ? Number(style.fontWeight) : editor.isActive("bold") ? 700 : fromStyle.weight;
  return { family, weight, italic: editor.isActive("italic") };
}

/** Applique une police et une graisse éventuelle à la sélection. */
function chooseFont(choice: FontChoice) {
  const fromStyle = styleFontAt();
  let c = chain();
  // Police identique à celle du style : retire la mise en forme directe.
  c = choice.family === fromStyle.family ? c.unsetFontFamily() : c.setFontFamily(choice.family);
  if (choice.weight) {
    c = c.unsetBold().setFontWeight(choice.weight === fromStyle.weight ? null : String(choice.weight));
    c = choice.italic ? c.setItalic() : c.unsetItalic();
  } else {
    c = c.setFontWeight(null);
  }
  c.run();
}

const openToolbarFonts = () => openFontPicker(fontButton, currentFont(), chooseFont);
fontButton.addEventListener("mousedown", (e) => e.preventDefault());
fontButton.addEventListener("click", openToolbarFonts);

fontSizeInput.addEventListener("keydown", (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    const size = parseFloat(fontSizeInput.value.replace(",", "."));
    if (Number.isFinite(size)) setFontSize(size);
    else editor.commands.focus();
  } else if (event.key === "Escape") {
    editor.commands.focus();
  }
});
fontSizeInput.addEventListener("focus", () => fontSizeInput.select());

textColor.addEventListener("change", () => chain().setColor(textColor.value).run());
highlightColor.addEventListener("change", () =>
  chain().setHighlight({ color: highlightColor.value }).run(),
);

// Fenêtre « Lien » : adresse, ou choix d'un onglet, d'un titre, d'un document ;
// affichage en étiquette en option. L'ouverture des liens est dans links.ts.
const linkTarget = $<HTMLSelectElement>("#link-target");
const linkHint = $<HTMLElement>("#link-hint");
const linkChip = $<HTMLInputElement>("#link-chip");
const linkColors = $<HTMLElement>("#link-colors");
let linkChipColor = chipColor(prefs.get("chipColor", "")) ?? CHIP_COLORS[6][0];
/** Texte inséré sans sélection : nom de l'onglet, du titre ou du fichier. */
let linkLabel = "";

function renderChipColors() {
  linkColors.replaceChildren();
  for (const [color, name] of CHIP_COLORS) {
    const swatch = document.createElement("button");
    swatch.type = "button";
    swatch.className = "chip-swatch";
    swatch.title = name;
    swatch.dataset.color = color;
    swatch.setAttribute("role", "radio");
    swatch.style.setProperty("--chip", color);
    swatch.style.setProperty("--chip-ink", chipInk(color));
    swatch.textContent = "a";
    swatch.addEventListener("click", () => setLinkChipColor(color));
    linkColors.append(swatch);
  }
  const custom = document.createElement("input");
  custom.type = "color";
  custom.className = "chip-custom";
  custom.title = t("Autre couleur");
  custom.value = linkChipColor;
  custom.addEventListener("input", () => setLinkChipColor(custom.value));
  linkColors.append(custom);
  markLinkChip();
}

function setLinkChipColor(color: string) {
  linkChipColor = chipColor(color) ?? linkChipColor;
  linkChip.checked = true;
  markLinkChip();
}

function markLinkChip() {
  for (const swatch of linkColors.querySelectorAll<HTMLElement>(".chip-swatch")) {
    swatch.setAttribute("aria-checked", String(swatch.dataset.color === linkChipColor));
  }
  linkColors.classList.toggle("off", !linkChip.checked);
  const custom = linkColors.querySelector<HTMLInputElement>(".chip-custom");
  if (custom && custom.value !== linkChipColor) custom.value = linkChipColor;
}
linkChip.addEventListener("change", markLinkChip);

/** Liste « Aller à un onglet ou un titre… ». */
function renderLinkTargets() {
  linkTarget.replaceChildren(new Option(t("Aller à un onglet ou un titre…"), ""));
  const several = tabs.count() > 1;
  for (const th of links?.targets() ?? []) {
    if (!th.title || (th.kind === "tab" && !several)) continue;
    const pad = "\u00a0\u00a0\u00a0".repeat(th.kind === "tab" ? th.level : (several ? th.level : th.level - 1));
    const label = th.kind === "tab" ? t("{0}▸ Onglet « {1} »", pad, th.title) : `${pad}${th.title}`;
    const option = new Option(label, anchorHref(th.title));
    option.dataset.title = th.title;
    linkTarget.append(option);
  }
  linkTarget.disabled = linkTarget.options.length === 1;
}

/** Description de la cible, sous l'adresse. */
function refreshLinkHint() {
  const href = normalizeTyped(linkUrl.value);
  if (!href) {
    linkHint.textContent = t("Une adresse web, un onglet ou un titre de ce document, ou un autre document.");
    linkHint.classList.remove("warning");
    return;
  }
  const info = links!.describe(href);
  const kind = linkKind(href);
  const what = kind === "web" ? t("Page web") : kind === "anchor" ? t("Dans ce document") : t("Document");
  linkHint.textContent = info.broken ? `${what} : ${info.text} (introuvable)` : `${what} : ${info.text}`;
  linkHint.classList.toggle("warning", info.broken);
  if (kind === "file" && !currentPath && !/^([a-z]:[\\/]|[\\/])/i.test(href)) {
    linkHint.textContent += t(" — enregistrez d'abord ce document pour que le lien fonctionne.");
    linkHint.classList.add("warning");
  }
}

linkUrl.addEventListener("input", () => {
  linkLabel = "";
  linkTarget.value = "";
  refreshLinkHint();
});
linkTarget.addEventListener("change", () => {
  const option = linkTarget.selectedOptions[0];
  if (!option?.value) return;
  linkUrl.value = option.value;
  linkLabel = option.dataset.title ?? "";
  refreshLinkHint();
});
$("#link-file").addEventListener("click", async () => {
  const folder = currentPath ? currentPath.replace(/[\\/][^\\/]*$/, "") : saveFolder();
  const path = await open({ multiple: false, defaultPath: folder || undefined, title: t("Lien vers un document") });
  if (typeof path !== "string") return;
  linkUrl.value = relativePath(path, currentPath);
  linkLabel = baseName(path).replace(/\.[^.]+$/, "");
  linkTarget.value = "";
  refreshLinkHint();
});

function openLinkDialog() {
  const attrs = editor.getAttributes("link");
  linkUrl.value = attrs.href ?? "";
  linkLabel = "";
  linkChip.checked = !!chipColor(attrs.chip);
  if (linkChip.checked) linkChipColor = chipColor(attrs.chip)!;
  renderChipColors();
  renderLinkTargets();
  refreshLinkHint();
  linkDialog.returnValue = "";
  linkDialog.showModal();
  linkUrl.select();
}

// Le moteur web rend le focus au bouton après la fermeture : attendre avant de
// revenir au texte.
linkDialog.addEventListener("close", () => setTimeout(applyLinkDialog));

function applyLinkDialog() {
  const choice = linkDialog.returnValue;
  // Complète l'adresse : « exemple.fr » → « https://exemple.fr ».
  const href = normalizeTyped(linkUrl.value);
  const chip = linkChip.checked ? chipColor(linkChipColor) : null;
  if (chip) prefs.set("chipColor", chip);
  if (choice === "remove") {
    chain().extendMarkRange("link").unsetLink().run();
  } else if (choice === "ok" && href) {
    const attrs = { href, chip } as { href: string };
    const { empty } = editor.state.selection;
    if (empty && !editor.isActive("link")) {
      const text = linkLabel || href.replace(/^mailto:/i, "");
      chain()
        .insertContent({ type: "text", text, marks: [{ type: "link", attrs }] })
        .unsetMark("link")
        .run();
    } else {
      chain().extendMarkRange("link").setLink(attrs).run();
    }
  } else {
    editor.commands.focus();
  }
}

const TOGGLES = ["bold", "italic", "underline", "link", "bulletList", "orderedList", "taskList"];

function refreshToolbar() {
  for (const name of TOGGLES) {
    toolbar
      .querySelector(`[data-action="${name}"]`)
      ?.classList.toggle("active", editor.isActive(name));
  }
  for (const align of ["left", "center", "right", "justify"]) {
    const name = `align${align[0].toUpperCase()}${align.slice(1)}`;
    toolbar
      .querySelector(`[data-action="${name}"]`)
      ?.classList.toggle("active", editor.isActive({ textAlign: align }));
  }
  toolbar.querySelector('[data-action="note"]')?.classList.toggle("active", editor.isActive("annotation"));
  toolbar.querySelector('[data-action="dictation"]')?.classList.toggle("active", !!dictation?.listening);
  tableTools.hidden = !editor.isActive("table");
  toolbar.querySelector('[data-action="undo"]')?.toggleAttribute("disabled", !editor.can().undo());
  toolbar.querySelector('[data-action="redo"]')?.toggleAttribute("disabled", !editor.can().redo());

  const key = currentStyleKey();
  // Un style de caractère est prioritaire sur le style du paragraphe.
  const char = currentCharStyle();
  const shown: StyleRef = char && styles.custom.some((c) => c.id === char) ? customRef(char) : key;
  if (blockButton.dataset.value !== shown) {
    blockButton.dataset.value = shown;
    renderStyleSelect();
  }

  const font = currentFont();
  fontName.textContent = choiceLabel({ family: font.family, weight: font.weight });
  fontButton.style.fontFamily = cssFamily(font.family);
  if (document.activeElement !== fontSizeInput) {
    fontSizeInput.value = String(currentFontSize()).replace(".", ",");
  }
}

window.addEventListener("keydown", (event) => {
  if (!(event.metaKey || event.ctrlKey)) return;
  // Sous Windows, AltGr équivaut à Ctrl+Alt : AltGr+0 (@), AltGr+3 (#)… doivent
  // insérer le caractère.
  if (event.getModifierState("AltGraph")) return;
  // ⌃⇥ : document suivant.
  if (event.key === "Tab" && event.ctrlKey && !event.altKey && !event.metaKey) {
    event.preventDefault();
    if (docs.length > 1 && !document.querySelector("dialog[open]")) stepDoc(event.shiftKey ? -1 : 1);
    return;
  }
  const key = event.key.toLowerCase();
  // ⌘⌥0 : texte normal ; ⌘⌥1 à 5 : titres 1 à 5 ; ⌘⌥6 : « Titre ».
  if (event.altKey && /^Digit[0-6]$/.test(event.code)) {
    event.preventDefault();
    const n = Number(event.code.slice(5));
    applyStyle(n === 0 ? "normal" : n === 6 ? "title" : styleOfLevel(n + 1));
    return;
  }
  if (event.code === "KeyX" && event.altKey && event.shiftKey) {
    event.preventDefault();
    setSuggesting(!suggesting);
    return;
  }
  if (event.code === "KeyF" && event.altKey && !event.shiftKey) {
    event.preventDefault();
    insertFootnote();
    return;
  }
  if (event.code === "KeyN" && event.altKey && !event.shiftKey) {
    event.preventDefault();
    toggleNote();
    return;
  }
  // ⌥⌘P : démarre ou arrête la dictée.
  if (event.code === "KeyP" && event.altKey && !event.shiftKey) {
    event.preventDefault();
    void dictation?.toggle();
    return;
  }
  if (event.code === "KeyM" && event.altKey && !event.shiftKey) {
    event.preventDefault();
    commentsView?.start();
    return;
  }
  if (event.code === "KeyD" && event.shiftKey && !event.altKey) {
    event.preventDefault();
    void focusMode?.toggle();
    return;
  }
  // ⌃⌘F : plein écran.
  if (event.code === "KeyF" && event.ctrlKey && event.metaKey) {
    event.preventDefault();
    void toggleFullscreen();
    return;
  }
  // ⌥⌘S : enregistre une version ; ⌥⇧⌘H : historique des versions.
  if (event.code === "KeyS" && event.altKey && !event.shiftKey) {
    event.preventDefault();
    void saveVersionNow();
    return;
  }
  if (event.code === "KeyH" && event.altKey && event.shiftKey) {
    event.preventDefault();
    setHistoryVisible(historyPanel.hidden);
    return;
  }
  // Zoom. « 0 » est identifié par sa position (« à » sur un clavier français).
  // « = » : touche « + » sans Maj.
  if (!event.altKey) {
    const step = key === "+" || key === "=" ? 1 : key === "-" ? -1 : !event.shiftKey && /^(Digit|Numpad)0$/.test(event.code) ? 0 : null;
    if (step !== null) {
      event.preventDefault();
      stepZoom(step);
      return;
    }
  }
  if (key === "s") {
    event.preventDefault();
    if (event.shiftKey) saveFileAs();
    else saveFile();
  } else if (key === "p" && !event.shiftKey) {
    event.preventDefault();
    // ⌘P dans un dossier wiki : recherche d'une page.
    if (wiki?.folder) wiki.quickOpen();
    else printDocument();
  } else if (key === "n" && !event.shiftKey) {
    event.preventDefault();
    newFile();
  } else if (key === "w" && !event.shiftKey) {
    // Sur Mac, ⌘W et ⌘Q sont gérés par le menu système (src-tauri/src/lib.rs).
    event.preventDefault();
    void closeDocument();
  } else if (key === "q" && !event.shiftKey) {
    event.preventDefault();
    quitApp();
  } else if (key === "o" && event.shiftKey) {
    event.preventDefault();
    setPanelVisible(sidePanel.hidden);
  } else if (key === "o") {
    event.preventDefault();
    openFile();
  } else if (key === "f" && event.shiftKey && wiki?.folder) {
    // ⇧⌘F dans un dossier wiki : recherche dans toutes les pages.
    event.preventDefault();
    wiki.searchFolder();
  } else if (key === "f") {
    event.preventDefault();
    openFind();
  } else if (key === "c" && event.shiftKey) {
    event.preventDefault();
    openCountDialog();
  } else if (key === "k") {
    event.preventDefault();
    openLinkDialog();
  } else if (key === "v" && event.shiftKey && !event.altKey) {
    event.preventDefault();
    void pasteFromMenu(true);
  } else if (event.key === "/") {
    event.preventDefault();
    showShortcuts();
  } else if (event.key === "\\") {
    event.preventDefault();
    actions.clearFormat();
  } else if (event.shiftKey && (event.key === ">" || event.key === ".")) {
    event.preventDefault();
    actions.sizeUp();
  } else if (event.shiftKey && (event.key === "<" || event.key === ",")) {
    event.preventDefault();
    actions.sizeDown();
  }
});

// Un clic sous la dernière page place le curseur à la fin.
desk.addEventListener("mousedown", (event) => {
  if (event.target === desk) {
    event.preventDefault();
    editor.commands.focus("end");
  }
});

window.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closeMenus();
});

// F11 : plein écran (Windows).
window.addEventListener("keydown", (event) => {
  if (event.key === "F11") {
    event.preventDefault();
    void toggleFullscreen();
  }
});
// Met à jour la coche après une sortie du plein écran par le système.
window.addEventListener("resize", () =>
  void isFullscreen().then((on) => document.body.classList.toggle("fullscreen", on)),
);

// --- Commentaires dans la marge, mode sans distraction ------------------------------

commentsView = new CommentsView(editor, paper, desk, {
  author: () => authorName,
  // La marge des commentaires apparaît ou disparaît : recalcul du zoom affiché.
  onLayoutChange: () => setZoom(zoom),
});

focusMode = new FocusMode({
  scroller: desk,
  onChange: () => {
    applyPageSetup();
    refreshPagination(editor.view);
    commentsView?.schedule();
    editor.commands.focus();
  },
  redraw: () => editor.view.dispatch(editor.state.tr.setMeta("addToHistory", false)),
  words: () => plural(tabStats.words, "mot"),
  caretTop: () => {
    try {
      return editor.view.coordsAtPos(editor.state.selection.head).top;
    } catch {
      return null;
    }
  },
});

// --- Notes de bas de page ---------------------------------------------------------

notesView = new NotesView(editor, paper, isPageless);

// Correcteur Grammalecte (module optionnel, grammar.ts). Son activation
// désactive le correcteur du système, pour éviter un double soulignement.
grammar = new Grammar(
  () => editor,
  () => applySpellcheck(),
);
grammar.bindDialog();
void grammar.init();

// Dictée vocale (module optionnel, dictation.ts).
dictation = new Dictation(
  () => editor,
  () => refreshToolbar(),
  (text) => setSaveStatus(text),
  (text) => alert(text),
);

function insertFootnote() {
  const before = collectNotes(editor.state.doc).length;
  chain().insertFootnote().run();
  // Nouvelle note : celle dont le numéro précède le curseur.
  const pos = editor.state.selection.from - 1;
  const index = collectNotes(editor.state.doc).findIndex((n) => n.pos === pos);
  notesView?.focus(index >= 0 ? index : before);
}

// --- Notes de travail ---------------------------------------------------------------
// Texte privé dans le document (extensions/annotations.ts), exclu des exports,
// de l'impression et du comptage, sauf si « Inclure les notes » est coché.

let showNotes = prefs.get("showNotes", "1") === "1";
/** Non mémorisé : les notes sont exclues par défaut à chaque lancement. */
let includeNotes = false;
document.body.classList.toggle("notes-hidden", !showNotes);

function setShowNotes(on: boolean) {
  showNotes = on;
  prefs.set("showNotes", on ? "1" : "0");
  document.body.classList.toggle("notes-hidden", !on);
  refreshPagination(editor.view);
}

/**
 * Crée une note (sélection ou texte à venir), ou convertit la note sous le
 * curseur en texte.
 */
function toggleNote() {
  if (!showNotes) setShowNotes(true);
  chain().toggleAnnotation().run();
}

function goToNote(from: number, to: number) {
  if (!showNotes) setShowNotes(true);
  editor.chain().setTextSelection({ from, to }).scrollIntoView().focus().run();
}

/** Texte d'une note, tronqué pour un menu. */
const noteLabel = (text: string) => {
  const clean = text.replace(/\s+/g, " ").trim();
  return clean.length > 48 ? `${clean.slice(0, 47)}…` : clean || "(note vide)";
};

function notesMenu(): MenuItem[] {
  const notes = listNotes(editor.state.doc);
  const inNote = !!noteAtCursor(editor.state);
  const { empty } = editor.state.selection;
  return [
    {
      label: inNote ? t("Transformer la note en texte") : empty ? t("Nouvelle note") : t("Transformer en note"),
      shortcut: "⌥⌘N",
      action: toggleNote,
    },
    SEP,
    ...(notes.length
      ? notes.slice(0, 30).map((n) => ({ label: noteLabel(n.text), action: () => goToNote(n.from, n.to) }))
      : [{ label: t("Aucune note dans cet onglet"), disabled: true }]),
    ...(notes.length > 30 ? [{ label: t("… et {0} autres", notes.length - 30), disabled: true }] : []),
  ];
}

// --- Petite fenêtre « nom » (version, auteur des suggestions) ---------------------

const textDialog = $<HTMLDialogElement>("#text-dialog");
const textInput = $<HTMLInputElement>("#text-input");

function askText(title: string, label: string, value: string, ok: string): Promise<string | null> {
  $("#text-title").textContent = title;
  $("#text-label").textContent = label;
  $<HTMLButtonElement>("#text-ok").textContent = ok;
  textInput.value = value;
  textDialog.returnValue = "";
  textDialog.showModal();
  textInput.select();
  return new Promise((resolve) => {
    textDialog.addEventListener(
      "close",
      () => {
        const text = textInput.value.trim();
        resolve(textDialog.returnValue === "ok" && text ? text : null);
        focusText();
      },
      { once: true },
    );
  });
}

// --- Mode suggestion --------------------------------------------------------------

const modeSelect = $<HTMLSelectElement>("#edit-mode");

function setSuggesting(on: boolean) {
  suggesting = on;
  modeSelect.value = on ? "suggest" : "edit";
  document.body.dataset.revision = String(revisionLevel);
  document.body.classList.toggle("suggesting", on);
  setSaveStatus(on ? t("Mode suggestion : vos modifications seront proposées") : "");
  editor.commands.focus();
}

modeSelect.addEventListener("change", () => setSuggesting(modeSelect.value === "suggest"));

async function askAuthor() {
  const name = await askText(t("Suggestions"), t("Votre nom (affiché sur vos suggestions)"), authorName, "OK");
  if (name) setAuthor(name);
}

function setAuthor(name: string) {
  if (!name) return;
  authorName = name;
  prefs.set("author", name);
}

function resolveAll(accept: boolean, level?: number) {
  const n = listChanges(editor.state.doc).length;
  if (!n) return;
  if (accept) chain().acceptAllChanges(level).run();
  else chain().rejectAllChanges(level).run();
}

const REVISION_COLORS = ["vert", "bleu", "violet", "orange", "rose"];

function setRevisionLevel(level: number) {
  revisionLevel = level;
  prefs.set("revisionLevel", String(level));
  document.body.dataset.revision = String(level);
  if (!suggesting) setSuggesting(true);
}

/** Niveaux de révision présents dans l'onglet. */
function levelsIn() {
  return [...new Set(listChanges(editor.state.doc).map((c) => c.level))].sort();
}

function suggestionsMenu(): MenuItem[] {
  const changes = listChanges(editor.state.doc).length;
  return [
    { label: t("Mode suggestion"), shortcut: "⌥⇧⌘X", checked: suggesting, action: () => setSuggesting(!suggesting) },
    SEP,
    { label: t("Accepter toutes les suggestions{0}", changes ? ` (${changes})` : ""), disabled: !changes, action: () => resolveAll(true) },
    { label: t("Refuser toutes les suggestions"), disabled: !changes, action: () => resolveAll(false) },
    SEP,
    {
      label: t("Niveau de révision"),
      submenu: REVISION_COLORS.map((color, i) => ({
        label: t("Révision {0} ({1})", i + 1, color),
        checked: revisionLevel === i + 1,
        action: () => setRevisionLevel(i + 1),
      })),
    },
    {
      label: t("Accepter un niveau de révision"),
      disabled: !changes,
      submenu: levelsIn().map((n) => ({
        label: t("Révision {0} ({1})", n, REVISION_COLORS[n - 1]),
        action: () => resolveAll(true, n),
      })),
    },
    {
      label: t("Refuser un niveau de révision"),
      disabled: !changes,
      submenu: levelsIn().map((n) => ({
        label: t("Révision {0} ({1})", n, REVISION_COLORS[n - 1]),
        action: () => resolveAll(false, n),
      })),
    },
    SEP,
    { label: t("Votre nom : {0}…", authorName), action: askAuthor },
  ];
}

// Bulle « Accepter / Refuser » de la suggestion sous le curseur.
const DATE_FORMAT = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

function refreshChangeBubble() {
  const bubble = document.getElementById("change-bubble");
  if (!bubble) return;
  const hasFocus = editor.isFocused || bubble.contains(document.activeElement);
  const change = hasFocus && !busy ? changeAt(editor.state) : null;
  if (!change) {
    bubble.hidden = true;
    return;
  }
  const kind = change.kind === "insertion" ? t("Ajout") : t("Suppression");
  const date = change.date ? DATE_FORMAT.format(new Date(change.date)) : "";
  const level = change.level > 1 ? t(" · révision {0}", change.level) : "";
  bubble.querySelector(".change-what")!.textContent = `${kind}${change.author ? ` · ${change.author}` : ""}${level}`;
  bubble.querySelector(".change-date")!.textContent = date;
  bubble.dataset.from = String(change.from);
  bubble.dataset.to = String(change.to);
  bubble.hidden = false;
  const at = editor.view.coordsAtPos(change.from);
  const box = bubble.getBoundingClientRect();
  const left = Math.min(window.innerWidth - box.width - 8, Math.max(8, at.left - 12));
  const top = at.top - box.height - 8 < 90 ? at.bottom + 8 : at.top - box.height - 8;
  bubble.style.left = `${left}px`;
  bubble.style.top = `${top}px`;
}

for (const button of document.querySelectorAll<HTMLButtonElement>("#change-bubble [data-change]")) {
  button.addEventListener("mousedown", (e) => e.preventDefault());
  button.addEventListener("click", () => {
    const bubble = $("#change-bubble");
    const from = Number(bubble.dataset.from);
    const to = Number(bubble.dataset.to);
    if (button.dataset.change === "accept") chain().acceptChange(from, to).run();
    else chain().rejectChange(from, to).run();
  });
}
desk.addEventListener(
  "scroll",
  () => {
    refreshChangeBubble();
    links?.refreshBubble();
  },
  { passive: true },
);
window.addEventListener("resize", () => {
  if (compare?.isOpen) setZoom(zoom);
  fitPanel();
});

/**
 * Masque le panneau des onglets quand la fenêtre est trop étroite, sans changer
 * la préférence, puis le réaffiche.
 */
let panelNarrow: boolean | undefined;
function fitPanel() {
  const narrow = window.innerWidth < paper.getBoundingClientRect().width + (planShown() ? 364 : 270) + 16;
  if (narrow === panelNarrow) return;
  panelNarrow = narrow;
  if (narrow && !sidePanel.hidden) {
    sidePanel.hidden = true;
    panelShow.hidden = false;
    panelAutoHidden = true;
    applyPanelView();
  } else if (!narrow && panelAutoHidden) {
    panelAutoHidden = false;
    sidePanel.hidden = false;
    panelShow.hidden = true;
    renderPanel();
  }
}
fitPanel();

// --- Versions et comparaison côte à côte --------------------------------------------

interface VersionInfo {
  id: string;
  name: string;
  date: string;
}

let versionList: VersionInfo[] = [];
const comparePane = $<HTMLElement>("#compare-pane");
const compareSelect = $<HTMLSelectElement>("#compare-select");
const compareTarget = $<HTMLSelectElement>("#compare-target");
const historyPanel = $<HTMLElement>("#history-panel");

compare = new CompareView({
  editor,
  tabs,
  pane: comparePane,
  paper: $("#compare-paper"),
  mainPaper: paper,
  desk,
  host: $("#compare-editor"),
  targetPaper: $("#target-paper"),
  targetHost: $("#target-editor"),
  extensions: () => documentExtensions(),
  onChange: () => {
    renderCompareSelect();
    renderHistory();
    setZoom(zoom);
  },
  showCount: (changes, missing, before, after) => {
    $("#compare-count").textContent = missing
      ? t("Cet onglet n'existe pas dans cette version")
      : changes === 0
        ? t("Aucune différence")
        : tp(changes, "{0} différence", "{0} différences", num(changes));
    const line = (s: { words: number; characters: number }) =>
      `${plural(s.words, "mot")} · ${plural(s.characters, "signe")}`;
    const delta = (n: number, word: "mot" | "signe") => (n === 0 ? "" : `${n > 0 ? "+" : "−"}${plural(Math.abs(n), word)}`);
    $("#stats-before").textContent = line(before);
    const changed = [delta(after.words - before.words, "mot"), delta(after.characters - before.characters, "signe")]
      .filter(Boolean)
      .join(", ");
    $("#stats-after").textContent = `${line(after)}${changed ? ` (${changed})` : ""}`;
    $("#stats-after").title = $("#stats-before").title =
      t("Pour l'onglet affiché. Signes : espaces compris ; le texte barré d'une suggestion ne compte pas.");
  },
});

const versionDate = (iso: string) =>
  new Intl.DateTimeFormat(LOCALE, { dateStyle: "medium", timeStyle: "short" }).format(new Date(iso));

/** Nom d'une version suivi de sa date, sauf si le nom la contient déjà. */
const versionLabel = (v: VersionInfo) =>
  v.name.includes(versionDate(v.date)) ? v.name : `${v.name} — ${versionDate(v.date)}`;

async function refreshVersions() {
  // Le guide n'a pas de versions.
  if (guide) return (versionList = []);
  const doc = currentDoc;
  const list = await invoke<VersionInfo[]>("list_versions", { path: docKey(doc) }).catch(() => []);
  // Un autre document a été affiché pendant l'attente : résultat ignoré.
  if (doc !== currentDoc || guide) return versionList;
  versionList = list;
  renderHistory();
  renderCompareSelect();
  return versionList;
}

async function saveVersion(name?: string) {
  if (guide) {
    alert(t("Le guide n'a pas de versions. Enregistrez-en une copie (Fichier > Enregistrer sous…) pour essayer."));
    return null;
  }
  const now = new Date();
  const label =
    name ?? (await askText(t("Enregistrer une version"), t("Nom de la version"), t("Version du {0}", versionDate(now.toISOString())), t("Enregistrer")));
  if (!label) return null;
  try {
    const info = await invoke<VersionInfo>("save_version", {
      path: docKey(currentDoc),
      name: label,
      date: now.toISOString(),
      tabs: tabs.toData(),
    });
    await refreshVersions();
    setSaveStatus(t("Version enregistrée : {0}", label));
    return info;
  } catch (e) {
    alert(tMessage(e));
    return null;
  }
}

async function compareWithVersion(version: VersionInfo) {
  try {
    const data = await invoke<TabData[]>("read_version", { path: docKey(currentDoc), id: version.id });
    compare!.open({ label: `${version.name} (${versionDate(version.date)})`, tabs: data, versionId: version.id });
  } catch (e) {
    alert(tMessage(e));
  }
}

/** Affiche `version` à droite, ou le texte en cours (null). */
async function showVersionOnRight(version: VersionInfo | null) {
  if (!compare?.isOpen) return;
  if (!version) return compare.setTarget(null);
  try {
    const data = await invoke<TabData[]>("read_version", { path: docKey(currentDoc), id: version.id });
    compare.setTarget({ label: `${version.name} (${versionDate(version.date)})`, tabs: data, versionId: version.id });
  } catch (e) {
    alert(tMessage(e));
  }
}

async function compareWithFile() {
  const path = await open({ multiple: false, filters: OPEN_FILTERS });
  if (typeof path !== "string") return;
  try {
    const file = await invoke<NativeFile>("open_document", { path, aside: true });
    compare!.open({ label: fileName(path), tabs: file.tabs });
  } catch (e) {
    alert(tMessage(e));
  }
}

/** « Original » : première version, créée si aucune n'existe. */
async function compareWithOriginal() {
  if (guide) return void (await saveVersion());
  const list = await refreshVersions();
  const original = list[list.length - 1];
  if (original) return compareWithVersion(original);
  const ok = await confirmDialog(
    t("Ce document n'a pas encore de version enregistrée. Enregistrer l'état actuel comme original ? Vos prochaines corrections seront comparées à lui."),
    t("Enregistrer l'original"),
  );
  if (!ok) return;
  const info = await saveVersion(t("Original"));
  if (info) await compareWithVersion(info);
}

async function restoreVersion() {
  const source = compare?.source;
  if (!source) return;
  const ok = await confirmDialog(
    t("Remplacer le texte en cours par « {0} » ? L'état actuel est d'abord enregistré comme version, vous pourrez y revenir.", source.label),
    t("Restaurer"),
  );
  if (!ok) return;
  await saveVersion(t("Avant restauration ({0})", versionDate(new Date().toISOString())));
  const tabsData = structuredClone(source.tabs);
  compare?.close();
  loading = true;
  writingLog.reset();
  goalWords.clear();
  tabs.load(tabsData);
  loading = false;
  markDirty();
  renderPanel();
  updateCounts();
}

async function deleteVersion(version: VersionInfo) {
  const ok = await confirmDialog(t("Supprimer la version « {0} » ?", version.name), t("Supprimer"));
  if (!ok) return;
  await invoke("delete_version", { path: docKey(currentDoc), id: version.id }).catch((e) => alert(tMessage(e)));
  if (compare?.source?.versionId === version.id) compare.close();
  else if (compare?.target?.versionId === version.id) compare.setTarget(null);
  await refreshVersions();
}

function renderCompareSelect() {
  renderTargetSelect();
  const current = compare?.source;
  compareSelect.replaceChildren(
    ...versionList.map((v) => new Option(versionLabel(v), v.id)),
    new Option(t("Un autre fichier…"), "__file"),
  );
  if (current && !current.versionId) {
    compareSelect.prepend(new Option(current.label, "__current"));
    compareSelect.value = "__current";
  } else if (current?.versionId) {
    compareSelect.value = current.versionId;
  }
}

/** Contenu de droite : « Texte en cours » ou une autre version. */
function renderTargetSelect() {
  compareTarget.replaceChildren(
    new Option(t("Texte en cours"), ""),
    ...versionList.map((v) => new Option(versionLabel(v), v.id)),
  );
  compareTarget.value = compare?.target?.versionId ?? "";
}
compareTarget.addEventListener("change", () => {
  void showVersionOnRight(versionList.find((v) => v.id === compareTarget.value) ?? null);
});

// --- Historique des versions (panneau de droite) ------------------------------------

function setHistoryVisible(visible: boolean) {
  historyPanel.hidden = !visible;
  if (visible) void refreshVersions();
}

/**
 * Liste des versions, de la plus récente à la plus ancienne, et versions
 * comparées.
 */
function renderHistory() {
  if (historyPanel.hidden) return;
  const left = compare?.source?.versionId;
  const right = compare?.target?.versionId;
  const comparing = !!compare?.isOpen;
  $("#history-hint").textContent = guide
    ? t("Le guide n'a pas de versions.")
    : versionList.length === 0
      ? t("Aucune version pour l'instant. Après chaque passe de correction, enregistrez une version : vous pourrez ensuite la comparer au texte en cours.")
      : comparing
        ? t("Cliquez sur une version pour la mettre à gauche. « À droite » compare deux versions entre elles.")
        : t("Cliquez sur une version pour la comparer au texte en cours.");
  const item = (name: string, date: string, side: string, classes: string[]) => {
    const li = document.createElement("li");
    li.className = ["history-item", ...classes].join(" ");
    const open = document.createElement("button");
    open.type = "button";
    open.className = "history-open";
    const label = document.createElement("span");
    label.className = "history-name";
    label.textContent = name;
    open.append(label);
    for (const [cls, text] of [["history-date", date], ["history-side", side]]) {
      if (!text) continue;
      const span = document.createElement("span");
      span.className = cls;
      span.textContent = text;
      open.append(span);
    }
    li.append(open);
    return { li, open };
  };
  const rows: HTMLElement[] = [];
  // En tête de liste : le texte en cours.
  const current = item(t("Texte en cours"), "", comparing && !right ? t("À droite") : "", comparing && !right ? ["right"] : []);
  current.open.title = right ? t("Montrer de nouveau le texte en cours à droite") : t("Le document tel qu'il est maintenant");
  current.open.addEventListener("click", () => {
    if (right) void showVersionOnRight(null);
  });
  if (!guide) rows.push(current.li);
  versionList.forEach((v, i) => {
    const isLeft = comparing && v.id === left;
    const isRight = comparing && v.id === right;
    const original = i === versionList.length - 1 ? t("La plus ancienne") : "";
    const row = item(
      v.name,
      // La date n'est pas répétée si le nom la contient (« Version du 2 déc.
      // 2026, 14:49 »).
      [v.name.includes(versionDate(v.date)) ? "" : versionDate(v.date), original].filter(Boolean).join(" · "),
      isLeft ? t("À gauche") : isRight ? t("À droite") : "",
      isLeft ? ["left"] : isRight ? ["right"] : [],
    );
    row.open.title = comparing ? t("Mettre cette version à gauche") : t("Comparer cette version au texte en cours");
    row.open.addEventListener("click", () => void compareWithVersion(v));
    if (comparing && !isRight && !isLeft) {
      const toRight = document.createElement("button");
      toRight.type = "button";
      toRight.textContent = t("À droite");
      toRight.title = t("Comparer cette version avec celle de gauche, au lieu du texte en cours");
      toRight.addEventListener("click", () => void showVersionOnRight(v));
      row.li.append(toRight);
    }
    rows.push(row.li);
  });
  $("#history-list").replaceChildren(...rows);
}

$("#history-close").addEventListener("click", () => setHistoryVisible(false));
$("#history-save").addEventListener("click", () => void saveVersion());

/** ⌥⌘S : enregistre une version avec un nom automatique. */
function saveVersionNow() {
  return saveVersion(t("Version du {0}", versionDate(new Date().toISOString())));
}

compareSelect.addEventListener("change", () => {
  const value = compareSelect.value;
  if (value === "__file") {
    renderCompareSelect();
    compareWithFile();
    return;
  }
  const version = versionList.find((v) => v.id === value);
  if (version) compareWithVersion(version);
});
$("#compare-close").addEventListener("click", () => compare?.close());
const compareMode = $<HTMLSelectElement>("#compare-mode");
compareMode.value = prefs.get("compareMode", "original") === "both" ? "both" : "original";
compare.mode = compareMode.value as "original" | "both";
compareMode.addEventListener("change", () => {
  prefs.set("compareMode", compareMode.value);
  compare?.setMode(compareMode.value as "original" | "both");
});
// Disposition : côte à côte ou superposée (version en haut).
const compareLayout = $<HTMLSelectElement>("#compare-layout");
compareLayout.value = prefs.get("compareLayout", "side") === "stacked" ? "stacked" : "side";
document.body.classList.toggle("compare-stacked", compareLayout.value === "stacked");
compareLayout.addEventListener("change", () => {
  prefs.set("compareLayout", compareLayout.value);
  document.body.classList.toggle("compare-stacked", compareLayout.value === "stacked");
  requestAnimationFrame(() => compare?.align());
});
// Défilement lié (activé par défaut).
const compareLinked = $<HTMLInputElement>("#compare-linked");
compareLinked.checked = prefs.get("compareLinked", "1") !== "0";
compare.linked = compareLinked.checked;
compareLinked.addEventListener("change", () => {
  prefs.set("compareLinked", compareLinked.checked ? "1" : "0");
  compare!.linked = compareLinked.checked;
  if (compareLinked.checked) compare!.align();
});
// Couleurs des corrections.
const DIFF_COLORS = { del: "#a50e0e", ins: "#0d652d" };
const diffColorsDialog = $<HTMLDialogElement>("#diff-colors-dialog");
const diffColored = $<HTMLInputElement>("#diff-colored");
const diffDel = $<HTMLInputElement>("#diff-del-color");
const diffIns = $<HTMLInputElement>("#diff-ins-color");
function applyDiffColors() {
  const colored = prefs.get("diffColored", "1") !== "0";
  const del = prefs.get("diffDel", DIFF_COLORS.del);
  const ins = prefs.get("diffIns", DIFF_COLORS.ins);
  document.body.classList.toggle("diff-plain", !colored);
  document.documentElement.style.setProperty("--diff-del", del);
  document.documentElement.style.setProperty("--diff-ins", ins);
  diffColored.checked = colored;
  diffDel.value = del;
  diffIns.value = ins;
  diffDel.disabled = diffIns.disabled = !colored;
}
applyDiffColors();
$("#compare-colors").addEventListener("click", () => diffColorsDialog.showModal());
diffColored.addEventListener("change", () => {
  prefs.set("diffColored", diffColored.checked ? "1" : "0");
  applyDiffColors();
});
diffDel.addEventListener("input", () => (prefs.set("diffDel", diffDel.value), applyDiffColors()));
diffIns.addEventListener("input", () => (prefs.set("diffIns", diffIns.value), applyDiffColors()));
$("#diff-colors-reset").addEventListener("click", () => {
  prefs.set("diffDel", DIFF_COLORS.del);
  prefs.set("diffIns", DIFF_COLORS.ins);
  applyDiffColors();
});
// Dossier d'enregistrement par défaut.
const folderDialog = $<HTMLDialogElement>("#folder-dialog");
function showFolder() {
  const dir = saveFolder();
  $("#folder-path").textContent = dir || t("Aucun : le système propose le dernier dossier utilisé.");
  $("#folder-path").classList.toggle("muted", !dir);
  $<HTMLButtonElement>("#folder-reset").hidden = !dir;
}
function openFolderDialog() {
  showFolder();
  folderDialog.showModal();
}
$("#folder-choose").addEventListener("click", async () => {
  const dir = await open({ directory: true, multiple: false, defaultPath: saveFolder() || undefined });
  if (typeof dir !== "string") return;
  prefs.set("saveFolder", dir);
  showFolder();
});
$("#folder-reset").addEventListener("click", () => {
  prefs.set("saveFolder", "");
  showFolder();
});
$("#diff-prev").addEventListener("click", () => compare?.go(-1));
$("#diff-next").addEventListener("click", () => compare?.go(1));
$("#compare-restore").addEventListener("click", restoreVersion);

function versionsMenu(): MenuItem[] {
  const list = versionList;
  return [
    {
      label: t("Historique des versions"),
      shortcut: "⌥⇧⌘H",
      checked: !historyPanel.hidden,
      action: () => setHistoryVisible(historyPanel.hidden),
    },
    SEP,
    { label: t("Enregistrer une version…"), action: () => saveVersion() },
    { label: t("Enregistrer une version maintenant"), shortcut: "⌥⌘S", action: () => void saveVersionNow() },
    SEP,
    { label: t("Comparer avec l'original"), action: compareWithOriginal },
    {
      label: t("Comparer avec une version"),
      submenu: list.length
        ? list.map((v) => ({
            label: versionLabel(v),
            checked: compare?.source?.versionId === v.id,
            action: () => compareWithVersion(v),
          }))
        : [{ label: t("Aucune version enregistrée"), disabled: true }],
    },
    { label: t("Comparer avec un autre fichier…"), action: compareWithFile },
    ...(compare?.isOpen ? [{ label: t("Fermer la comparaison"), action: () => compare?.close() }] : []),
    SEP,
    {
      label: t("Supprimer une version"),
      submenu: list.length
        ? list.map((v) => ({ label: versionLabel(v), action: () => deleteVersion(v) }))
        : [{ label: t("Aucune version enregistrée"), disabled: true }],
    },
  ];
}

// --- Réglages ---
// Fichier > Réglages… (settings.ts) : regroupe les options des menus, qui
// partagent le même état.

const settingsView = new SettingsView(() => [
  {
    title: t("Apparence"),
    settings: [
      { kind: "select", label: t("Langue"), options: [["auto", t("Comme le système")], ...LANGUAGES.map((l): [string, string] => [l.code, l.name])], get: languageChoice, set: (v) => void chooseLanguage(v) },
      { kind: "select", label: t("Thème"), options: THEME_LABELS, get: themeChoice, set: (v) => setTheme(v as (typeof THEME_LABELS)[number][0]) },
      { kind: "toggle", label: t("Garder la page blanche en mode sombre"), get: keepPageLight, set: setKeepPageLight },
      { kind: "toggle", label: t("Afficher le panneau de gauche"), get: () => !sidePanel.hidden, set: setPanelVisible },
      {
        kind: "toggle",
        label: t("Numéroter les fiches du plan"),
        get: () => prefs.get("planNumbers", "1") === "1",
        set: (on) => {
          prefs.set("planNumbers", on ? "1" : "0");
          renderPanel();
        },
      },
      { kind: "toggle", label: t("Afficher le nombre de mots"), get: () => showWordBox, set: setShowWordBox },
      { kind: "toggle", label: t("Afficher les notes de travail"), get: () => showNotes, set: setShowNotes },
    ],
  },
  {
    title: t("Écriture"),
    settings: [
      { kind: "toggle", label: t("Guillemets et tirets automatiques"), get: () => typographyOn, set: setTypographyOn },
      { kind: "select", label: t("Style des guillemets"), options: QUOTE_LABELS, disabled: () => !typographyOn, get: () => quoteStyle, set: (v) => setQuoteStyle(v as QuoteStyle) },
      { kind: "toggle", label: t("Correcteur du système"), get: () => nativeSpellcheck, set: (on) => (setNativeSpellcheck(on), applySpellcheck()) },
      { kind: "button", label: t("Correcteur Grammalecte"), button: () => (grammar?.installed ? t("Réglages du correcteur…") : t("Installer le correcteur…")), run: () => void grammar?.openDialog() },
      { kind: "button", label: t("Dictée vocale"), button: () => (dictation?.installed ? t("Réglages de la dictée…") : t("Installer la dictée…")), run: () => void dictation?.openSettings() },
      { kind: "text", label: t("Votre nom"), hint: t("Affiché sur vos suggestions et vos commentaires"), get: () => authorName, set: setAuthor },
    ],
  },
  {
    title: t("Sons de machine à écrire"),
    settings: [
      { kind: "toggle", label: t("Activer les sons"), get: soundsEnabled, set: setSoundsEnabled },
      { kind: "toggle", label: t("Sonnette au retour à la ligne"), disabled: () => !soundsEnabled(), get: soundsBell, set: setSoundsBell },
      { kind: "select", label: t("Volume"), disabled: () => !soundsEnabled(), options: VOLUME_LEVELS.map(([v, label]): [string, string] => [String(v), label]), get: () => String(soundsVolume()), set: (v) => setSoundsVolume(Number(v)) },
    ],
  },
  {
    title: t("Fichiers"),
    settings: [
      { kind: "button", label: t("Dossier d'enregistrement"), hint: t("Où commencent « Ouvrir », « Enregistrer sous » et les exports"), button: () => t("Choisir…"), run: openFolderDialog },
      { kind: "toggle", label: t("Faire des sauvegardes de sécurité"), hint: t("Une copie du document par jour, dans un dossier à part"), get: () => backups.enabled, set: (on) => (backups.enabled = on) },
      { kind: "button", label: t("Copies et dossier des sauvegardes"), button: () => t("Afficher…"), run: () => void backups.openDialog() },
    ],
  },
  {
    title: t("Nouveaux documents"),
    settings: [
      { kind: "button", label: t("Styles du document ouvert"), hint: t("Titres, texte normal, citation…"), button: () => t("Modifier les styles…"), run: () => openStylesDialog() },
      { kind: "button", label: t("Prendre ces styles pour les nouveaux documents"), disabled: () => JSON.stringify(styles) === JSON.stringify(defaultStyles ?? DEFAULT_STYLES), button: () => t("Enregistrer comme styles par défaut"), run: saveDefaultStyles },
    ],
  },
]);
const openSettings = () => settingsView.open();
$("#settings-dialog").addEventListener("close", focusText);

// --- Langue de l'interface ---
// Affichage > Langue. Les textes sont traduits au démarrage (i18n.ts) : un
// changement demande un redémarrage.

function languageMenu(): MenuItem[] {
  const choice = languageChoice();
  return [
    {
      label: t("Comme le système ({0})", LANGUAGES.find((l) => l.code === systemLanguage())!.name),
      checked: choice === "auto",
      action: () => void chooseLanguage("auto"),
    },
    SEP,
    ...LANGUAGES.map((l) => ({ label: l.name, checked: choice === l.code, action: () => void chooseLanguage(l.code) })),
  ];
}

async function chooseLanguage(choice: string) {
  if (choice === languageChoice()) return;
  setLanguageChoice(choice);
  // Question posée dans la nouvelle langue.
  const lang = choice === "auto" ? systemLanguage() : choice;
  if (!("__TAURI_INTERNALS__" in window)) return location.reload();
  const [question, okLabel, cancelLabel] = await Promise.all([
    tIn(lang, "La nouvelle langue s'affichera au prochain démarrage. Redémarrer Typing Machine maintenant ? Votre document sera enregistré."),
    tIn(lang, "Redémarrer"),
    tIn(lang, "Plus tard"),
  ]);
  const now = await ask(question, { title: "Typing Machine", okLabel, cancelLabel });
  if (!now) return;
  await saveEverything();
  await relaunch();
}

/** Enregistre les documents de toutes les fenêtres avant un redémarrage. */
async function saveEverything() {
  await flush();
  await settleConflict();
  await saveBeforeExit();
  await countWindows();
  if (!otherWindows) return;
  await emit("save-now", appWindow.label);
  await new Promise((resolve) => window.setTimeout(resolve, 1500));
}
onMessage<string>("save-now", (from) => from !== appWindow.label && saveBeforeExit());

/** Recherche et installe une nouvelle version de l'application. */
function updateApp(manual: boolean) {
  return checkForUpdates({
    manual,
    save: saveEverything,
    status: setSaveStatus,
  });
}

// --- Démarrage -----------------------------------------------------------------------
//
// Initialisation : premier onglet, styles, zoom, puis restauration de la
// session, fichiers ouverts depuis le système, et guide après une mise à jour.

tabs.load([{ title: t("Onglet 1"), document: editor.getJSON() }]);
localizeShortcutTitles();
setStyles(styles, false);
applyPageSetup();
setZoom(zoom);
setPanelVisible(prefs.get("panel", "1") === "1");
// Fenêtre étroite : le panneau est masqué au profit de la page.
panelNarrow = undefined;
fitPanel();
refreshToolbar();
applySpellcheck();
updateCounts();
// Traduit le menu système du Mac.
void invoke("traduire_menu", {
  textes: {
    about: t("À propos de {0}"),
    settings: t("Réglages…"),
    services: t("Services"),
    hide: t("Masquer {0}"),
    hide_others: t("Masquer les autres"),
    quit: t("Quitter {0}"),
    file: t("Fichier"),
    close: t("Fermer"),
    close_window: t("Fermer la fenêtre"),
    edit: t("Édition"),
    undo: UNDO_LABEL,
    redo: t("Rétablir"),
    cut: t("Couper"),
    copy: t("Copier"),
    paste: t("Coller"),
    paste_plain: t("Coller sans mise en forme"),
    select_all: t("Tout sélectionner"),
    view: t("Affichage"),
    fullscreen: t("Plein écran"),
    window: t("Fenêtre"),
    minimize: t("Réduire"),
    maximize: t("Agrandir"),
  },
}).catch(() => {});
onMessage("open-files", () => openRequestedFiles());
onMessage("adopt-document", adoptDoc);
// Menu système du Mac : événements émis par Rust vers la fenêtre active.
onMessage("menu-paste-plain", () => pasteFromMenu(true));
onMessage("menu-settings", () => openSettings());
onMessage("menu-about", () => openAbout());
onMessage("menu-close-document", () => closeDocument());
// Fermeture de la fenêtre ou ⌘Q : enregistre avant de répondre
// (src-tauri/src/fenetres.rs).
onMessage("before-close", async () => {
  try {
    await saveBeforeExit();
  } finally {
    // S'il reste d'autres fenêtres, elles reprennent les documents sans titre.
    const drafts = docs.filter((d) => !d.path && !d.guide);
    const filled = (d: OpenDoc) =>
      d === currentDoc ? hasText() && !welcome : !d.parked || tabsHaveText(tabsToData(d.parked.tabs.roots));
    await invoke("close_now", {
      docs: drafts.filter(filled).map(docRef),
      vides: drafts.filter((d) => !filled(d)).map((d) => d.id),
    });
  }
});
wiki = new Wiki({
  openPage: async (path, newTab) => void (await openPath(path, !newTab)),
  currentPath: () => currentPath,
  askText,
  reveal: (text) => {
    findInput.value = text;
    openFind();
  },
  getPref: (key) => prefs.get(key, ""),
  setPref: (key, value) => prefs.set(key, value),
  showPanel: () => {
    if (sidePanel.hidden) setPanelVisible(true);
  },
});
void wiki.restore();
// Focus dans le texte avant la restauration, qui déplacera le curseur.
editor.commands.focus("end");
const restored = restoreSession();
void restored
  .then(() => (isMainWindow ? openRequestedFiles() : false))
  .then(async (openedFile) => {
    await countWindows();
    if (!isMainWindow) return;
    await explainStart(openedFile);
    await showGuideIfNew(openedFile);
  });
// Différé, pour ne pas ralentir l'ouverture du document.
if (isMainWindow) setTimeout(() => updateApp(false), 3000);
// Une autre fenêtre a pu ouvrir des fichiers.
window.addEventListener("focus", () => void refreshRecent());
onFontsChange(() => {
  if (stylesDialog.open) renderStyleDialog();
  refreshToolbar();
});
initFonts();

// En développement : `editor` accessible depuis la console.
if (import.meta.env.DEV) (window as unknown as { editor: Editor; tabs: TabTree }).editor = editor;
if (import.meta.env.DEV) (window as unknown as { tabs: TabTree }).tabs = tabs;
if (import.meta.env.DEV) (window as unknown as { __compare: CompareView }).__compare = compare;
