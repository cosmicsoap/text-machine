// Dossier « wiki » : un dossier de pages Markdown (une page = un fichier .md),
// comme un wiki ou un coffre Obsidian.
//
// - Fichier > Ouvrir un dossier (wiki)… : la liste des pages s'affiche dans le
//   panneau de gauche, au-dessus des onglets ; un clic ouvre la page.
// - ⌘P (Ctrl+P) : « Aller à une page », recherche par titre ou par nom de
//   fichier, sans tenir compte des accents ni des majuscules.
// - « + » : nouvelle page, dans le dossier de la page ouverte.
// - ⇧⌘F : chercher un texte dans toutes les pages (sans accents ni majuscules).
//
// La liste vient du cœur Rust (`list_wiki_pages`, src-tauri/src/wiki.rs).
// Le dossier choisi est retenu pour la prochaine fois.

import { invoke } from "@tauri-apps/api/core";

import { t, LOCALE, tMessage } from "./i18n";

export interface WikiPage {
  path: string;
  /** Chemin depuis le dossier du wiki, avec des « / ». */
  relative: string;
  title: string;
}

/** Une ligne trouvée par la recherche dans le dossier (voir wiki.rs). */
export interface SearchHit {
  path: string;
  relative: string;
  title: string;
  line: number;
  snippet: string;
  /** Le passage trouvé, tel qu'il est écrit. */
  matched: string;
}

/** Minuscules, sans accents : « Élise » et « elise » se trouvent pareil. */
export function fold(text: string): string {
  return text
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replace(/œ/g, "oe")
    .replace(/æ/g, "ae");
}

/**
 * Les pages qui contiennent tous les mots cherchés (dans le titre ou le
 * chemin), les titres qui commencent par la recherche d'abord.
 */
export function searchPages(pages: WikiPage[], query: string): WikiPage[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return pages.slice();
  const scored: { page: WikiPage; score: number }[] = [];
  for (const page of pages) {
    const title = fold(page.title);
    const hay = `${title} ${fold(page.relative)}`;
    if (!words.every((w) => hay.includes(w))) continue;
    const q = words.join(" ");
    const score = title === q ? 0 : title.startsWith(q) ? 1 : words.every((w) => title.includes(w)) ? 2 : 3;
    scored.push({ page, score });
  }
  scored.sort((a, b) => a.score - b.score || a.page.title.localeCompare(b.page.title, LOCALE));
  return scored.map((s) => s.page);
}

