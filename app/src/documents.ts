// Onglets des documents ouverts, en haut de la fenêtre. Les onglets internes à
// un document sont dans tabs.ts.
//
// Un seul éditeur sert à tous les documents : les documents non affichés sont
// conservés dans `parked`, historique d'annulation compris. Au lancement, seul
// le document affiché est lu ; les autres le sont à leur premier affichage.
//
// Ce fichier gère l'affichage des onglets ; l'ouverture, la fermeture et le
// changement de document sont dans main.ts (« Documents ouverts »).

import type { TabNode } from "./tabs";
import type { PageSetup } from "./extensions/pagination";
import type { StyleSheet } from "./stylesheet";
import { shortcutLabel } from "./platform";
import { t } from "./i18n";

/** État d'un document non affiché. */
export interface Parked {
  tabs: { roots: TabNode[]; activeId: string };
  page: PageSetup;
  styles: StyleSheet;
  /** Modifications non enregistrées (échec d'enregistrement). */
  dirty: boolean;
  edits: number;
  conflict: boolean;
  /** Défilement de la page. */
  scroll: number;
}

export interface OpenDoc {
  /**
   * Identifiant du document pendant qu'il est ouvert ; pour un document sans
   * titre, nom de son brouillon.
   */
  id: string;
  path: string | null;
  /** Guide intégré : jamais enregistré. */
  guide: boolean;
  /** `null` : document affiché ou pas encore lu. */
  parked: Parked | null;
  /**
   * Rang de la dernière visite : à la fermeture, le document visité
   * précédemment est affiché.
   */
  visit: number;
}

export function newDoc(path: string | null = null, id = Math.random().toString(36).slice(2, 12)): OpenDoc {
  return { id, path, guide: false, parked: null, visit: 0 };
}

/**
 * Clé du document pour ses versions et sa position : chemin ou brouillon.
 * `null` : ancien brouillon unique.
 */
export const docKey = (doc: OpenDoc): string | null => doc.path ?? (doc.id ? `brouillon:${doc.id}` : null);

const baseName = (path: string) => path.split(/[\\/]/).pop()!;
const folderName = (path: string) => path.split(/[\\/]/).at(-2) ?? "";

/** Libellés des onglets ; les fichiers homonymes affichent aussi leur dossier. */
export function docLabels(docs: OpenDoc[]): string[] {
  let untitled = 0;
  return docs.map((doc) => {
    if (doc.guide) return t("Guide de Typing Machine");
    if (!doc.path) return ++untitled > 1 ? `${t("Sans titre")} ${untitled}` : t("Sans titre");
    const name = baseName(doc.path);
    const twin = docs.some((d) => d !== doc && d.path && baseName(d.path) === name);
    return twin ? `${name} — ${folderName(doc.path)}` : name;
  });
}

interface Options {
  docs: () => OpenDoc[];
  current: () => OpenDoc;
  show: (doc: OpenDoc) => void;
  close: (doc: OpenDoc) => void;
  create: () => void;
  /** Appelé après un changement d'ordre par glisser-déposer. */
  moved: () => void;
  menu: (doc: OpenDoc, tab: HTMLElement) => void;
}

export class DocBar {
  private list = document.querySelector<HTMLElement>("#doc-tabs")!;
  private dragged: OpenDoc | null = null;
  private shown = "";

  constructor(private options: Options) {
    document.querySelector("#doc-new")!.addEventListener("click", () => options.create());
    // La molette fait défiler les onglets horizontalement.
    this.list.addEventListener("wheel", (e) => {
      if (!e.deltaX) this.list.scrollLeft += e.deltaY;
    }, { passive: true });
    // Clavier : flèches pour changer d'onglet, Suppr pour fermer.
    this.list.addEventListener("keydown", (e) => {
      const tabs = [...this.list.querySelectorAll<HTMLElement>(".doc-tab")];
      const index = tabs.indexOf((e.target as HTMLElement).closest(".doc-tab") as HTMLElement);
      if (index < 0) return;
      const doc = options.docs()[index];
      if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
        tabs[(index + (e.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length].focus();
      } else if (e.key === "Enter" || e.key === " ") options.show(doc);
      else if (e.key === "Delete") options.close(doc);
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
  }

  render() {
    const docs = this.options.docs();
    const current = this.options.current();
    const labels = docLabels(docs);
    // Rien n'a changé : pas de nouveau rendu (appelé à chaque enregistrement).
    const key = JSON.stringify([current.id, docs.map((d, i) => [d.id, d.path, labels[i], !!d.parked?.dirty])]);
    if (key === this.shown) return;
    this.shown = key;
    this.list.replaceChildren(...docs.map((doc, i) => this.tab(doc, labels[i], doc === current)));
    this.list.querySelector(".doc-tab.active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  private tab(doc: OpenDoc, label: string, active: boolean) {
    const tab = document.createElement("div");
    tab.className = "doc-tab";
    tab.classList.toggle("active", active);
    tab.classList.toggle("unsaved", !!doc.parked?.dirty);
    tab.setAttribute("role", "tab");
    tab.setAttribute("aria-selected", String(active));
    tab.tabIndex = active ? 0 : -1;
    tab.title = doc.path ?? (doc.guide ? label : t("Document pas encore enregistré"));
    const name = document.createElement("span");
    name.className = "doc-tab-name";
    name.textContent = label;
    const close = document.createElement("button");
    close.type = "button";
    close.className = "doc-tab-close";
    close.textContent = "×";
    close.tabIndex = -1;
    close.title = active ? `${t("Fermer")} (${shortcutLabel("⌘W")})` : t("Fermer");
    close.setAttribute("aria-label", `${t("Fermer")} : ${label}`);
    close.addEventListener("click", (e) => {
      e.stopPropagation();
      this.options.close(doc);
    });
    tab.append(name, close);

    tab.addEventListener("click", () => this.options.show(doc));
    // Clic du milieu : fermer.
    tab.addEventListener("mousedown", (e) => e.button === 1 && e.preventDefault());
    tab.addEventListener("auxclick", (e) => e.button === 1 && this.options.close(doc));
    tab.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      this.options.menu(doc, tab);
    });

    tab.draggable = true;
    tab.addEventListener("dragstart", (e) => {
      this.dragged = doc;
      e.dataTransfer!.effectAllowed = "move";
      e.dataTransfer!.setData("application/x-typing-machine", doc.id);
    });
    tab.addEventListener("dragover", (e) => {
      if (!this.dragged || this.dragged === doc) return;
      e.preventDefault();
      this.clearMarks();
      tab.classList.add(this.after(tab, e) ? "drop-after" : "drop-before");
    });
    tab.addEventListener("drop", (e) => {
      const moving = this.dragged;
      if (!moving || moving === doc) return;
      e.preventDefault();
      const docs = this.options.docs();
      docs.splice(docs.indexOf(moving), 1);
      docs.splice(docs.indexOf(doc) + (this.after(tab, e) ? 1 : 0), 0, moving);
      this.options.moved();
    });
    tab.addEventListener("dragend", () => {
      this.dragged = null;
      this.clearMarks();
    });
    return tab;
  }

  private after(tab: HTMLElement, e: DragEvent) {
    const box = tab.getBoundingClientRect();
    return e.clientX > box.left + box.width / 2;
  }

  private clearMarks() {
    for (const el of this.list.querySelectorAll(".drop-before, .drop-after")) el.classList.remove("drop-before", "drop-after");
  }
}
