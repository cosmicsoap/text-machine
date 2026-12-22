// Liens : où ils mènent et ce que fait un clic.
//
// Trois sortes de liens :
// - une adresse web (« https://… », « mailto:… ») : s'ouvre dans le navigateur ;
// - un onglet ou un titre du document (« #chapitre-2 ») : on y va ;
// - un autre document (« notes.md », « ../Annexes/plan.docx », avec
//   éventuellement « #titre » derrière) : écrit par rapport au dossier du
//   document, pour que le lien marche encore si l'on déplace tout le
//   dossier. Text Machine l'ouvre s'il sait le lire, sinon l'application
//   habituelle de l'ordinateur s'en charge.
//
// Un clic place le curseur dans le lien : une bulle montre alors où il mène,
// avec « Modifier » et « Retirer ». ⌘ + clic (Ctrl + clic sous Windows et
// Linux) ouvre le lien directement. Après un saut, le bouton « Retour » de
// l'en-tête ramène à l'endroit d'où l'on vient.

import { getMarkRange, type Editor, type JSONContent } from "@tiptap/core";
import type { Node as PmNode } from "@tiptap/pm/model";
import { TextSelection } from "@tiptap/pm/state";
import { invoke } from "@tauri-apps/api/core";
import { refreshLinkCheck } from "./extensions/link";
import { ICONS } from "./icons";
import { isMac } from "./platform";
import type { TabNode, TabTree } from "./tabs";

import { t, tMessage } from "./i18n";

/** Formats que Text Machine ouvre lui-même. */
const OWN_FORMATS = /\.(docx|odt|md|markdown|txt|tmd)$/i;

// --- Reconnaître un lien --------------------------------------------------------

export type LinkKind = "web" | "anchor" | "file";

export function linkKind(href: string): LinkKind {
  if (href.startsWith("#")) return "anchor";
  if (/^([a-z]:[\\/]|file:)/i.test(href)) return "file";
  if (/^[a-z][a-z0-9+.-]*:/i.test(href)) return "web";
  return "file";
}

/**
 * Ce qu'on a tapé dans la fenêtre « Lien », en adresse complète :
 * « exemple.fr » → « https://exemple.fr », « moi@exemple.fr » → mailto,
 * un nom de fichier (« notes.md », « ../plan.docx ») reste tel quel.
 */
