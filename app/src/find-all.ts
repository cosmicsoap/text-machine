// Rechercher et remplacer dans tous les onglets (case « Tous les onglets »
// de la barre de recherche, ⌘F).
//
// La barre de recherche ordinaire ne voit que l'onglet affiché. Avec la
// case cochée, une liste montre les résultats de tous les onglets, rangés
// par onglet, chacun avec un peu de texte autour. Si « Remplacer par » est
// rempli, chaque ligne montre aussi le résultat (avant → après), et une case
// permet de laisser de côté un résultat. « Remplacer les cochés » change
// tout d'un coup ; chaque onglet garde son historique, ⌘Z y annule le
// remplacement.

import type { Editor } from "@tiptap/core";
import { TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { findMatches, searchKey, type Match } from "./extensions/search";
import type { TabTree } from "./tabs";

import { t, tp, num } from "./i18n";

/** Un résultat : où il est, et le texte autour. */
interface Hit extends Match {
  tabId: string;
  /** Rang dans son onglet (pour le retrouver au moment de remplacer). */
  index: number;
  before: string;
  found: string;
  after: string;
}

const CONTEXT = 40;
/** Au-delà, la liste s'arrête (on peut toujours tout remplacer). */
const MAX_SHOWN = 500;

function hitsIn(state: EditorState, tabId: string, query: string, caseSensitive: boolean): Hit[] {
  const { doc } = state;
  return findMatches(doc, query, caseSensitive).map((m, index) => {
    const $from = doc.resolve(m.from);
    const start = $from.start();
    const end = $from.end();
    const text = (a: number, b: number) => doc.textBetween(a, b, " ", " ");
    const beforeStart = Math.max(start, m.from - CONTEXT);
    const afterEnd = Math.min(end, m.to + CONTEXT);
    return {
      ...m,
      tabId,
      index,
      before: (beforeStart > start ? "…" : "") + text(beforeStart, m.from),
      found: text(m.from, m.to),
      after: text(m.to, afterEnd) + (afterEnd < end ? "…" : ""),
    };
  });
}

/** Remplace, de la fin vers le début (les positions avant ne bougent pas). */
function replaceIn(tr: Transaction, matches: Match[], replacement: string) {
  for (const m of [...matches].sort((a, b) => b.from - a.from)) {
    if (replacement) tr.insertText(replacement, m.from, m.to);
    else tr.delete(m.from, m.to);
  }
  return tr;
}

export class FindAll {
  private box = document.getElementById("find-results") as HTMLElement;
  private toggle = document.getElementById("find-all") as HTMLInputElement;
  private hits: Hit[] = [];
  /** Résultats décochés (« onglet:rang »). */
  private skipped = new Set<string>();

  constructor(
    private editor: Editor,
    private tabs: TabTree,
    private input: () => { query: string; replacement: string; caseSensitive: boolean },
    /** Après un remplacement : marquer le document modifié, compter… */
    private afterReplace: (count: number, tabCount: number) => void,
  ) {
    this.box.addEventListener("click", (e) => this.click(e));
    this.box.addEventListener("change", (e) => {
      const box = (e.target as HTMLElement).closest<HTMLInputElement>("input[data-hit]");
      if (!box) return;
      if (box.checked) this.skipped.delete(box.dataset.hit!);
      else this.skipped.add(box.dataset.hit!);
      this.renderFooter();
    });
  }

  /** La case « Tous les onglets » est-elle cochée (et utile) ? */
  get on() {
    return this.toggle.checked && this.tabs.count() > 1;
  }

  /** Montre la case seulement s'il y a plusieurs onglets. */
  refreshToggle() {
    const label = this.toggle.closest("label") as HTMLElement;
    label.hidden = this.tabs.count() <= 1;
  }

  /** Recherche dans tous les onglets et redessine la liste. */
  run() {
    this.refreshToggle();
    const { query, caseSensitive } = this.input();
    if (!this.on || !query) {
      this.hits = [];
      this.box.hidden = true;
      return;
    }
    this.hits = [];
    for (const { node } of this.tabs.flat()) {
      this.hits.push(...hitsIn(this.tabs.stateOf(node), node.id, query, caseSensitive));
    }
    this.skipped.clear();
    this.render();
  }

  hide() {
    this.box.hidden = true;
  }

  private key(hit: Hit) {
    return `${hit.tabId}:${hit.index}`;
  }

  private render() {
    const { replacement } = this.input();
    this.box.replaceChildren();
    this.box.hidden = false;
    if (!this.hits.length) {
      const none = document.createElement("p");
      none.className = "find-results-empty";
      none.textContent = t("Aucun résultat dans les onglets.");
      this.box.append(none);
      return;
    }
    const list = document.createElement("div");
    list.className = "find-results-list";
    let lastTab = "";
    for (const hit of this.hits.slice(0, MAX_SHOWN)) {
      if (hit.tabId !== lastTab) {
        lastTab = hit.tabId;
        const title = document.createElement("div");
        title.className = "find-results-tab";
        const node = this.tabs.find(hit.tabId)?.node;
        const count = this.hits.filter((h) => h.tabId === hit.tabId).length;
        title.textContent = `${node?.title ?? ""} (${count})`;
        list.append(title);
      }
      const row = document.createElement("div");
      row.className = "find-result";
      const check = document.createElement("input");
      check.type = "checkbox";
      check.checked = !this.skipped.has(this.key(hit));
      check.dataset.hit = this.key(hit);
      check.title = t("Remplacer celui-ci");
      const text = document.createElement("button");
      text.type = "button";
      text.className = "find-result-text";
      text.dataset.tab = hit.tabId;
      text.dataset.index = String(hit.index);
      text.title = t("Aller à ce passage");
      text.append(hit.before);
      // Avec un remplacement : l'ancien texte barré, suivi du nouveau.
      const found = document.createElement(replacement ? "del" : "mark");
      found.textContent = hit.found;
      text.append(found);
      if (replacement) {
        const ins = document.createElement("ins");
        ins.textContent = replacement;
        text.append(ins);
      }
      text.append(hit.after);
      row.append(check, text);
      list.append(row);
    }
    if (this.hits.length > MAX_SHOWN) {
      const more = document.createElement("p");
      more.className = "find-results-empty";
      more.textContent = t("… et {0} autres.", this.hits.length - MAX_SHOWN);
      list.append(more);
    }
    const footer = document.createElement("div");
    footer.className = "find-results-footer";
    this.box.append(list, footer);
    this.renderFooter();
  }

  private renderFooter() {
    const footer = this.box.querySelector(".find-results-footer");
    if (!footer) return;
    const tabs = new Set(this.hits.map((h) => h.tabId)).size;
    const chosen = this.hits.filter((h) => !this.skipped.has(this.key(h))).length;
    const summary = document.createElement("span");
    summary.textContent =
      tp(this.hits.length, "{0} résultat", "{0} résultats", num(this.hits.length)) + " " + tp(tabs, "dans {0} onglet", "dans {0} onglets", num(tabs));
    const button = document.createElement("button");
    button.type = "button";
    button.className = "primary";
    button.dataset.findAll = "replace";
    button.disabled = chosen === 0;
    button.textContent = chosen === this.hits.length ? t("Remplacer tout") : tp(chosen, "Remplacer le {0} coché", "Remplacer les {0} cochés", num(chosen));
    footer.replaceChildren(summary, button);
  }

  private click(event: Event) {
    const target = event.target as HTMLElement;
    if (target.closest("[data-find-all='replace']")) {
      this.replaceChosen();
      return;
    }
    const text = target.closest<HTMLElement>(".find-result-text");
    if (text) this.goTo(text.dataset.tab!, Number(text.dataset.index));
  }

  /** Ouvre l'onglet du résultat et sélectionne le passage. */
  private goTo(tabId: string, index: number) {
    this.tabs.activate(tabId);
    const { query, caseSensitive } = this.input();
    const matches = findMatches(this.editor.state.doc, query, caseSensitive);
    const m = matches[index];
    if (!m) return;
    const { tr } = this.editor.state;
    tr.setMeta(searchKey, { query, caseSensitive, current: index });
    tr.setSelection(TextSelection.create(tr.doc, m.from, m.to)).scrollIntoView();
    this.editor.view.dispatch(tr);
    requestAnimationFrame(() =>
      this.editor.view.dom.querySelector(".search-match.current")?.scrollIntoView({ block: "center" }),
    );
  }

  /** Remplace les résultats cochés, dans tous les onglets. */
  replaceChosen() {
    const { query, caseSensitive, replacement } = this.input();
    if (!query) return;
    const chosen = (tabId: string, matches: Match[]) =>
      matches.filter((_, i) => !this.skipped.has(`${tabId}:${i}`));
    let count = 0;
    const changed = new Set<string>();
    // L'onglet affiché passe par l'éditeur (annulable avec ⌘Z).
    const active = this.tabs.activeId;
    const here = chosen(active, findMatches(this.editor.state.doc, query, caseSensitive));
    if (here.length) {
      this.editor.view.dispatch(replaceIn(this.editor.state.tr, here, replacement));
      count += here.length;
      changed.add(active);
    }
    // Les autres onglets : chacun dans son propre historique.
    this.tabs.updateHidden((state, node) => {
      const list = chosen(node.id, findMatches(state.doc, query, caseSensitive));
      if (!list.length) return null;
      count += list.length;
      changed.add(node.id);
      return replaceIn(state.tr, list, replacement);
    });
    this.afterReplace(count, changed.size);
    this.run();
  }
}
