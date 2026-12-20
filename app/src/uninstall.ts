// Aide > Préparer la désinstallation… : montre ce que Text Machine garde sur
// l'ordinateur en dehors de vos documents (modules téléchargés, polices
// importées, historique des versions, réglages) et permet de tout effacer
// avant de supprimer l'application. Le travail est fait en Rust :
// src-tauri/src/nettoyage.rs.
//
// Vos documents et les sauvegardes de sécurité ne sont jamais effacés.

import { invoke } from "@tauri-apps/api/core";
import { isLinux, isMac } from "./platform";

import { t } from "./i18n";

interface Etat {
  dictee: number;
  correcteur: number;
  polices: number;
  versions: number;
  reste: number;
  dossiers: string[];
}

function sizeLabel(bytes: number) {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} Ko`;
  if (bytes < 1024 * 1024 * 1024) return `${Math.round(bytes / 1024 / 1024)} Mo`;
  return `${(bytes / 1024 / 1024 / 1024).toFixed(1).replace(".", ",")} Go`;
}

/** Comment supprimer l'application elle-même, selon l'ordinateur. */
export function removeAppSteps() {
  if (isMac) return t("Ensuite, glissez Text Machine du dossier Applications vers la Corbeille.");
  if (isLinux) return t("Ensuite, supprimez le fichier Text-Machine-linux.AppImage.");
  return t("Ensuite, ouvrez Paramètres > Applications, choisissez Text Machine puis Désinstaller. Cochez « Supprimer les données de l'application » pour effacer aussi les derniers fichiers internes.");
}

interface Options {
  /** Enregistre le document ouvert ; vrai si un document sans nom contient du texte. */
  prepare: () => Promise<boolean>;
}

export class Uninstall {
  private dialog = document.querySelector<HTMLDialogElement>("#uninstall-dialog")!;
  private list = document.querySelector<HTMLUListElement>("#uninstall-list")!;
  private confirm = document.querySelector<HTMLInputElement>("#uninstall-confirm")!;
  private button = document.querySelector<HTMLButtonElement>("#uninstall-erase")!;
  private error = document.querySelector<HTMLElement>("#uninstall-error")!;

  constructor(private options: Options) {
    document.querySelector("#uninstall-steps")!.textContent = removeAppSteps();
    this.confirm.addEventListener("change", () => {
      this.button.disabled = !this.confirm.checked;
    });
    this.button.addEventListener("click", () => void this.eraseAll());
  }

  async openDialog() {
    const untitled = await this.options.prepare();
    document.querySelector<HTMLElement>("#uninstall-draft")!.hidden = !untitled;
    this.confirm.checked = false;
    this.button.disabled = true;
    this.error.hidden = true;
    await this.render();
    this.dialog.showModal();
  }

  private async render() {
    this.list.replaceChildren();
    const etat = await invoke<Etat>("nettoyage_etat").catch(() => null);
    const rows: [string, number][] = etat
      ? [
          [t("Dictée vocale (module téléchargé)"), etat.dictee],
          [t("Correcteur Grammalecte (module téléchargé)"), etat.correcteur],
          [t("Polices importées"), etat.polices],
          [t("Historique des versions"), etat.versions],
          [t("Réglages, brouillon, fichiers récents, cache"), etat.reste],
        ]
      : [];
    for (const [label, size] of rows) {
      if (!size) continue;
      const li = document.createElement("li");
      const name = document.createElement("span");
      name.className = "backups-date";
      name.textContent = label;
      const s = document.createElement("span");
      s.className = "backups-size";
      s.textContent = sizeLabel(size);
      li.append(name, s);
      this.list.append(li);
    }
    if (!this.list.children.length) {
      const li = document.createElement("li");
      li.className = "backups-empty";
      li.textContent = t("Presque rien : Text Machine n'a rien téléchargé.");
      this.list.append(li);
    }
    document.querySelector("#uninstall-folders")!.textContent = etat?.dossiers.join("\n") || "—";
  }

  private async eraseAll() {
    this.button.disabled = true;
    // Les réglages de la fenêtre (thème, sons, objectifs, statistiques…).
    try {
      localStorage.clear();
    } catch {
      /* pas grave */
    }
    try {
      // Si tout s'efface, l'application se ferme toute seule.
      await invoke("nettoyage_tout_effacer");
    } catch (e) {
      this.error.textContent =
        t("Certains fichiers sont encore utilisés et n'ont pas pu être effacés. Quittez Text Machine, puis supprimez ces dossiers à la main :\n") +
        String(e);
      this.error.hidden = false;
      await this.render();
    }
  }
}
