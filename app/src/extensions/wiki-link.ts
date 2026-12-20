// « [[ » : insérer un lien vers une page du wiki, comme dans Obsidian.
//
// Dès qu'on tape « [[ » dans une page d'un dossier wiki, une petite liste des
// pages s'ouvre sous le curseur et se réduit pendant la frappe (« [[port »).
// ↑ ↓ pour choisir, Entrée ou Tab pour insérer, Échap pour fermer.
//
// Le lien inséré est un lien Markdown ordinaire : le titre de la page, vers
// son chemin relatif (« ../lieux/le-port.md »), lisible par tous les autres
// outils. On n'invente pas de syntaxe à part.

import { Extension } from "@tiptap/core";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

import { t } from "../i18n";

export interface WikiLinkChoice {
  title: string;
  /** Chemin affiché à côté du titre. */
  detail: string;
  /** Adresse du lien (chemin relatif depuis la page ouverte). */
  href: string;
}

export interface WikiLinkOptions {
  /** Pages qui correspondent à la recherche ; `null` hors d'un wiki. */
  search: (query: string) => WikiLinkChoice[] | null;
}

interface Active {
  /** Position du premier « [ ». */
  from: number;
  query: string;
}

const key = new PluginKey<{ dismissedAt: number | null }>("wikiLink");
const TRIGGER = /\[\[([^[\]\n]{0,80})$/;

/** « [[… » juste avant le curseur ? */
function activeAt(state: EditorState): Active | null {
  const { selection } = state;
  if (!selection.empty) return null;
  const $pos = selection.$from;
  if (!$pos.parent.isTextblock || $pos.parent.type.spec.code) return null;
  const before = $pos.parent.textBetween(0, $pos.parentOffset, undefined, "￼");
  const match = TRIGGER.exec(before);
  if (!match) return null;
  return { from: selection.from - match[0].length, query: match[1] };
}

class Popup {
  private el = document.createElement("ul");
  private choices: WikiLinkChoice[] = [];
  private index = 0;
  private active: Active | null = null;

  constructor(
    private view: EditorView,
    private options: WikiLinkOptions,
  ) {
    this.el.className = "wiki-link-popup";
    this.el.hidden = true;
    document.body.append(this.el);
  }

  update(view: EditorView) {
    this.view = view;
    const dismissed = key.getState(view.state)?.dismissedAt;
    const active = activeAt(view.state);
    const choices = active && active.from !== dismissed ? this.options.search(active.query) : null;
    if (!active || !choices) return this.hide();
    if (this.active?.query !== active.query) this.index = 0;
    this.active = active;
    this.choices = choices.slice(0, 12);
    this.render();
  }

  private render() {
    this.el.replaceChildren(
      ...this.choices.map((c, i) => {
        const li = document.createElement("li");
        li.classList.toggle("selected", i === this.index);
        const title = document.createElement("span");
        title.textContent = c.title;
        const detail = document.createElement("small");
        detail.textContent = c.detail;
        li.append(title, detail);
        li.addEventListener("mousedown", (e) => {
          e.preventDefault();
          this.index = i;
          this.choose();
        });
        return li;
      }),
    );
    if (!this.choices.length) {
      const li = document.createElement("li");
      li.className = "empty";
      li.textContent = t("Aucune page trouvée");
      this.el.append(li);
    }
    this.el.hidden = false;
    const at = this.view.coordsAtPos(this.active!.from);
    const box = this.el.getBoundingClientRect();
    this.el.style.left = `${Math.min(window.innerWidth - box.width - 8, at.left)}px`;
    const below = at.bottom + 4;
    this.el.style.top = `${below + box.height > window.innerHeight - 8 ? at.top - box.height - 4 : below}px`;
    this.el.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
  }

  hide() {
    this.active = null;
    this.el.hidden = true;
  }

  get open() {
    return !this.el.hidden && this.active !== null;
  }

  move(step: number) {
    if (!this.choices.length) return;
    this.index = (this.index + step + this.choices.length) % this.choices.length;
    this.render();
  }

  dismiss() {
    if (!this.active) return;
    this.view.dispatch(this.view.state.tr.setMeta(key, { dismissedAt: this.active.from }));
    this.hide();
  }

  /** Remplace « [[recherche » par le lien vers la page choisie. */
  choose(): boolean {
    const choice = this.choices[this.index];
    const active = this.active;
    if (!choice || !active) return false;
    const { state } = this.view;
    const link = state.schema.marks.link;
    const to = state.selection.from;
    // Si l'on avait déjà tapé « ]] », on les mange aussi.
    const after = state.doc.textBetween(to, Math.min(to + 2, state.selection.$from.end()));
    const end = after === "]]" ? to + 2 : to;
    const text = state.schema.text(choice.title, [link.create({ href: choice.href })]);
    const tr = state.tr.replaceWith(active.from, end, text).removeStoredMark(link);
    this.view.dispatch(tr.scrollIntoView());
    this.hide();
    this.view.focus();
    return true;
  }

  destroy() {
    this.el.remove();
  }
}

export const WikiLink = Extension.create<WikiLinkOptions>({
  name: "wikiLink",

  addOptions() {
    return { search: () => null };
  },

  addProseMirrorPlugins() {
    let popup: Popup | null = null;
    return [
      new Plugin({
        key,
        state: {
          init: (): { dismissedAt: number | null } => ({ dismissedAt: null }),
          apply: (tr, value) => {
            const meta = tr.getMeta(key) as { dismissedAt: number | null } | undefined;
            if (meta) return meta;
            // Échap vaut pour ce « [[ » : on l'oublie quand il disparaît.
            if (value.dismissedAt !== null && tr.docChanged) {
              return { dismissedAt: tr.mapping.map(value.dismissedAt) };
            }
            return value;
          },
        },
        view: (view) => {
          popup = new Popup(view, this.options);
          return {
            update: (v) => popup?.update(v),
            destroy: () => {
              popup?.destroy();
              popup = null;
            },
          };
        },
        props: {
          handleKeyDown: (_view, event) => {
            if (!popup?.open) return false;
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              popup.move(event.key === "ArrowDown" ? 1 : -1);
              return true;
            }
            if (event.key === "Enter" || event.key === "Tab") return popup.choose();
            if (event.key === "Escape") {
              popup.dismiss();
              return true;
            }
            return false;
          },
          handleDOMEvents: {
            blur: () => {
              popup?.hide();
              return false;
            },
          },
        },
      }),
    ];
  },
});
