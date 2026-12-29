// Choix de la taille d'un nouveau tableau, par une grille ou par une fenêtre
// avec le nombre de lignes et de colonnes.

import type { MenuItem } from "./menus";
import { t } from "./i18n";

const GRID_ROWS = 8;
const GRID_COLS = 10;
export const MAX_ROWS = 200;
export const MAX_COLS = 20;

type Insert = (rows: number, cols: number, header: boolean) => void;

/** Grille : la case survolée correspond au coin inférieur droit du tableau. */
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
    // Format : colonnes × lignes.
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

/** Fenêtre « Insérer un tableau » : dimensions et ligne d'en-tête. */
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