const sep = (path: string) => (path.includes("\\") && !path.includes("/") ? "\\" : "/");
const parentOf = (path: string) => path.slice(0, Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")));
const nameOf = (path: string) => path.split(/[\\/]/).pop() ?? path;

export interface WikiOptions {
  /** Ouvre une page (en enregistrant d'abord le document en cours). */
  /** `newTab` : dans un nouvel onglet, au lieu de remplacer la page affichée. */
  openPage: (path: string, newTab?: boolean) => Promise<void>;
  /** Chemin du document affiché. */
  currentPath: () => string | null;
  /** Demande un texte (titre de la nouvelle page). */
  askText: (title: string, label: string, value: string, ok: string) => Promise<string | null>;
  /** Après la recherche dans le dossier : montre ce texte dans la page ouverte. */
  reveal: (text: string) => void;
  /** Préférences gardées sur l'ordinateur. */
  getPref: (key: string) => string;
  setPref: (key: string, value: string) => void;
  /** Le panneau de gauche est-il affiché ? (on l'affiche à l'ouverture du dossier) */
  showPanel: () => void;
}

export class Wiki {
  folder: string | null = null;
  pages: WikiPage[] = [];
  private filter = "";
  private section = document.getElementById("wiki-panel") as HTMLElement;
  private list = document.getElementById("wiki-pages") as HTMLUListElement;
  private filterInput = document.getElementById("wiki-filter") as HTMLInputElement;
  private dialog = document.getElementById("quick-open") as HTMLDialogElement;
  private quickInput = document.getElementById("quick-open-input") as HTMLInputElement;
  private quickList = document.getElementById("quick-open-list") as HTMLUListElement;
  private quickResults: WikiPage[] = [];
  private quickIndex = 0;
  private refreshTimer: number | undefined;
  private searchDialog = document.getElementById("wiki-search") as HTMLDialogElement;
  private searchInput = document.getElementById("wiki-search-input") as HTMLInputElement;
  private searchList = document.getElementById("wiki-search-list") as HTMLUListElement;
  private searchTimer: number | undefined;
  private searchRun = 0;

  constructor(private options: WikiOptions) {
    this.filterInput.addEventListener("input", () => {
      this.filter = this.filterInput.value;
      this.render();
    });
    this.filterInput.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        const first = searchPages(this.pages, this.filter)[0];
        if (first) void this.options.openPage(first.path);
      } else if (e.key === "Escape") {
        this.filterInput.value = this.filter = "";
        this.render();
      }
    });
    this.section.addEventListener("click", (e) => {
      const action = (e.target as HTMLElement).closest<HTMLElement>("[data-wiki]")?.dataset.wiki;
      if (action === "new") void this.newPage();
      else if (action === "refresh") void this.refresh();
      else if (action === "close") this.close();
    });
    this.quickInput.addEventListener("input", () => this.renderQuick());
    this.quickInput.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const n = this.quickResults.length;
        if (!n) return;
        this.quickIndex = (this.quickIndex + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
        this.renderQuick(false);
      } else if (e.key === "Enter") {
        e.preventDefault();
        const page = this.quickResults[this.quickIndex];
        this.dialog.close();
        if (page) void this.options.openPage(page.path);
      }
    });
    this.searchInput.addEventListener("input", () => {
      window.clearTimeout(this.searchTimer);
      this.searchTimer = window.setTimeout(() => void this.runSearch(), 250);
    });
    this.searchInput.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        (this.searchList.querySelector(".hit") as HTMLElement | null)?.click();
      }
    });
    // Revenir dans l'application : des pages ont pu être ajoutées ailleurs.
    window.addEventListener("focus", () => this.scheduleRefresh());
  }

  /** Reprend le dossier de la dernière fois. */
  async restore() {
    const folder = this.options.getPref("wikiFolder");
    if (folder) await this.open(folder, false);
  }

  async open(folder: string, showPanel = true) {
    this.folder = folder;
    this.options.setPref("wikiFolder", folder);
    this.filter = this.filterInput.value = "";
    await this.refresh();
    if (showPanel) this.options.showPanel();
  }

  close() {
    this.folder = null;
    this.pages = [];
    this.options.setPref("wikiFolder", "");
    this.render();
  }

  /** Le document affiché fait-il partie du wiki ? */
  contains(path: string | null): boolean {
    if (!path || !this.folder) return false;
    return path.startsWith(this.folder + sep(this.folder)) || path.startsWith(`${this.folder}/`);
  }

  scheduleRefresh() {
    if (!this.folder) return;
    window.clearTimeout(this.refreshTimer);
    this.refreshTimer = window.setTimeout(() => void this.refresh(), 300);
  }

  async refresh() {
    if (!this.folder) return this.render();
    this.pages = await invoke<WikiPage[]>("list_wiki_pages", { folder: this.folder }).catch(() => []);
    this.render();
  }

  /** La liste du panneau : les pages, rangées par sous-dossier. */
  render() {
    this.section.hidden = !this.folder;
    if (!this.folder) return;
    (this.section.querySelector(".wiki-name") as HTMLElement).textContent = nameOf(this.folder);
    (this.section.querySelector(".wiki-name") as HTMLElement).title = this.folder;
    const current = this.options.currentPath();
    const filtering = this.filter.trim() !== "";
    const pages = filtering ? searchPages(this.pages, this.filter) : this.pages;
    const items: HTMLLIElement[] = [];
    let lastDir = "";
    for (const page of pages) {
      const parts = page.relative.split("/");
      const dir = parts.slice(0, -1).join("/");
      if (!filtering && dir !== lastDir) {
        // Titre de sous-dossier, une seule fois par dossier.
        const li = document.createElement("li");
        li.className = "wiki-dir";
        li.textContent = dir;
        li.style.paddingLeft = `${8 + (parts.length - 2) * 12}px`;
        if (dir) items.push(li);
        lastDir = dir;
      }
      const li = document.createElement("li");
      li.className = "wiki-page";
      li.classList.toggle("active", page.path === current);
      li.style.paddingLeft = filtering ? "8px" : `${8 + (parts.length - 1) * 12}px`;
      li.textContent = page.title;
      li.title = page.relative;
      // ⌘ + clic (ou clic du milieu) : dans un nouvel onglet.
      li.addEventListener("click", (e) => void this.options.openPage(page.path, e.metaKey || e.ctrlKey));
      li.addEventListener("mousedown", (e) => e.button === 1 && e.preventDefault());
      li.addEventListener("auxclick", (e) => e.button === 1 && void this.options.openPage(page.path, true));
      items.push(li);
    }
    if (!items.length) {
      const li = document.createElement("li");
      li.className = "wiki-empty";
      li.textContent = filtering ? t("Aucune page trouvée.") : t("Aucune page .md dans ce dossier.");
      items.push(li);
    }
    this.list.replaceChildren(...items);
    this.list.querySelector(".active")?.scrollIntoView({ block: "nearest" });
  }

  /** ⌘P : chercher une page et l'ouvrir. */
  quickOpen() {
    if (!this.folder) return;
    this.quickInput.value = "";
    this.dialog.showModal();
    this.renderQuick();
    void this.refresh().then(() => this.dialog.open && this.renderQuick(false));
  }

  private renderQuick(reset = true) {
    if (reset) this.quickIndex = 0;
    this.quickResults = searchPages(this.pages, this.quickInput.value).slice(0, 50);
    this.quickList.replaceChildren(
      ...this.quickResults.map((page, i) => {
        const li = document.createElement("li");
        li.classList.toggle("selected", i === this.quickIndex);
        const title = document.createElement("span");
        title.textContent = page.title;
        const where = document.createElement("small");
        where.textContent = page.relative;
        li.append(title, where);
        li.addEventListener("mousedown", (e) => {
          e.preventDefault();
          this.dialog.close();
          void this.options.openPage(page.path);
        });
        return li;
      }),
    );
    if (!this.quickResults.length) {
      const li = document.createElement("li");
      li.className = "empty";
      li.textContent = t("Aucune page trouvée.");
      this.quickList.append(li);
    }
    this.quickList.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
  }

  /** ⇧⌘F : chercher un texte dans toutes les pages du dossier. */
  searchFolder(initial = "") {
    if (!this.folder) return;
    if (initial) this.searchInput.value = initial;
    this.searchDialog.showModal();
    this.searchInput.select();
    void this.runSearch();
  }

  private async runSearch() {
    const query = this.searchInput.value.trim();
    const run = ++this.searchRun;
    if (!this.folder || query.length < 2) {
      this.searchList.replaceChildren();
      return;
    }
    const hits = await invoke<SearchHit[]>("search_wiki", { folder: this.folder, query }).catch(() => []);
    if (run !== this.searchRun) return;
    const items: HTMLLIElement[] = [];
    let lastPath = "";
    for (const hit of hits) {
      if (hit.path !== lastPath) {
        const head = document.createElement("li");
        head.className = "page";
        const title = document.createElement("span");
        title.textContent = hit.title;
        const where = document.createElement("small");
        where.textContent = hit.relative;
        head.append(title, where);
        items.push(head);
        lastPath = hit.path;
      }
      const li = document.createElement("li");
      li.className = "hit";
      li.title = t("Ligne {0}", hit.line);
      // Le passage trouvé en gras (le reste en texte simple, sans HTML).
      const i = hit.snippet.indexOf(hit.matched);
      const strong = document.createElement("strong");
      strong.textContent = hit.matched;
      if (i >= 0) li.append(hit.snippet.slice(0, i), strong, hit.snippet.slice(i + hit.matched.length));
      else li.append(hit.snippet);
      li.addEventListener("click", async () => {
        this.searchDialog.close();
        if (hit.path !== this.options.currentPath()) await this.options.openPage(hit.path);
        if (hit.path === this.options.currentPath()) this.options.reveal(hit.matched);
      });
      items.push(li);
    }
    if (!items.length) {
      const li = document.createElement("li");
      li.className = "empty";
      li.textContent = t("Rien trouvé dans les pages.");
      items.push(li);
    } else if (hits.length >= 300) {
      const li = document.createElement("li");
      li.className = "empty";
      li.textContent = t("Beaucoup de résultats : seuls les 300 premiers sont montrés.");
      items.push(li);
    }
    this.searchList.replaceChildren(...items);
  }

  /** Nouvelle page : dans le dossier de la page ouverte, sinon à la racine. */
  async newPage() {
    if (!this.folder) return;
    const current = this.options.currentPath();
    const dir = this.contains(current) ? parentOf(current!) : this.folder;
    const title = await this.options.askText(t("Nouvelle page"), t("Titre de la page"), "", t("Créer"));
    if (!title?.trim()) return;
    try {
      const path = await invoke<string>("create_wiki_page", { folder: dir, title });
      await this.refresh();
      await this.options.openPage(path);
    } catch (e) {
      alert(tMessage(e));
    }
  }
}
