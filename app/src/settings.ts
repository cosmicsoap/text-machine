// Fichier > Réglages… : au même endroit, les options rangées dans les
// différents menus (qui y restent aussi). Chaque choix s'applique tout de
// suite ; il n'y a rien à valider.
//
// Ce fichier ne connaît que l'affichage : la liste des réglages, avec ce que
// chacun lit et change, est dans main.ts (« Réglages »).

export type Setting = { label: string; hint?: string; disabled?: () => boolean } & (
  | { kind: "toggle"; get: () => boolean; set: (on: boolean) => void }
  | { kind: "select"; options: [value: string, label: string][]; get: () => string; set: (value: string) => void }
  | { kind: "text"; get: () => string; set: (value: string) => void }
  | { kind: "button"; button: () => string; run: () => unknown }
);

export interface SettingsSection {
  title: string;
  settings: Setting[];
}

export class SettingsView {
  private dialog = document.querySelector<HTMLDialogElement>("#settings-dialog")!;
  private list = document.querySelector<HTMLElement>("#settings-list")!;
  /** Remet chaque réglage à sa valeur (un réglage peut en changer un autre). */
  private refreshers: (() => void)[] = [];

  constructor(private sections: () => SettingsSection[]) {
    // Au retour d'une fenêtre ouverte depuis les réglages.
    this.dialog.addEventListener("focusin", () => this.refresh());
  }

  open() {
    if (this.dialog.open) return;
    this.refreshers = [];
    this.list.replaceChildren(
      ...this.sections().map(({ title, settings }) => {
        const section = document.createElement("section");
        const h3 = document.createElement("h3");
        h3.textContent = title;
        section.append(h3, ...settings.map((s) => this.row(s)));
        return section;
      }),
    );
    this.refresh();
    this.dialog.showModal();
    this.list.scrollTop = 0;
  }

  private refresh() {
    this.refreshers.forEach((f) => f());
  }

  private row(setting: Setting) {
    // Un bouton n'a pas d'étiquette cliquable : ce n'est pas une case.
    const row = document.createElement(setting.kind === "button" ? "div" : "label");
    row.className = "setting";
    const text = document.createElement("span");
    text.className = "setting-text";
    text.textContent = setting.label;
    if (setting.hint) {
      const hint = document.createElement("small");
      hint.textContent = setting.hint;
      text.append(hint);
    }
    const control = this.control(setting);
    row.append(text, control);
    this.refreshers.push(() => {
      control.disabled = !!setting.disabled?.();
      row.classList.toggle("disabled", control.disabled);
    });
    return row;
  }

  private control(setting: Setting) {
    if (setting.kind === "button") {
      const button = document.createElement("button");
      button.type = "button";
      button.addEventListener("click", async () => {
        await setting.run();
        this.refresh();
      });
      this.refreshers.push(() => (button.textContent = setting.button()));
      return button;
    }
    if (setting.kind === "select") {
      const select = document.createElement("select");
      select.append(...setting.options.map(([value, label]) => new Option(label, value)));
      select.addEventListener("change", () => (setting.set(select.value), this.refresh()));
      this.refreshers.push(() => (select.value = setting.get()));
      return select;
    }
    const input = document.createElement("input");
    if (setting.kind === "toggle") {
      input.type = "checkbox";
      input.addEventListener("change", () => (setting.set(input.checked), this.refresh()));
      this.refreshers.push(() => (input.checked = setting.get()));
    } else {
      input.type = "text";
      input.autocomplete = "off";
      // Entrée validerait la fenêtre : elle valide seulement le champ.
      input.addEventListener("keydown", (e) => {
        if (e.key !== "Enter") return;
        e.preventDefault();
        input.blur();
      });
      input.addEventListener("change", () => (setting.set(input.value.trim()), this.refresh()));
      this.refreshers.push(() => {
        if (document.activeElement !== input) input.value = setting.get();
      });
    }
    return input;
  }
}
