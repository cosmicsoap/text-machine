// Aide > Signaler un problème… : copie le texte et ouvre la page de contact du
// site, ou à défaut ouvre une page GitHub préremplie (description, version,
// système). L'envoi est fait par l'utilisateur depuis son navigateur. Ni le
// texte ni le nom du document n'y figurent.

import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";

import { LANG, t, tMessage } from "./i18n";
import { isLinux, isMac } from "./platform";
import { DEPOT, SITE } from "./site";

/** Longueur maximale d'adresse acceptée par le système et GitHub. */
const MAX_URL = isMac || isLinux ? 7000 : 1900;

export class ReportDialog {
  private dialog = document.querySelector<HTMLDialogElement>("#report-dialog")!;
  private input = document.querySelector<HTMLTextAreaElement>("#report-text")!;
  private infos = document.querySelector<HTMLElement>("#report-infos")!;
  private status = document.querySelector<HTMLElement>("#report-status")!;

  constructor() {
    if (SITE) {
      document.querySelector("#report-hint")!.textContent = t(
        "Typing Machine n'envoie rien lui-même : il copie ce texte, puis ouvre la page de contact du site. Collez-le dans votre message, puis envoyez-le. Votre document n'y est jamais joint.",
      );
      document.querySelector("#report-open")!.textContent = t("Copier et ouvrir le site");
    }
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
    this.infos.textContent = [`Typing Machine ${version}`, system, t("Langue : {0}", LANG)].join("\n");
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
    if (SITE) {
      await this.openSite();
      return;
    }
    const first = [...description.split("\n")[0]];
    const title = first.length > 80 ? `${first.slice(0, 79).join("")}…` : first.join("");
    const url = (body: string) => `${DEPOT}/issues/new?${new URLSearchParams({ title, body })}`;
    let target = url(this.text());
    let pasted = false;
    if (target.length > MAX_URL) {
      // Trop long pour une adresse : passe par le presse-papiers.
      if (!(await this.copy())) {
        this.status.textContent = t("La copie n'a pas marché.");
        return;
      }
      pasted = true;
      target = url(t("(Collez ici le texte copié par Typing Machine.)"));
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

  /** La fenêtre reste ouverte : le texte peut être copié de nouveau. */
  private async openSite() {
    if (!(await this.copy())) {
      this.status.textContent = t("La copie n'a pas marché.");
      return;
    }
    try {
      await invoke("open_link", { target: `${SITE}/#contact` });
      this.status.textContent = t("Texte copié : collez-le dans votre message sur la page de contact.");
    } catch (e) {
      this.status.textContent = tMessage(e);
    }
  }
}
