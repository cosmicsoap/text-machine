// Aide > Raccourcis clavier (⌘/) : la liste de tous les raccourcis.
//
// Elle est faite à partir des menus eux-mêmes : un raccourci ajouté à un menu
// y apparaît tout seul. Seuls ceux qui ne sont dans aucun menu sont écrits ici.

import { t } from "./i18n";
import type { MenuItem } from "./menus";
import { isMac, shortcutLabel } from "./platform";

type Row = [label: string, shortcut: string];

/** Raccourcis qui ne sont dans aucun menu. */
function others(): Row[] {
  return [
    [t("Texte normal"), "⌥⌘0"],
    [t("Titres 1 à 5"), `${shortcutLabel("⌥⌘1")} … ${shortcutLabel("⌥⌘5")}`],
    [t("Titre du document"), "⌥⌘6"],
    [t("Agrandir le texte"), "⇧⌘>"],
    [t("Réduire le texte"), "⇧⌘<"],
    [t("Suivre un lien"), `${isMac ? "⌘" : "Ctrl"} + ${t("clic")}`],
    [t("Revenir après un lien"), isMac ? "⌘[" : "Alt+←"],
    [t("Refaire le chemin"), isMac ? "⌘]" : "Alt+→"],
  ];
}

function rowsOf(items: MenuItem[]): Row[] {
  return items.flatMap((item): Row[] => {
    if (item.submenu) return rowsOf(item.submenu);
    return item.shortcut && item.label ? [[item.label, item.shortcut]] : [];
  });
}

export function openShortcuts(menus: { label: string; items: () => MenuItem[] }[]) {
  const dialog = document.querySelector<HTMLDialogElement>("#shortcuts-dialog")!;
  if (dialog.open) return;
  const sections = [...menus.map((m): [string, Row[]] => [m.label, rowsOf(m.items())]), [t("Autres"), others()] as [string, Row[]]];
  document.querySelector("#shortcuts-list")!.replaceChildren(
    ...sections
      .filter(([, rows]) => rows.length)
      .map(([title, rows]) => {
        const section = document.createElement("section");
        const h3 = document.createElement("h3");
        h3.textContent = title;
        const dl = document.createElement("dl");
        for (const [label, shortcut] of rows) {
          const row = document.createElement("div");
          const dt = document.createElement("dt");
          dt.textContent = label;
          const dd = document.createElement("dd");
          dd.textContent = shortcutLabel(shortcut);
          row.append(dt, dd);
          dl.append(row);
        }
        section.append(h3, dl);
        return section;
      }),
  );
  dialog.showModal();
}
