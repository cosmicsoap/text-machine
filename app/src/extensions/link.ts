// Liens : marque « lien » de TipTap, complétée par :
// - l'étiquette (lien affiché comme un badge coloré) ;
// - les chemins Windows (« C:\… ») comme adresses ;
// - le repérage des liens cassés, soulignés en rouge.
//
// Clic, bulle et fenêtre « Lien » : links.ts.

import { Extension } from "@tiptap/core";
import Link from "@tiptap/extension-link";
import type { Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";

import { t } from "../i18n";

/** Couleurs de fond des étiquettes (couleur du texte : chipInk). */
export const CHIP_COLORS: [string, string][] = [
  ["#dadce0", t("Gris")],
  ["#f28b82", t("Rouge")],
  ["#fbbc04", t("Orange")],
  ["#fff475", t("Jaune")],
  ["#ccff90", t("Vert")],
  ["#a7ffeb", t("Turquoise")],
  ["#aecbfa", t("Bleu")],
  ["#d7aefb", t("Violet")],
  ["#fdcfe8", t("Rose")],
  ["#1a73e8", t("Bleu foncé")],
  ["#188038", t("Vert foncé")],
  ["#a142f4", t("Violet foncé")],
];

/** Couleur d'étiquette valide (`#rrggbb`), sinon null. */
export function chipColor(value: unknown): string | null {
  return typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value.trim()) ? value.trim().toLowerCase() : null;
}

/**
 * Couleur du texte d'une étiquette selon la luminosité du fond (même calcul que
 * `chip_ink` dans tm-model).
 */
export function chipInk(bg: string): string {
  const c = chipColor(bg);
  if (!c) return "#202124";
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16) / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.55 ? "#ffffff" : "#202124";
}

export const TmLink = Link.extend({
  addAttributes() {
    return {
      ...this.parent?.(),
      chip: {
        default: null,
        parseHTML: (el: HTMLElement) => chipColor(el.getAttribute("data-chip")),
        renderHTML: (attrs: Record<string, unknown>) => {
          const c = chipColor(attrs.chip);
          return c ? { "data-chip": c, class: "tm-chip", style: `--chip: ${c}; --chip-ink: ${chipInk(c)}` } : {};
        },
      },
    };
  },
}).configure({
  // Un clic place le curseur ; ⌘ + clic ouvre le lien (voir links.ts).
  openOnClick: false,
  autolink: true,
  defaultProtocol: "https",
  // Accepte aussi « C:\Dossier\fichier.docx » et file://.
  isAllowedUri: (url, ctx) => ctx.defaultValidate(url) || /^([a-z]:[\\/]|file:)/i.test(url),
});

// --- Liens cassés ---------------------------------------------------------------

export interface LinkCheckOptions {
  /** Vrai si la cible est introuvable ; faux tant qu'elle n'est pas vérifiée. */
  isBroken: (href: string) => boolean;
}

const linkCheckKey = new PluginKey<DecorationSet>("linkCheck");

function brokenLinks(doc: PmNode, isBroken: (href: string) => boolean) {
  const decorations: Decoration[] = [];
  doc.descendants((node, pos) => {
    if (!node.isText) return;
    const link = node.marks.find((m) => m.type.name === "link");
    if (link && isBroken(String(link.attrs.href ?? ""))) {
      decorations.push(
        Decoration.inline(pos, pos + node.nodeSize, {
          class: "tm-link-broken",
          title: t("Lien cassé : sa cible est introuvable"),
        }),
      );
    }
  });
  return DecorationSet.create(doc, decorations);
}

/** Recalcule les liens cassés, après un changement de fichiers ou d'onglets. */
export function refreshLinkCheck(view: EditorView) {
  if ((view as { isDestroyed?: boolean }).isDestroyed) return;
  view.dispatch(view.state.tr.setMeta(linkCheckKey, true).setMeta("addToHistory", false));
}

export const LinkCheck = Extension.create<LinkCheckOptions>({
  name: "linkCheck",

  addOptions() {
    return { isBroken: () => false };
  },

  addProseMirrorPlugins() {
    const options = this.options;
    return [
      new Plugin<DecorationSet>({
        key: linkCheckKey,
        state: {
          init: () => DecorationSet.empty,
          apply(tr, old) {
            if (tr.getMeta(linkCheckKey)) return brokenLinks(tr.doc, options.isBroken);
            return old.map(tr.mapping, tr.doc);
          },
        },
        props: {
          decorations: (state) => linkCheckKey.getState(state),
        },
        // Vérification différée pendant la frappe.
        view(view) {
          let timer = window.setTimeout(() => refreshLinkCheck(view), 0);
          return {
            update(v, prev) {
              if (v.state.doc === prev.doc) return;
              window.clearTimeout(timer);
              timer = window.setTimeout(() => refreshLinkCheck(v), 400);
            },
            destroy: () => window.clearTimeout(timer),
          };
        },
      }),
    ];
  },
});
