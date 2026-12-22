// Insertion > Caractères spéciaux… : une fenêtre de signes à cliquer. Elle
// reste ouverte pour en insérer plusieurs, et garde les derniers utilisés.

import type { Editor } from "@tiptap/core";

import { t } from "./i18n";

const GROUPS: [title: string, signs: string][] = [
  [t("Ponctuation"), "« » “ ” „ ‘ ’ ‹ › – — … · • ¿ ¡ § ¶ † ‡ ′ ″ ‰ ⁂"],
  [t("Lettres"), "À Â Ä Æ Ç É È Ê Ë Î Ï Ô Ö Œ Ù Û Ü Ÿ Ñ æ œ ÿ ñ ß á í ó ú ã õ ø å ł č š ž"],
  [t("Mathématiques"), "× ÷ ± = ≠ ≈ < > ≤ ≥ ∞ √ ∑ ∆ ° ½ ¼ ¾ ⅓ ⅔ ¹ ² ³ ∈ ∅ ∩ ∪"],
  [t("Monnaies"), "€ £ $ ¥ ¢ ₽ ₹ ₿"],
  [t("Flèches"), "← → ↑ ↓ ↔ ↳ ⇐ ⇒ ⇔"],
  [t("Symboles"), "© ® ™ № ☐ ☑ ✓ ✗ ★ ☆ ♥ ♦ ♣ ♠ ♪ ♫ ♀ ♂ ❦"],
  [t("Alphabet grec"), "α β γ δ ε ζ η θ ι κ λ μ ν ξ ο π ρ σ τ υ φ χ ψ ω Γ Δ Θ Λ Ξ Π Σ Φ Ψ Ω"],
];

/** Signes qu'on ne voit pas : on montre leur nom. */
const INVISIBLE: [sign: string, name: string][] = [
  ["\u00a0", t("Espace insécable")],
  ["\u202f", t("Espace fine insécable")],
  ["\u2003", t("Espace large")],
  ["\u2011", t("Trait d'union insécable")],
];

const KEY = "tm.specialChars";
const MAX_RECENT = 12;

function readRecent(): string[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(list) ? list.filter((c) => typeof c === "string" && [...c].length === 1).slice(0, MAX_RECENT) : [];
  } catch {
    return [];
  }
}

export class SpecialChars {
  private dialog = document.querySelector<HTMLDialogElement>("#chars-dialog")!;
  private list = document.querySelector<HTMLElement>("#chars-list")!;
  private status = document.querySelector<HTMLElement>("#chars-status")!;
  private recentBox = document.createElement("section");
  private recent = readRecent();

  constructor(private editor: Editor) {}

  open() {
    if (this.dialog.open) return;
    if (!this.list.childElementCount) {
      this.list.append(
        this.recentBox,
        ...GROUPS.map(([title, signs]) => this.section(title, signs.split(" "))),
        this.section(t("Espaces et traits insécables"), INVISIBLE.map(([sign]) => sign)),
      );
    }
    this.renderRecent();
    this.status.textContent = "";
    this.dialog.showModal();
    this.list.scrollTop = 0;
  }

  private renderRecent() {
    this.recentBox.hidden = !this.recent.length;
    this.recentBox.replaceChildren(...this.section(t("Derniers utilisés"), this.recent).childNodes);
  }

  private section(title: string, signs: string[]) {
    const section = document.createElement("section");
    const h3 = document.createElement("h3");
    h3.textContent = title;
    const grid = document.createElement("div");
    grid.className = "chars-grid";
    grid.append(...signs.map((sign) => this.button(sign)));
    section.append(h3, grid);
    return section;
  }

  private button(sign: string) {
    const name = INVISIBLE.find(([s]) => s === sign)?.[1];
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = name ?? sign;
    button.classList.toggle("named", !!name);
    button.title = `U+${sign.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}`;
    button.addEventListener("click", () => this.insert(sign, name));
    return button;
  }

  private insert(sign: string, name?: string) {
    const { view } = this.editor;
    // Le curseur se place après : le signe suivant s'écrit à la suite.
    view.dispatch(view.state.tr.insertText(sign).scrollIntoView());
    this.status.textContent = t("Inséré : {0}", name ?? sign);
    this.recent = [sign, ...this.recent.filter((c) => c !== sign)].slice(0, MAX_RECENT);
    try {
      localStorage.setItem(KEY, JSON.stringify(this.recent));
    } catch {
      /* pas grave */
    }
    // La liste des derniers utilisés ne bouge qu'à la prochaine ouverture :
    // les boutons ne changent pas de place sous la souris.
  }
}
