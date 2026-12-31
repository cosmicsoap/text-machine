// Vue « Plan » du panneau de gauche : une fiche par onglet, avec sa
// description, son objectif et ses compteurs.
//
// Les données sont dans les onglets (`TabNode`) et enregistrées dans le
// document. L'unité et l'affichage des numéros sont des préférences.
//
// Un chapitre compte aussi le texte de ses sous-onglets ; sans objectif, il
// prend la somme des leurs.

import type { JSONContent } from "@tiptap/core";
import { percent } from "./goals";
import { LOCALE, t, tp } from "./i18n";
import { ICONS } from "./icons";
import { popup, SEP, type MenuItem } from "./menus";
import { MAX_TAB_LEVEL, type TabNode, type TabTree } from "./tabs";

export interface PlanCount {
  words: number;
  characters: number;
}

interface Options {
  root: HTMLElement;
  tabs: TabTree;
  count: (doc: JSONContent) => Promise<PlanCount>;
  /** Supprime un onglet, après confirmation. */
  remove: (node: TabNode) => void;
  /** Met le curseur dans le texte. */
  focusText: () => void;
  getPref: (key: string, fallback: string) => string;
  setPref: (key: string, value: string) => void;
}

/** Signes par mot, espace comprise, pour passer d'une unité à l'autre. */
const SIGNS_PER_WORD = 6;

type Where = "before" | "after" | "inside";

const num = (n: number) => n.toLocaleString(LOCALE);

export class PlanView {
  private list: HTMLUListElement;
  private outside: HTMLElement;
  private total: HTMLElement;
  private unit: HTMLSelectElement;
  /** Structure affichée : les fiches ne sont recréées que si elle change. */
  private shape = "";
  /** Compteurs par onglet, avec le contenu compté. */
  private counts = new Map<string, { source: object; count: PlanCount }>();
  private pending = new Map<string, object>();
  private dragged: string | null = null;

  constructor(private options: Options) {
    const $ = <T extends HTMLElement>(selector: string) => options.root.querySelector<T>(selector)!;
    this.list = $("#plan-cards");
    this.outside = $("#plan-outside");
    this.total = $("#plan-total");
    this.unit = $("#plan-unit");
    this.unit.value = this.inSigns ? "signs" : "words";
    this.unit.addEventListener("change", () => {
      options.setPref("planUnit", this.unit.value);
      this.refresh();
    });
    $("#plan-add").addEventListener("click", () => this.add());
  }

  private get inSigns() {
    return this.options.getPref("planUnit", "words") === "signs";
  }

  private get numbered() {
    return this.options.getPref("planNumbers", "1") === "1";
  }

  // --- Onglets du plan -------------------------------------------------------

  /** Les onglets Post-it ne font jamais partie du plan. */
  private inPlan(node: TabNode) {
    return !node.outsidePlan && !this.options.tabs.isBoard(node);
  }

  /** Onglets du plan et onglets en dehors, dans l'ordre du document. */
  private split() {
    const inside: { node: TabNode; depth: number; label: string; hidden: boolean }[] = [];
    const outside: { node: TabNode; depth: number }[] = [];
    const walk = (nodes: TabNode[], depth: number, prefix: string | null, hidden: boolean, out: boolean) => {
      let rank = 0;
      for (const node of nodes) {
        if (out || !this.inPlan(node)) {
          outside.push({ node, depth });
          walk(node.children, depth + 1, null, false, true);
          continue;
        }
        // Un onglet sans numéro n'en donne pas à ses sous-onglets.
        const number = prefix === null || node.unnumbered ? null : `${prefix}${++rank}`;
        inside.push({ node, depth, label: number === null ? "" : depth ? number : `${number}.`, hidden });
        walk(node.children, depth + 1, number === null ? null : `${number}.`, hidden || !node.expanded, false);
      }
    };
    walk(this.options.tabs.roots, 0, "", false, false);
    return { inside, outside };
  }

  private children(node: TabNode) {
    return node.children.filter((c) => this.inPlan(c));
  }

  // --- Compteurs et objectifs --------------------------------------------------

  private source(node: TabNode): object {
    const { tabs } = this.options;
    return tabs.docOf(node) ?? node.json;
  }

  /** Compte connu d'un onglet ; relancé si son contenu a changé. */
  private countOf(node: TabNode): PlanCount {
    const source = this.source(node);
    const known = this.counts.get(node.id);
    if (known?.source !== source && this.pending.get(node.id) !== source) {
      this.pending.set(node.id, source);
      void this.options.count(this.options.tabs.documentOf(node)).then((count) => {
        if (this.pending.get(node.id) !== source) return;
        this.pending.delete(node.id);
        this.counts.set(node.id, { source, count });
        this.refresh();
      });
    }
    return known?.count ?? { words: 0, characters: 0 };
  }

