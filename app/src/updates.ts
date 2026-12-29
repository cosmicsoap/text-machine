// Mise à jour automatique depuis les releases GitHub.
//
// Vérification au lancement, sans message en cas d'échec ou d'absence de
// connexion, et à la demande (Aide > Rechercher des mises à jour…). Après
// accord de l'utilisateur : téléchargement, vérification de la signature,
// installation, redémarrage.

import { ask, message } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import { t, tMessage } from "./i18n";

const TITLE = t("Mise à jour de Typing Machine");
let running = false;

export async function checkForUpdates(options: {
  /** Vrai si la recherche est lancée depuis le menu. */
  manual: boolean;
  /** Enregistre le document avant le redémarrage. */
  save: () => Promise<void>;
  /** Affiche l'avancement dans la barre d'état. */
  status: (text: string) => void;
}) {
  // Désactivé hors de l'application (navigateur, tests).
  if (!("__TAURI_INTERNALS__" in window) || running) return;
  running = true;
  try {
    const update = await check();
    if (!update) {
      if (options.manual) await message(t("Typing Machine est à jour."), { title: TITLE });
      return;
    }
    const install = await ask(
      t("Une nouvelle version de Typing Machine est disponible ({0}).\n\n", update.version) +
        t("L'installer maintenant ? Votre document sera enregistré et l'application redémarrera."),
      { title: TITLE, okLabel: t("Installer"), cancelLabel: t("Plus tard") },
    );
    if (!install) return;

    await options.save();
    let total = 0;
    let received = 0;
    await update.downloadAndInstall((event) => {
      if (event.event === "Started") total = event.data.contentLength ?? 0;
      else if (event.event === "Progress") {
        received += event.data.chunkLength;
        const percent = total ? ` ${Math.round((received / total) * 100)} %` : "";
        options.status(t("Téléchargement de la mise à jour…{0}", percent));
      } else options.status(t("Installation de la mise à jour…"));
    });
    await relaunch();
  } catch (e) {
    // Au lancement, les erreurs sont ignorées.
    if (options.manual) {
      await message(t("Impossible de vérifier les mises à jour.\n\n{0}", tMessage(e)), { title: TITLE, kind: "error" });
    } else console.warn("Mise à jour :", e);
  } finally {
    running = false;
  }
}
