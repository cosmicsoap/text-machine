// Aide > Signaler un problème… : ouvre dans le navigateur une page GitHub
// déjà remplie (description, version, système). Rien ne part tout seul :
// c'est l'utilisateur qui l'envoie depuis GitHub. Ni le texte ni le nom du
// document n'y sont mis.

import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";

import { LANG, t, tMessage } from "./i18n";
import { isLinux, isMac } from "./platform";

const NEW_ISSUE = "https://github.com/cosmicsoap/text-machine/issues/new";
/** Au-delà, Windows ou GitHub peuvent refuser l'adresse. */
const MAX_URL = isMac || isLinux ? 7000 : 1900;

export class ReportDialog {
  private dialog = document.querySelector<HTMLDialogElement>("#report-dialog")!;
  private input = document.querySelector<HTMLTextAreaElement>("#report-text")!;
  private infos = document.querySelector<HTMLElement>("#report-infos")!;
  private status = document.querySelector<HTMLElement>("#report-status")!;

  constructor() {
    document.querySelector("#report-copy")!.addEventListener("click", async () => {
      this.status.textContent = (await this.copy()) ? t("Copié.") : t("La copie n'a pas marché.");
    });
    document.querySelector("#report-open")!.addEventListener("click", () => void this.openPage());
  }

  async open() {
    if (this.dialog.open) return;
    const [version, system] = await Promise.all([
      getVersion().catch(() => "?"),
      invoke<string>("infos_systeme").catch(() => "?"),
    ]);
    if (this.dialog.open) return;
    this.infos.textContent = [`Text Machine ${version}`, system, t("Langue : {0}", LANG)].join("\n");
    this.status.textContent = "";
    this.dialog.showModal();
    this.input.focus();
  }

  private text() {
    return `${this.input.value.trim()}\n\n---\n${this.infos.textContent}`;
  }

  private copy() {
    return navigator.clipboard.writeText(this.text()).then(
      () => true,
      () => false,
    );
  }

  private async openPage() {
    const description = this.input.value.trim();
    if (!description) {
      this.status.textContent = t("Décrivez d'abord le problème.");
      this.input.focus();
      return;
    }
    const first = [...description.split("\n")[0]];
    const title = first.length > 80 ? `${first.slice(0, 79).join("")}…` : first.join("");
    const url = (body: string) => `${NEW_ISSUE}?${new URLSearchParams({ title, body })}`;
    let target = url(this.text());
    let pasted = false;
    if (target.length > MAX_URL) {
      // Trop long pour une adresse : le texte passe par le presse-papiers.
      if (!(await this.copy())) {
        this.status.textContent = t("La copie n'a pas marché.");
        return;
      }
      pasted = true;
      target = url(t("(Collez ici le texte copié par Text Machine.)"));
    }
    try {
      await invoke("open_link", { target });
    } catch (e) {
      this.status.textContent = tMessage(e);
      return;
    }
    if (pasted) {
      this.status.textContent = t("Texte trop long pour être rempli tout seul : il est copié, collez-le dans la page GitHub.");
      return;
    }
    this.input.value = "";
    this.dialog.close();
  }
}