  private written(node: TabNode): number {
    const count = this.countOf(node);
    const own = this.inSigns ? count.characters : count.words;
    return this.children(node).reduce((sum, c) => sum + this.written(c), own);
  }

  private ownGoal(node: TabNode): number {
    return this.inSigns ? node.goalSigns || node.goal * SIGNS_PER_WORD : node.goal;
  }

  private goal(node: TabNode): number {
    return this.ownGoal(node) || this.children(node).reduce((sum, c) => sum + this.goal(c), 0);
  }

  private setGoal(node: TabNode, value: number) {
    this.options.tabs.edit(
      node.id,
      this.inSigns
        ? { goalSigns: value, goal: value ? Math.max(1, Math.round(value / SIGNS_PER_WORD)) : 0 }
        : { goal: value, goalSigns: 0 },
    );
    this.refresh();
  }

  // --- Affichage -----------------------------------------------------------------

  get visible() {
    return !this.options.root.hidden && !this.options.root.parentElement!.hidden;
  }

  /** Met la vue à jour, en gardant les fiches (et le curseur) si possible. */
  render() {
    if (!this.visible) return;
    const { inside, outside } = this.split();
    const { numbered } = this;
    const shape = JSON.stringify([
      numbered,
      inside.map((e) => [e.node.id, e.depth, e.label, e.hidden, this.children(e.node).length, e.node.expanded]),
      outside.map((e) => [e.node.id, e.node.title]),
    ]);
    if (shape !== this.shape) {
      this.shape = shape;
      this.list.replaceChildren(
        ...inside.filter((e) => !e.hidden).map((e) => this.card(e.node, e.depth, numbered ? e.label : "")),
      );
      this.outside.hidden = !outside.length;
      this.outside.querySelector("ul")!.replaceChildren(...outside.map((e) => this.outsideRow(e.node, e.depth)));
    }
    this.refresh();
    for (const field of this.list.querySelectorAll("textarea")) grow(field);
  }

  /** Met à jour les valeurs sans recréer les fiches. */
  refresh() {
    if (!this.visible) return;
    const { tabs } = this.options;
    const setValue = (field: HTMLInputElement | HTMLTextAreaElement, value: string) => {
      if (field !== document.activeElement && field.value !== value) field.value = value;
    };
    for (const card of this.list.querySelectorAll<HTMLElement>(".plan-card")) {
      const node = tabs.find(card.dataset.id!)?.node;
      if (!node) continue;
      const written = this.written(node);
      const goal = this.goal(node);
      const p = percent(written, goal);
      card.classList.toggle("active", node.id === tabs.activeId);
      card.classList.toggle("done", goal > 0 && written >= goal);
      setValue(card.querySelector(".plan-title")!, node.title);
      setValue(card.querySelector("textarea")!, node.description);
      const bar = card.querySelector<HTMLElement>(".goal-bar")!;
      bar.style.visibility = goal ? "" : "hidden";
      (bar.firstElementChild as HTMLElement).style.width = `${p}%`;
      card.querySelector(".plan-written")!.textContent = num(written);
      const field = card.querySelector<HTMLInputElement>(".plan-goal")!;
      const own = this.ownGoal(node);
      setValue(field, own ? num(own) : "");
      field.placeholder = goal ? num(goal) : t("objectif");
      const subs = this.children(node).length;
      const note = card.querySelector<HTMLElement>(".plan-subs")!;
      note.hidden = !subs;
      note.textContent = subs ? tp(subs, "Total avec {0} sous-onglet", "Total avec {0} sous-onglets", num(subs)) : "";
    }
    for (const row of this.outside.querySelectorAll<HTMLElement>("[data-id]")) {
      row.classList.toggle("active", row.dataset.id === tabs.activeId);
    }

    const top = tabs.roots.filter((n) => this.inPlan(n));
    const written = top.reduce((sum, n) => sum + this.written(n), 0);
    const goal = top.reduce((sum, n) => sum + this.goal(n), 0);
    const shown = goal ? `${num(written)} / ${num(goal)}` : num(written);
    const text = this.inSigns ? tp(goal || written, "{0} signe", "{0} signes", shown) : tp(goal || written, "{0} mot", "{0} mots", shown);
    this.total.classList.toggle("done", goal > 0 && written >= goal);
    this.total.querySelector(".plan-numbers")!.textContent = goal ? `${text} (${Math.round((written / goal) * 100)} %)` : text;
    const bar = this.total.querySelector<HTMLElement>(".goal-bar")!;
    bar.hidden = !goal;
    (bar.firstElementChild as HTMLElement).style.width = `${percent(written, goal)}%`;
  }

