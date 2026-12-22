// Documents ouverts : la rangée d'onglets tout en haut de la fenêtre, un par
// document, comme les onglets d'un navigateur. (Les onglets *dans* un
// document, eux, sont dans le panneau de gauche : voir tabs.ts.)
//
// Un seul éditeur sert pour tous les documents. Celui qu'on voit est dans
// l'éditeur ; les autres sont « rangés » (`parked`) avec tout ce qu'il faut
// pour les remettre à l'écran tels quels, l'historique d'annulation compris.
// Au lancement, seul le document affiché est lu : les autres le seront quand
// on cliquera sur leur onglet.
//
// Ce fichier dessine la rangée d'onglets. Passer d'un document à l'autre,
// ouvrir et fermer se passent dans main.ts (« Documents ouverts »).

import type { TabNode } from "./tabs";
import type { PageSetup } from "./extensions/pagination";
import type { StyleSheet } from "./stylesheet";
import { shortcutLabel } from "./platform";
import { t } from "./i18n";

/** Un document rangé pendant qu'on en regarde un autre. */
export interface Parked {
  tabs: { roots: TabNode[]; activeId: string };
  page: PageSetup;
  styles: StyleSheet;
  /** Modifications pas encore écrites (l'enregistrement a échoué). */
  dirty: boolean;
  edits: number;
  conflict: boolean;
  /** Défilement de la page. */
  scroll: number;
}

export interface OpenDoc {
  /** Repère du document pendant qu'il est ouvert ; sans titre, c'est aussi le nom de son brouillon. */
  id: string;
  path: string | null;
  /** Le guide intégré : jamais enregistré. */
  guide: boolean;
  /** `null` : c'est le document affiché, ou il n'a pas encore été lu. */
  parked: Parked | null;
  /** Rang de la dernière visite : en fermant un document, on revient au précédent. */
  visit: number;
}

export function newDoc(path: string | null = null, id = Math.random().toString(36).slice(2, 12)): OpenDoc {
  return { id, path, guide: false, parked: null, visit: 0 };
}

/**
 * La clé d'un document pour ses versions et sa place à l'écran : son chemin,
 * ou son brouillon. `null` : l'ancien brouillon unique.
 */
export const docKey = (doc: OpenDoc): string | null => doc.path ?? (doc.id ? `brouillon:${doc.id}` : null);

const baseName = (path: string) => path.split(/[\\/]/).pop()!;
const folderName = (path: string) => path.split(/[\\/]/).at(-2) ?? "";

/** Le nom de chaque onglet ; deux fichiers du même nom montrent aussi leur dossier. */
export function docLabels(docs: OpenDoc[]): string[] {
  let untitled = 0;
  return docs.map((doc) => {
    if (doc.guide) return t("Guide de Text Machine");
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
  /** L'ordre a changé (glisser-déposer). */
  moved: () => void;
  menu: (doc: OpenDoc, tab: HTMLElement) => void;
}

export class DocBar {
  private list = document.querySelector<HTMLElement>("#doc-tabs")!;
  private dragged: OpenDoc | null = null;
  private shown = "";

  constructor(private options: Options) {
    document.querySelector("#doc-new")!.addEventListener("click", () => options.create());
    // La molette fait défiler la rangée quand il y a beaucoup d'onglets.
    this.list.addEventListener("wheel", (e) => {
      if (!e.deltaX) this.list.scrollLeft += e.deltaY;
    }, { passive: true });
    // Clavier : flèches pour passer d'un onglet à l'autre, Suppr pour fermer.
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
    // Rien de nouveau : on ne redessine pas (un enregistrement passe par ici).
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
    // Clic du milieu : fermer, comme dans un navigateur.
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
      e.dataTransfer!.setData("application/x-text-machine", doc.id);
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