export function normalizeTyped(text: string): string {
  const t = text.trim();
  if (!t || t.startsWith("#") || /^([a-z]:[\\/]|[a-z][a-z0-9+.-]*:)/i.test(t)) return t;
  if (/^(\.{1,2}[\\/]|[\\/])/.test(t) || t.includes("\\")) return t;
  if (/\.(docx|md|markdown|txt|tmd|pdf|odt|rtf|doc|xlsx?|pptx?|png|jpe?g|gif|svg|html?)(#.*)?$/i.test(t)) return t;
  if (/^[^\s/@]+@[^\s/@]+\.[a-z]{2,}$/i.test(t)) return `mailto:${t}`;
  return `https://${t}`;
}

// --- Liens vers un titre ou un onglet ------------------------------------------------
// Même calcul que crates/tm-model/src/links.rs : les deux doivent rester d'accord.

/** Lettres et chiffres seulement, en minuscules, sans accents. */
export function anchorKey(text: string): string {
  const folded = text
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replace(/œ/g, "oe")
    .replace(/æ/g, "ae")
    .replace(/ß/g, "ss")
    .replace(/[đ]/g, "d")
    .replace(/[ħ]/g, "h")
    .replace(/[ı]/g, "i")
    .replace(/[ł]/g, "l")
    .replace(/[ø]/g, "o")
    .replace(/[ŧ]/g, "t");
  const ascii = folded.replace(/[^a-z0-9]/g, "");
  return ascii || folded.replace(/[^\p{L}\p{N}]/gu, "");
}

/** « #… » à partir du texte d'un titre : « L'arrivée à Paris » → « #larrivée-à-paris ». */
export function anchorHref(title: string): string {
  const slug = title
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .replace(/\s+/g, "-");
  return `#${slug}`;
}

function decode(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}

/** Le lien `#…` mène-t-il à ce titre ? (signets Word « tm_… » compris) */
export function anchorMatches(href: string, title: string): boolean {
  if (!href.startsWith("#")) return false;
  const anchor = decode(href.slice(1));
  const target = anchorKey(title);
  if (anchor.startsWith("tm_")) {
    const key = anchorKey(anchor.slice(3));
    if ([...anchor].length >= 40 && key) return target.startsWith(key);
    if (key === target) return true;
  }
  const key = anchorKey(anchor);
  return !!key && key === target;
}

/** Une cible possible : un onglet, ou le n-ième titre d'un onglet. */
export interface LinkTarget {
  kind: "tab" | "heading";
  title: string;
  tabId: string;
  tabTitle: string;
  /** Rang du titre dans son onglet (0 pour un onglet). */
  index: number;
  /** Niveau : du titre (1 à 4) ou de l'onglet (0 à 2). */
  level: number;
}

function headingsOfJson(json: JSONContent, out: { level: number; text: string }[]) {
  if (json.type === "heading") {
    const text = (json.content ?? []).map((c) => c.text ?? "").join("");
    out.push({ level: Number(json.attrs?.level ?? 1), text: text.trim() });
    return;
  }
  for (const child of json.content ?? []) headingsOfJson(child, out);
}

function headingsOfDoc(doc: PmNode) {
  const out: { level: number; text: string }[] = [];
  doc.descendants((node) => {
    if (node.type.name !== "heading") return true;
    out.push({ level: Number(node.attrs.level), text: node.textContent.trim() });
    return false;
  });
  return out;
}

/** Position du n-ième titre dans un document. */
function headingPos(doc: PmNode, index: number): number | null {
  let n = 0;
  let found: number | null = null;
  doc.descendants((node, pos) => {
    if (found !== null) return false;
    if (node.type.name !== "heading") return true;
    if (n++ === index) found = pos;
    return false;
  });
  return found;
}

// --- Chemins de fichiers ----------------------------------------------------------------

const isAbsolute = (p: string) => /^([a-z]:[\\/]|[\\/])/i.test(p);
const dirOf = (path: string) => path.replace(/[\\/][^\\/]*$/, "");
export const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** « a/b/../c » → « a/c », avec le séparateur `sep`. */
function normalizePath(path: string, sep: string): string {
  const parts = path.split(/[\\/]/);
  const out: string[] = [];
  for (const [i, part] of parts.entries()) {
    if (part === "." || (part === "" && i > 0 && i < parts.length - 1)) continue;
    if (part === ".." && out.length > 1) out.pop();
    else if (part !== "..") out.push(part);
  }
  return out.join(sep);
}

/** Le fichier visé et le titre éventuel (« notes.md#scène-2 »). */
function splitFileHref(href: string): { path: string; anchor: string } {
  let path = href;
  if (/^file:/i.test(path)) path = decode(path.replace(/^file:\/\/(localhost)?/i, "")).replace(/^\/([a-z]:)/i, "$1");
  const hash = path.indexOf("#");
  if (hash < 0) return { path: decode(path), anchor: "" };
  return { path: decode(path.slice(0, hash)), anchor: path.slice(hash) };
}

/** Chemin complet d'un lien vers un fichier, ou null (document sans nom). */
export function resolveFile(href: string, from: string | null): string | null {
  const { path } = splitFileHref(href);
  if (!path) return null;
  const sep = (from ?? path).includes("\\") && !(from ?? path).includes("/") ? "\\" : "/";
  if (isAbsolute(path)) return normalizePath(path, sep);
  if (!from) return null;
  return normalizePath(`${dirOf(from)}/${path}`, sep);
}

/** Chemin de `target` vu depuis le dossier de `from` (« ../Annexes/plan.docx »). */
export function relativePath(target: string, from: string | null): string {
  if (!from) return target;
  const a = dirOf(from).split(/[\\/]/);
  const b = target.split(/[\\/]/);
  const windows = /^[a-z]:$/i.test(a[0] ?? "");
  const same = (x: string, y: string) => (windows ? x.toLowerCase() === y.toLowerCase() : x === y);
  if (!same(a[0] ?? "", b[0] ?? "")) return target;
  let i = 0;
  while (i < a.length && i < b.length - 1 && same(a[i], b[i])) i++;
  return [...Array(a.length - i).fill(".."), ...b.slice(i)].join("/");
}

// --- La bulle, l'ouverture, le retour ----------------------------------------------------

export interface LinkDeps {
  editor: Editor;
  tabs: TabTree;
  currentPath: () => string | null;
  /** Ouvre un document dans Text Machine (en proposant d'enregistrer l'actuel). */
  openDocument: (path: string) => Promise<boolean>;
  /** Repère du document affiché, même sans nom. */
  currentDoc: () => string;
  /** Réaffiche un document quitté (faux : il n'est plus ouvert et n'a pas de fichier). */
  returnTo: (doc: string, path: string | null) => Promise<boolean>;
  /** Ouvre la fenêtre « Lien » sur le lien sous le curseur. */
  editLink: () => void;
  /** Vrai pendant un export (l'éditeur montre un document temporaire). */
  isBusy: () => boolean;
  /**
   * Lien vers une page Markdown qui n'existe pas encore : propose de la
   * créer (avec ce titre) et rend vrai si elle a été créée.
   */
  createPage?: (path: string, title: string) => Promise<boolean>;
}

interface Place {
  doc: string;
  path: string | null;
  tabId: string;
  pos: number;
}

export class Links {
  private bubble = document.getElementById("link-bubble")!;
  private backButton = document.getElementById("link-back") as HTMLButtonElement;
  private forwardButton = document.getElementById("link-forward") as HTMLButtonElement;
  private history: Place[] = [];
  /** Les endroits quittés par « Retour », pour « Suivant ». */
  private future: Place[] = [];
  /** Fichiers déjà vérifiés : existent-ils ? */
  private exists = new Map<string, boolean>();
  private checking = new Set<string>();
  private targetsCache: { at: number; list: LinkTarget[] } | null = null;
  private toastTimer: number | undefined;

  constructor(private deps: LinkDeps) {
    const { editor } = deps;
    for (const button of this.bubble.querySelectorAll<HTMLButtonElement>("[data-link]")) {
      button.innerHTML = ICONS[button.dataset.icon ?? ""] ?? "";
      button.addEventListener("mousedown", (e) => e.preventDefault());
      button.addEventListener("click", () => this.bubbleAction(button.dataset.link!));
    }
    const target = this.bubble.querySelector<HTMLAnchorElement>(".link-target")!;
    target.addEventListener("mousedown", (e) => e.preventDefault());
    target.addEventListener("click", (e) => {
      e.preventDefault();
      this.bubbleAction("open");
    });
    this.backButton.addEventListener("click", () => this.back());
    this.forwardButton.addEventListener("click", () => this.forward());
    // ⌘[ / ⌘] sur Mac, Alt+← / Alt+→ ailleurs : comme dans un navigateur.
    window.addEventListener("keydown", (e) => {
      const mac = isMac && e.metaKey && !e.altKey && !e.shiftKey;
      const other = !isMac && e.altKey && !e.ctrlKey && !e.shiftKey;
      if ((mac && e.code === "BracketLeft") || (other && e.key === "ArrowLeft")) {
        if (!this.history.length) return;
        e.preventDefault();
        void this.back();
      } else if ((mac && e.code === "BracketRight") || (other && e.key === "ArrowRight")) {
        if (!this.future.length) return;
        e.preventDefault();
        void this.forward();
      }
    });

    // ⌘ + clic (Ctrl + clic) : ouvre le lien sans passer par la bulle.
    editor.view.dom.addEventListener(
      "mousedown",
      (e) => {
        if (!(isMac ? e.metaKey : e.ctrlKey) || e.button !== 0) return;
        const href = (e.target as HTMLElement).closest?.("a[href]")?.getAttribute("href");
        if (!href) return;
        e.preventDefault();
        e.stopPropagation();
        this.open(href);
      },
      true,
    );
    // Un clic simple ne suit jamais le lien (on reste dans l'éditeur).
    editor.view.dom.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).closest?.("a[href]")) e.preventDefault();
    });
    // Main en forme de doigt sur les liens quand ⌘ (Ctrl) est enfoncé.
    const modifier = (e: KeyboardEvent | MouseEvent) =>
      document.body.classList.toggle("link-modifier", isMac ? e.metaKey : e.ctrlKey);
    window.addEventListener("keydown", modifier);
    window.addEventListener("keyup", modifier);
    window.addEventListener("blur", () => document.body.classList.remove("link-modifier"));
    // Des fichiers ont pu être déplacés pendant qu'on était ailleurs.
    window.addEventListener("focus", () => {
      this.exists.clear();
      this.recheck();
    });
  }

  // --- Cibles dans le document ---

  /** Onglets et titres, dans l'ordre du document. */
  targets(): LinkTarget[] {
    const now = performance.now();
    if (this.targetsCache && now - this.targetsCache.at < 150) return this.targetsCache.list;
    const { tabs, editor } = this.deps;
    const list: LinkTarget[] = [];
    for (const { node, depth } of tabs.flat()) {
      list.push({ kind: "tab", title: node.title, tabId: node.id, tabTitle: node.title, index: 0, level: depth });
      for (const [index, h] of this.headingsOf(node, editor).entries()) {
        list.push({ kind: "heading", title: h.text, tabId: node.id, tabTitle: node.title, index, level: h.level });
      }
    }
    this.targetsCache = { at: now, list };
    return list;
  }

  private headingsOf(node: TabNode, editor: Editor) {
    if (node.id === this.deps.tabs.activeId) return headingsOfDoc(editor.state.doc);
    if (node.state) return headingsOfDoc(node.state.doc);
    const out: { level: number; text: string }[] = [];
    headingsOfJson(node.json, out);
    return out;
  }

  findTarget(href: string): LinkTarget | null {
    return this.targets().find((t) => t.title && anchorMatches(href, t.title)) ?? null;
  }

  /** Pour le repérage des liens cassés (extensions/link.ts). */
  isBroken = (href: string): boolean => {
    const kind = linkKind(href);
    if (kind === "web") return false;
    if (kind === "anchor") return href.length > 1 && !this.findTarget(href);
    const path = resolveFile(href, this.deps.currentPath());
    if (!path) return false;
    const known = this.exists.get(path);
    if (known === undefined) this.check(path);
    return known === false;
  };

  private check(path: string) {
    if (this.checking.has(path)) return;
    this.checking.add(path);
    // Les vérifications d'un même passage partent ensemble.
    queueMicrotask(async () => {
      const paths = [...this.checking];
      this.checking.clear();
      try {
        const found = await invoke<boolean[]>("paths_exist", { paths });
        paths.forEach((p, i) => this.exists.set(p, found[i]));
        if (found.some((f) => !f)) refreshLinkCheck(this.deps.editor.view);
      } catch {
        /* sans réponse : on ne signale rien */
      }
    });
  }

  /** Après un changement de document, d'onglet ou de titre ailleurs. */
  recheck() {
    this.targetsCache = null;
    refreshLinkCheck(this.deps.editor.view);
  }

  // --- Ouvrir ---

  private here(): Place {
    const { editor, tabs, currentPath, currentDoc } = this.deps;
    return { doc: currentDoc(), path: currentPath(), tabId: tabs.activeId, pos: editor.state.selection.from };
  }

  private remember(place: Place) {
    this.history.push(place);
    if (this.history.length > 50) this.history.shift();
    // Un nouveau saut : les « Suivant » d'avant n'ont plus de sens.
    this.future = [];
    this.renderBack();
  }

  private goToTarget(target: LinkTarget) {
    const { editor, tabs } = this.deps;
    tabs.activate(target.tabId);
    const pos = target.kind === "heading" ? headingPos(editor.state.doc, target.index) : 0;
    editor.chain().focus().setTextSelection((pos ?? 0) + 1).run();
    if (target.kind === "tab") {
      document.getElementById("desk")!.scrollTop = 0;
    } else if (pos !== null) {
      (editor.view.nodeDOM(pos) as HTMLElement | null)?.scrollIntoView({ block: "start", behavior: "smooth" });
    }
  }

  async open(href: string) {
    const kind = linkKind(href);
    if (kind === "web") {
      await invoke("open_link", { target: href }).catch((e) => this.toast(tMessage(e)));
      return;
    }
    if (kind === "anchor") {
      const target = this.findTarget(href);
      if (!target) return this.toast(t("Ce titre ou cet onglet n'existe plus dans le document."));
      this.remember(this.here());
      this.goToTarget(target);
      return;
    }
    const { currentPath, openDocument } = this.deps;
    const from = currentPath();
    const path = resolveFile(href, from);
    if (!path) {
      return this.toast(t("Enregistrez d'abord ce document : le lien est écrit par rapport à son dossier."));
    }
    const [found] = await invoke<boolean[]>("paths_exist", { paths: [path] }).catch(() => [true]);
    this.exists.set(path, found);
    if (!found) {
      refreshLinkCheck(this.deps.editor.view);
      // Une page Markdown pas encore écrite (comme dans un wiki) : on propose
      // de la créer, avec le texte du lien comme titre.
      const created =
        /\.(md|markdown)$/i.test(path) && this.deps.createPage
          ? await this.deps.createPage(path, this.linkAtCursor()?.href === href ? this.linkText() : "")
          : false;
      if (!created) return this.toast(t("Document introuvable : {0}. A-t-il été déplacé ou renommé ?", baseName(path)));
      this.exists.set(path, true);
    }
    if (!OWN_FORMATS.test(path)) {
      await invoke("open_link", { target: path }).catch((e) => this.toast(tMessage(e)));
      return;
    }
    const { anchor } = splitFileHref(href);
    const place = this.here();
    if (path !== from) {
      if (!(await openDocument(path))) return;
      this.remember(place);
    } else if (anchor) {
      this.remember(place);
    }
    if (anchor) {
      const target = this.findTarget(anchor);
      if (target) this.goToTarget(target);
      else this.toast(t("Ce titre n'existe pas dans ce document."));
    }
  }

  /** Revient là où l'on était avant le dernier lien suivi. */
  async back() {
    const place = this.history.pop();
    if (place) this.future.push(this.here());
    this.renderBack();
    if (place) await this.goTo(place);
  }

  /** Refait le saut défait par « Retour ». */
  async forward() {
    const place = this.future.pop();
    if (place) this.history.push(this.here());
    this.renderBack();
    if (place) await this.goTo(place);
  }

  /** Le texte du lien sous le curseur. */
  private linkText(): string {
    const link = this.linkAtCursor();
    return link ? this.deps.editor.state.doc.textBetween(link.from, link.to, " ").trim() : "";
  }

  private async goTo(place: Place) {
    const { editor, tabs, currentDoc, returnTo } = this.deps;
    if (place.doc !== currentDoc() && !(await returnTo(place.doc, place.path))) return;
    if (tabs.find(place.tabId)) tabs.activate(place.tabId);
    const pos = Math.min(place.pos, editor.state.doc.content.size - 1);
    editor.chain().focus().setTextSelection(Math.max(1, pos)).scrollIntoView().run();
  }

  /** Le document a changé de nom : « Retour » le retrouve quand même. */
  renamed(from: string, to: string) {
    for (const place of [...this.history, ...this.future]) if (place.path === from) place.path = to;
    this.documentChanged();
  }

  /** Un autre document est ouvert : les retours vers lui restent possibles. */
  documentChanged() {
    this.exists.clear();
    this.recheck();
  }

  private renderBack() {
    const last = this.history[this.history.length - 1];
    this.backButton.hidden = !last;
    if (last) {
      const where = last.path && last.path !== this.deps.currentPath() ? baseName(last.path) : t("l'endroit précédent");
      this.backButton.title = t("Revenir à {0} ({1})", where, isMac ? "⌘[" : "Alt+←");
    }
    const next = this.future[this.future.length - 1];
    this.forwardButton.hidden = !next;
    if (next) {
      const where = next.path && next.path !== this.deps.currentPath() ? baseName(next.path) : "l'endroit suivant";
      this.forwardButton.title = t("Aller à {0} ({1})", where, isMac ? "⌘]" : "Alt+→");
    }
  }

  // --- La bulle sous le lien ---

  /** Le lien sous le curseur : adresse et étendue. */
  linkAtCursor(): { href: string; chip: string | null; from: number; to: number } | null {
    const { state } = this.deps.editor;
    const type = state.schema.marks.link;
    const { $from, from, to } = state.selection;
    const mark =
      type.isInSet($from.marks()) ??
      ($from.nodeAfter && type.isInSet($from.nodeAfter.marks)) ??
      ($from.nodeBefore && type.isInSet($from.nodeBefore.marks));
    if (!mark) return null;
    const range =
      getMarkRange($from, type, mark.attrs) ??
      (from > 0 ? getMarkRange(state.doc.resolve(from - 1), type, mark.attrs) : undefined);
    if (!range || to > range.to || from < range.from) return null;
    return { href: String(mark.attrs.href ?? ""), chip: mark.attrs.chip ?? null, ...range };
  }

  /** Où mène un lien, en mots : « Titre « Le départ » », « notes.md »… */
  describe(href: string): { icon: string; text: string; title: string; broken: boolean } {
    const kind = linkKind(href);
    if (kind === "web") {
      const text = href.replace(/^(https?:\/\/|mailto:)/i, "").replace(/\/$/, "");
      return { icon: "globe", text: text.length > 48 ? `${text.slice(0, 46)}…` : text, title: href, broken: false };
    }
    if (kind === "anchor") {
      const th = this.findTarget(href);
      if (!th) return { icon: "hash", text: decode(href), title: t("Ce titre ou cet onglet n'existe plus"), broken: true };
      const active = th.tabId === this.deps.tabs.activeId;
      const text =
        th.kind === "tab"
          ? t("Onglet « {0} »", th.title)
          : `« ${th.title} »${active || this.deps.tabs.count() === 1 ? "" : t(" · onglet {0}", th.tabTitle)}`;
      return { icon: th.kind === "tab" ? "tab" : "hash", text, title: t("Aller à cet endroit du document"), broken: false };
    }
    const { path, anchor } = splitFileHref(href);
    const full = resolveFile(href, this.deps.currentPath());
    const text = `${baseName(path)}${anchor ? ` › ${decode(anchor.slice(1))}` : ""}`;
    return {
      icon: "tab",
      text,
      title: full ?? path,
      broken: !!full && this.exists.get(full) === false,
    };
  }

  refreshBubble() {
    const { editor, isBusy } = this.deps;
    const hasFocus = editor.isFocused || this.bubble.contains(document.activeElement);
    const link = hasFocus && !isBusy() && editor.isEditable ? this.linkAtCursor() : null;
    if (!link || !link.href) {
      this.bubble.hidden = true;
      return;
    }
    const info = this.describe(link.href);
    const target = this.bubble.querySelector<HTMLAnchorElement>(".link-target")!;
    target.innerHTML = ICONS[info.icon] ?? "";
    target.append(document.createTextNode(info.text));
    target.title = info.title;
    target.classList.toggle("broken", info.broken);
    this.bubble.querySelector<HTMLElement>(".link-broken")!.hidden = !info.broken;
    this.bubble.hidden = false;
    const at = editor.view.coordsAtPos(link.from);
    const box = this.bubble.getBoundingClientRect();
    const left = Math.min(window.innerWidth - box.width - 8, Math.max(8, at.left));
    const below = at.bottom + 6;
    this.bubble.style.left = `${left}px`;
    this.bubble.style.top = `${below + box.height > window.innerHeight - 8 ? at.top - box.height - 6 : below}px`;
  }

  private bubbleAction(action: string) {
    const { editor } = this.deps;
    const link = this.linkAtCursor();
    if (!link) return;
    if (action === "open") this.open(link.href);
    else if (action === "edit") this.deps.editLink();
    else if (action === "copy") navigator.clipboard?.writeText(link.href).then(() => this.toast(t("Adresse du lien copiée.")));
    else if (action === "remove") {
      editor
        .chain()
        .focus()
        .command(({ tr }) => {
          tr.setSelection(TextSelection.create(tr.doc, link.from, link.to));
          return true;
        })
        .unsetLink()
        .setTextSelection(link.to)
        .run();
    }
  }

  // --- Petit message en bas de la fenêtre ---

  toast(text: string) {
    let el = document.getElementById("link-toast");
    if (!el) {
      el = document.body.appendChild(document.createElement("div"));
      el.id = "link-toast";
      el.className = "link-toast";
      el.setAttribute("role", "status");
    }
    el.textContent = text;
    el.hidden = false;
    window.clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => (el!.hidden = true), 4500);
  }
}