  private card(node: TabNode, depth: number, label: string): HTMLLIElement {
    const { tabs } = this.options;
    const li = document.createElement("li");
    li.className = "plan-card";
    li.dataset.id = node.id;
    li.style.marginLeft = `${depth * 20}px`;
    li.innerHTML = `
      <span class="plan-grip" draggable="true">${ICONS.grip}</span>
      <div class="plan-head">
        <button type="button" class="round plan-fold">${ICONS.caret}</button>
        <span class="plan-number"></span>
        <input class="plan-title" type="text" autocomplete="off" />
        <button type="button" class="round plan-more">${ICONS.more}</button>
      </div>
      <textarea class="plan-description" rows="1"></textarea>
      <div class="plan-count">
        <span class="goal-bar"><span></span></span>
        <span class="plan-written"></span> /
        <input class="plan-goal" type="text" inputmode="numeric" autocomplete="off" />
      </div>
      <div class="plan-subs"></div>`;
    const $ = <T extends HTMLElement>(selector: string) => li.querySelector<T>(selector)!;

    const fold = $<HTMLButtonElement>(".plan-fold");
    fold.hidden = !this.children(node).length;
    fold.title = node.expanded ? t("Masquer les sous-onglets") : t("Afficher les sous-onglets");
    fold.setAttribute("aria-label", fold.title);
    fold.setAttribute("aria-expanded", String(node.expanded));
    fold.addEventListener("click", () => {
      node.expanded = !node.expanded;
      this.render();
      this.list.querySelector<HTMLElement>(`[data-id="${node.id}"] .plan-fold`)?.focus();
    });
    const number = $(".plan-number");
    number.textContent = label;
    number.hidden = !label;

    const title = $<HTMLInputElement>(".plan-title");
    title.value = node.title;
    title.setAttribute("aria-label", t("Nom de l'onglet"));
    title.addEventListener("input", () => {
      if (title.value.trim()) tabs.edit(node.id, { title: title.value.trim() });
    });
    title.addEventListener("blur", () => (title.value = node.title));

    const description = $<HTMLTextAreaElement>(".plan-description");
    description.value = node.description;
    description.placeholder = t("Description");
    description.setAttribute("aria-label", t("Description"));
    description.addEventListener("input", () => {
      tabs.edit(node.id, { description: description.value });
      grow(description);
    });

    const goal = $<HTMLInputElement>(".plan-goal");
    goal.setAttribute("aria-label", t("Objectif"));
    goal.addEventListener("input", () => this.setGoal(node, Math.min(99_999_999, Number(goal.value.replace(/\D/g, "")) || 0)));
    goal.addEventListener("blur", () => window.setTimeout(() => this.refresh(), 0));

    for (const field of [title, description, goal]) {
      // Le texte du chapitre s'affiche dès que l'on touche à sa fiche.
      field.addEventListener("focus", () => tabs.activate(node.id));
      field.addEventListener("keydown", (event) => {
        const e = event as KeyboardEvent;
        if (e.isComposing) return;
        if (e.key === "Escape" || (e.key === "Enter" && field !== description)) {
          e.preventDefault();
          this.options.focusText();
        }
      });
    }

    const more = $<HTMLButtonElement>(".plan-more");
    more.title = t("Options de l'onglet");
    more.setAttribute("aria-label", more.title);
    const menu = () => popup(more, this.cardMenu(node, depth), { align: "left" });
    more.addEventListener("click", menu);
    li.addEventListener("contextmenu", (e) => {
      if ((e.target as HTMLElement).matches("input, textarea")) return;
      e.preventDefault();
      menu();
    });
    li.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).closest("input, textarea, button, .plan-grip")) return;
      tabs.activate(node.id);
      this.options.focusText();
    });
    this.setupDrag(li, node);
    return li;
  }

  private outsideRow(node: TabNode, depth: number): HTMLLIElement {
    const li = document.createElement("li");
    li.dataset.id = node.id;
    const open = document.createElement("button");
    open.type = "button";
    open.className = "plan-outside-title";
    open.textContent = node.title;
    open.addEventListener("click", () => {
      this.options.tabs.activate(node.id);
      this.options.focusText();
    });
    const more = document.createElement("button");
    more.type = "button";
    more.className = "round";
    more.innerHTML = ICONS.more;
    more.title = t("Options de l'onglet");
    more.setAttribute("aria-label", more.title);
    more.addEventListener("click", () => popup(more, this.cardMenu(node, depth), { align: "left" }));
    li.append(open, more);
    return li;
  }

  private cardMenu(node: TabNode, depth: number): MenuItem[] {
    const { tabs, remove } = this.options;
    const deletion = { label: t("Supprimer"), disabled: tabs.count() === 1, action: () => remove(node) };
    if (!this.inPlan(node) || tabs.ancestors(node.id).some((a) => !this.inPlan(a))) {
      // Un onglet Post-it, ou placé dans un onglet hors du plan, n'y entre pas.
      const back = { label: t("Remettre dans le plan"), action: () => this.change(node, { outsidePlan: false }) };
      return node.outsidePlan && !tabs.isBoard(node) ? [back, SEP, deletion] : [deletion];
    }
    const move = (delta: -1 | 1): MenuItem => {
      const siblings = (tabs.ancestors(node.id)[0]?.children ?? tabs.roots).filter((n) => this.inPlan(n));
      const target = siblings[siblings.indexOf(node) + delta];
      return {
        label: delta < 0 ? t("Monter") : t("Descendre"),
        disabled: !target,
        action: () => tabs.moveTo(node.id, target.id, delta < 0 ? "before" : "after"),
      };
    };
    return [
      { label: t("Ajouter un sous-onglet"), disabled: depth >= MAX_TAB_LEVEL - 1, action: () => this.add(node.id) },
      move(-1),
      move(1),
      SEP,
      { label: t("Numéroter"), checked: !node.unnumbered, disabled: !this.numbered, action: () => this.change(node, { unnumbered: !node.unnumbered }) },
      { label: t("Sortir du plan (garde le texte)"), action: () => this.change(node, { outsidePlan: true }) },
      SEP,
      deletion,
    ];
  }

  private change(node: TabNode, patch: Partial<Pick<TabNode, "unnumbered" | "outsidePlan">>) {
    this.options.tabs.edit(node.id, patch);
    this.render();
  }

  private add(parentId?: string) {
    const node = this.options.tabs.add({ parentId });
    if (!node) return;
    this.render();
    const field = this.list.querySelector<HTMLInputElement>(`[data-id="${node.id}"] .plan-title`);
    field?.focus();
    field?.select();
    field?.closest("li")?.scrollIntoView({ block: "nearest" });
  }

  // --- Glisser-déposer -------------------------------------------------------------

  private clearMarks() {
    for (const el of this.list.querySelectorAll(".drop-before, .drop-after, .drop-inside")) {
      el.classList.remove("drop-before", "drop-after", "drop-inside");
    }
  }

  /**
   * Destination selon la hauteur du pointeur : haut de la fiche = avant,
   * bas = après, milieu = dans l'onglet. Sous une fiche dont les sous-onglets
   * sont affichés, l'onglet devient le premier d'entre eux.
   */
  private zone(card: HTMLElement, node: TabNode, clientY: number): { id: string; where: Where; mark: Where } | null {
    const { tabs } = this.options;
    if (!this.dragged) return null;
    const r = card.getBoundingClientRect();
    const y = (clientY - r.top) / r.height;
    const first = node.expanded ? this.children(node)[0] : undefined;
    const allowed = (mark: Where) => {
      const [id, where]: [string, Where] = mark === "after" && first ? [first.id, "before"] : [node.id, mark];
      return id === this.dragged || tabs.canMoveTo(this.dragged!, id, where) ? { id, where, mark } : null;
    };
    const wanted = allowed(y < 0.3 ? "before" : y > 0.7 ? "after" : "inside");
    return wanted ?? allowed(y < 0.5 ? "before" : "after");
  }

  private setupDrag(card: HTMLElement, node: TabNode) {
    const grip = card.querySelector<HTMLElement>(".plan-grip")!;
    grip.title = t("Glisser pour déplacer");
    grip.addEventListener("dragstart", (e) => {
      this.dragged = node.id;
      e.dataTransfer?.setData("text/plain", node.title);
      if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
      e.dataTransfer?.setDragImage(card, 12, 20);
      card.classList.add("dragging");
    });
    grip.addEventListener("dragend", () => {
      this.dragged = null;
      card.classList.remove("dragging");
      this.clearMarks();
    });
    card.addEventListener("dragover", (e) => {
      const zone = this.zone(card, node, e.clientY);
      if (!zone) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
      this.clearMarks();
      card.classList.add(`drop-${zone.mark}`);
    });
    card.addEventListener("dragleave", () => card.classList.remove("drop-before", "drop-after", "drop-inside"));
    card.addEventListener("drop", (e) => {
      const zone = this.zone(card, node, e.clientY);
      const id = this.dragged;
      this.clearMarks();
      if (!zone || !id) return;
      e.preventDefault();
      e.stopPropagation();
      this.options.tabs.moveTo(id, zone.id, zone.where);
    });
  }
}

/** Ajuste la hauteur d'une description à son contenu. */
function grow(field: HTMLTextAreaElement) {
  field.style.height = "auto";
  field.style.height = `${field.scrollHeight + 2}px`;
}
