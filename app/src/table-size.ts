// Taille d'un nouveau tableau : une grille où l'on glisse la souris
// (Insertion > Tableau et bouton de la barre d'outils), ou une petite
// fenêtre avec le nombre exact de lignes et de colonnes.

import type { MenuItem } from "./menus";
import { t } from "./i18n";

const GRID_ROWS = 8;
const GRID_COLS = 10;
export const MAX_ROWS = 200;
export const MAX_COLS = 20;

type Insert = (rows: number, cols: number, header: boolean) => void;

/** La grille : la case survolée est le coin en bas à droite du tableau. */
function grid(insert: Insert, close: () => void) {
  const box = document.createElement("div");
  box.className = "table-grid-box";
  const cells = document.createElement("div");
  cells.className = "table-grid";
  cells.style.gridTemplateColumns = `repeat(${GRID_COLS}, 1fr)`;
  const label = document.createElement("div");
  label.className = "table-grid-label";
  const show = (rows: number, cols: number) => {
    [...cells.children].forEach((cell, i) => {
      cell.classList.toggle("on", Math.floor(i / GRID_COLS) < rows && i % GRID_COLS < cols);
    });
    // Colonnes × lignes, comme dans Google Docs et Word.
    label.textContent = rows ? `${cols} × ${rows}` : t("Colonnes × lignes");
  };
  for (let i = 0; i < GRID_ROWS * GRID_COLS; i++) {
    const [rows, cols] = [Math.floor(i / GRID_COLS) + 1, (i % GRID_COLS) + 1];
    const cell = document.createElement("div");
    cell.addEventListener("mouseenter", () => show(rows, cols));
    cell.addEventListener("click", () => {
      close();
      insert(rows, cols, true);
    });
    cells.append(cell);
  }
  cells.addEventListener("mouseleave", () => show(0, 0));
  show(0, 0);
  box.append(cells, label);
  return box;
}

/** Fenêtre « Insérer un tableau » : le nombre exact, et l'en-tête ou non. */
function openDialog(insert: Insert) {
  const dialog = document.querySelector<HTMLDialogElement>("#table-dialog")!;
  const form = dialog.querySelector("form")!;
  const field = (name: string) => form.elements.namedItem(name) as HTMLInputElement;
  const read = (name: string, max: number) => Math.min(max, Math.max(1, Math.round(Number(field(name).value)) || 1));
  dialog.returnValue = "";
  dialog.showModal();
  field("cols").select();
  dialog.addEventListener(
    "close",
    () => {
      if (dialog.returnValue === "ok") insert(read("rows", MAX_ROWS), read("cols", MAX_COLS), field("header").checked);
    },
    { once: true },
  );
}

export function tableSizeMenu(insert: Insert): MenuItem[] {
  return [
    { content: (close) => grid(insert, close) },
    { separator: true },
    { label: t("Autre taille…"), action: () => openDialog(insert) },
  ];
}
