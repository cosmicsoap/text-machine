// Sauvegardes de sécurité : après chaque enregistrement d'un document qui a
// un nom, Text Machine en fait une copie dans un dossier à part (une par
// jour, au plus toutes les 10 minutes). Le travail (copie, vérification,
// ménage des vieilles copies) est fait en Rust : src-tauri/src/sauvegardes.rs.
//
// Fichier > Sauvegardes de sécurité… montre les copies du document ouvert,
// permet d'en ouvrir une, d'afficher le dossier, d'en choisir un autre ou de
// tout couper.

import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

import { t, LOCALE, tMessage } from "./i18n";

export interface Backup {
  date: string;
  path: string;
  size: number;
}

function pref(name: string, fallback: string) {
  try {
    return localStorage.getItem(`tm.${name}`) ?? fallback;
  } catch {
    return fallback;
  }
}

function setPref(name: string, value: string) {
  try {
    localStorage.setItem(`tm.${name}`, value);
  } catch {
    /* pas grave */
  }
}

/** Le jour, sur l'horloge de l'ordinateur (AAAA-MM-JJ). */
export function today(now = new Date()) {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

/** « mercredi 17 décembre 2026 », « aujourd'hui », « hier ». */
export function dayLabel(date: string, now = new Date()) {
  if (date === "original") return t("Original (avant Text Machine)");
  if (date === today(now)) return t("Aujourd'hui");
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (date === today(yesterday)) return t("Hier");
  const [y, m, d] = date.split("-").map(Number);
  const text = new Date(y, m - 1, d).toLocaleDateString(LOCALE, {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
  });
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function sizeLabel(bytes: number) {
  if (bytes < 1024) return `${bytes} octets`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} Ko`;
  return `${(bytes / 1024 / 1024).toFixed(1).replace(".", ",")} Mo`;
}

interface Options {
  /** Chemin du document ouvert (null : pas encore enregistré). */
  currentPath: () => string | null;
  /** Affiche la copie `path` comme un nouveau document sans nom. */
  openCopy: (path: string, label: string) => Promise<void>;
}

export class Backups {
  private dialog = document.querySelector<HTMLDialogElement>("#backups-dialog")!;
  private list = document.querySelector<HTMLUListElement>("#backups-list")!;

  constructor(private options: Options) {
    const enabled = document.querySelector<HTMLInputElement>("#backups-enabled")!;
    enabled.addEventListener("change", () => {
      this.enabled = enabled.checked;
      void this.render();
    });
    document.querySelector("#backups-choose")!.addEventListener("click", async () => {
      const dir = await open({ directory: true, multiple: false, defaultPath: this.folder() ?? undefined });
      if (typeof dir !== "string") return;
      setPref("backupsFolder", dir);
      await this.backupNow();
      void this.render();
    });
    document.querySelector("#backups-reset")!.addEventListener("click", async () => {
      setPref("backupsFolder", "");
      await this.backupNow();
      void this.render();
    });
    document.querySelector("#backups-show")!.addEventListener("click", async () => {
      try {
        const dir = await invoke<string>("sauvegardes_dossier", { folder: this.folder() });
        await invoke("open_link", { target: dir });
      } catch (e) {
        alert(tMessage(e));
      }
    });
  }

  get enabled() {
    return pref("backups", "1") === "1";
  }

  set enabled(on: boolean) {
    setPref("backups", on ? "1" : "0");
  }

  /** Le dossier choisi, ou null pour le dossier habituel. */
  folder() {
    return pref("backupsFolder", "") || null;
  }

  /** Après chaque enregistrement réussi dans un fichier. */
  afterSave(path: string) {
    if (!this.enabled) return;
    invoke("sauvegarder", { path, today: today(), folder: this.folder() }).catch((e) =>
      console.warn("Sauvegarde de sécurité :", e),
    );
  }

  /**
   * À l'ouverture d'un fichier : une copie de l'original, tel qu'il est
   * avant que Text Machine ne l'enregistre (une seule fois par fichier).
   */
  afterOpen(path: string) {
    if (!this.enabled) return;
    invoke("sauvegarder_original", { path, folder: this.folder() }).catch((e) =>
      console.warn("Copie d'origine :", e),
    );
  }

  /** Copie tout de suite (nouveau dossier choisi, par exemple). */
  private async backupNow() {
    const path = this.options.currentPath();
    if (!path || !this.enabled) return;
    await invoke("sauvegarder", { path, today: today(), folder: this.folder(), force: true }).catch(() => {});
  }

  async openDialog() {
    await this.render();
    this.dialog.showModal();
  }

  private async render() {
    document.querySelector<HTMLInputElement>("#backups-enabled")!.checked = this.enabled;
    const folder = await invoke<string>("sauvegardes_dossier", { folder: this.folder() }).catch(() => "");
    const pathEl = document.querySelector<HTMLElement>("#backups-folder")!;
    pathEl.textContent = folder || "—";
    document.querySelector<HTMLButtonElement>("#backups-reset")!.hidden = !this.folder();

    this.list.replaceChildren();
    const path = this.options.currentPath();
    const empty = (text: string) => {
      const li = document.createElement("li");
      li.className = "backups-empty";
      li.textContent = text;
      this.list.append(li);
    };
    if (!path) {
      empty(t("Ce document n'a pas encore de nom : enregistrez-le pour qu'il soit sauvegardé."));
      return;
    }
    const backups = await invoke<Backup[]>("lister_sauvegardes", { path, folder: this.folder() }).catch(() => []);
    if (!backups.length) {
      empty(
        this.enabled
          ? t("Pas encore de sauvegarde de ce document : la première se fait au prochain enregistrement.")
          : t("Aucune sauvegarde de ce document."),
      );
      return;
    }
    for (const b of backups) {
      const li = document.createElement("li");
      const label = document.createElement("span");
      label.className = "backups-date";
      label.textContent = dayLabel(b.date);
      const size = document.createElement("span");
      size.className = "backups-size";
      size.textContent = sizeLabel(b.size);
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = t("Ouvrir une copie");
      button.addEventListener("click", async () => {
        try {
          this.dialog.close();
          await this.options.openCopy(b.path, dayLabel(b.date).toLowerCase());
        } catch (e) {
          alert(tMessage(e));
        }
      });
      li.append(label, size, button);
      this.list.append(li);
    }
  }
}
