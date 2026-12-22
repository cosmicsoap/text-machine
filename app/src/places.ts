// Reprendre là où l'on en était : pour chaque document, l'onglet affiché, le
// curseur et le haut de l'écran sont retenus (dans les réglages de la fenêtre,
// jamais dans le fichier), et retrouvés à la réouverture.

import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/core";
import type { TabTree } from "./tabs";

interface Place {
  /** Rang et titre de l'onglet : les fichiers Word ne gardent pas son identifiant. */
  tab: number;
  title: string;
  /** Position du curseur dans l'onglet. */
  pos: number;
  /** Position du texte en haut de l'écran. */
  top: number | null;
}

const KEY = "tm.places";
const MAX_PLACES = 100;

export class Places {
  private timer: number | undefined;
  /** Vrai pendant qu'on remet l'écran en place : rien à retenir. */
  private restoring = 0;

  constructor(
    private deps: {
      editor: Editor;
      tabs: TabTree;
      desk: HTMLElement;
      /** Document affiché ("" : le brouillon), ou null s'il n'y a rien à retenir. */
      current: () => string | null;
    },
  ) {
    deps.editor.on("selectionUpdate", () => this.schedule());
    deps.desk.addEventListener("scroll", () => this.schedule(), { passive: true });
    // L'utilisateur bouge pendant la remise en place : il a la main.
    for (const type of ["wheel", "mousedown", "keydown", "touchstart"]) {
      window.addEventListener(type, () => (this.restoring = 0), { capture: true, passive: true });
    }
  }

  private read(): [string, Place][] {
    try {
      const list = JSON.parse(localStorage.getItem(KEY) ?? "[]");
      return Array.isArray(list) ? list : [];
    } catch {
      return [];
    }
  }

  schedule() {
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => this.save(), 500);
  }

  /** Un autre document arrive : ne plus rien retenir pour celui d'avant. */
  cancel() {
    window.clearTimeout(this.timer);
    this.restoring = 0;
  }

  /** Un fichier a changé de nom : sa place le suit. */
  rename(from: string, to: string) {
    const list = this.read()
      .filter(([k]) => k !== to)
      .map(([k, place]): [string, Place] => [k === from ? to : k, place]);
    try {
      localStorage.setItem(KEY, JSON.stringify(list));
    } catch {
      /* pas grave */
    }
  }

  save() {
    window.clearTimeout(this.timer);
    const key = this.deps.current();
    if (key === null || this.restoring) return;
    const { editor, tabs, desk } = this.deps;
    const flat = tabs.flat();
    const tab = flat.findIndex((e) => e.node.id === tabs.activeId);
    if (tab < 0) return;
    const paper = editor.view.dom.getBoundingClientRect();
    const top = editor.view.posAtCoords({
      left: paper.left + paper.width / 2,
      top: desk.getBoundingClientRect().top + 8,
    });
    const place: Place = {
      tab,
      title: flat[tab].node.title,
      pos: editor.state.selection.head,
      top: desk.scrollTop > 0 ? (top?.pos ?? null) : null,
    };
    const list = this.read().filter(([k]) => k !== key);
    list.unshift([key, place]);
    try {
      localStorage.setItem(KEY, JSON.stringify(list.slice(0, MAX_PLACES)));
    } catch {
      /* pas grave */
    }
  }

  /** Remet l'onglet, le curseur et l'écran où ils étaient dans ce document. */
  restore(key: string) {
    const place = this.read().find(([k]) => k === key)?.[1];
    if (!place) return;
    const { editor, tabs, desk } = this.deps;
    const flat = tabs.flat();
    const found = flat[place.tab]?.node.title === place.title ? flat[place.tab] : flat.find((e) => e.node.title === place.title);
    if (!found) return;
    tabs.activate(found.node.id);
    const { doc } = editor.state;
    const clamp = (pos: number) => Math.max(0, Math.min(pos, doc.content.size));
    const selection = TextSelection.near(doc.resolve(clamp(place.pos)));
    editor.view.dispatch(editor.state.tr.setSelection(selection).setMeta("addToHistory", false));
    if (place.top === null) return;
    const top = clamp(place.top);
    const turn = Date.now();
    this.restoring = turn;
    const scroll = () => {
      // Un lien suivi, un autre onglet ou l'utilisateur ont pris le relais.
      if (this.restoring !== turn) return;
      if (tabs.activeId !== found.node.id || !editor.state.selection.eq(selection)) return void (this.restoring = 0);
      try {
        desk.scrollTop += editor.view.coordsAtPos(top).top - desk.getBoundingClientRect().top - 8;
      } catch {
        /* texte pas encore affiché : au prochain essai */
      }
    };
    // Plusieurs fois : les pages et les polices se mettent en place peu à peu.
    scroll();
    requestAnimationFrame(scroll);
    window.setTimeout(scroll, 200);
    window.setTimeout(() => {
      scroll();
      if (this.restoring === turn) this.restoring = 0;
    }, 800);
  }
}
