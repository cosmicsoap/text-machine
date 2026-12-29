// Différences entre Mac, Windows et Linux.
//
// Les raccourcis sont écrits au format Mac (« ⇧⌘S ») et convertis à l'affichage
// sur les autres systèmes (« Ctrl+Maj+S »). L'éditeur accepte ⌘ et Ctrl.

import { t } from "./i18n";

export const isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
export const isLinux = !isMac && /Linux|X11/.test(navigator.platform || navigator.userAgent) && !/Android/.test(navigator.userAgent);

const MODIFIERS: Record<string, string> = { "⌃": "Ctrl", "⌘": "Ctrl", "⌥": "Alt", "⇧": t("Maj") };
const ORDER = ["Ctrl", "Alt", t("Maj")];
const KEYS: Record<string, string> = { "↩": t("Entrée"), "⌫": t("Retour arrière"), "⇥": "Tab" };

/** « ⇧⌘S » → « Ctrl+Maj+S » hors Mac ; inchangé sur Mac. */
export function shortcutLabel(shortcut: string, mac = isMac): string {
  if (mac) return shortcut;
  const mods = new Set<string>();
  let key = "";
  for (const ch of shortcut) {
    if (MODIFIERS[ch]) mods.add(MODIFIERS[ch]);
    else key += ch;
  }
  if (mods.size === 0) return shortcut;
  key = KEYS[key] ?? key.toUpperCase();
  return [...ORDER.filter((m) => mods.has(m)), key].join("+");
}

/**
 * Convertit les raccourcis des bulles d'aide : « Gras (⌘B) » → « Gras
 * (Ctrl+B) ».
 */
export function localizeShortcutTitles(root: ParentNode = document) {
  if (isMac) return;
  root.querySelectorAll<HTMLElement>("[title]").forEach((el) => {
    el.title = el.title.replace(/\(([⌃⌥⇧⌘]+[^)]+)\)/g, (_, s: string) => `(${shortcutLabel(s)})`);
  });
}
