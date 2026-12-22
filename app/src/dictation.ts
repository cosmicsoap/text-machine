// Dictée vocale (Outils > Dictée vocale, bouton micro, ⌥⌘P).
//
// Le travail se fait côté Rust (app/src-tauri/src/dictee.rs et le crate
// tm-dictee) : ici, on ne fait que
// - la fenêtre des réglages : installer ou désinstaller le module (moteur +
//   modèle, environ 500 Mo à télécharger), vocabulaire personnel ;
// - le bandeau « Dictée en cours », avec le volume du micro et « Arrêter » ;
// - l'écriture du texte reconnu à l'endroit du curseur.
//
// Le module n'est pas dans l'application : tant qu'on ne l'installe pas,
// la dictée ne prend aucune place.

import type { Editor } from "@tiptap/core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { shortcutLabel } from "./platform";

import { t, LOCALE, tMessage } from "./i18n";

export const DICTATION_SHORTCUT = "⌥⌘P";

interface State {
  disponible: boolean;
  installe: boolean;
  taille: number;
  a_telecharger: number;
  installation_en_cours: boolean;
  ecoute: boolean;
}

interface Progress {
  etape: string;
  fait: number;
  total: number;
}

interface Vocabulary {
  commandes: boolean;
  mots: string[];
  remplacements: { de: string; vers: string }[];
}

const $ = <T extends HTMLElement>(sel: string) => document.querySelector<T>(sel)!;

/** « 512 Mo », « 1,2 Go ». */
function size(bytes: number) {
  if (bytes >= 1e9) return `${(bytes / 1e9).toLocaleString(LOCALE, { maximumFractionDigits: 1 })} Go`;
  return `${Math.max(1, Math.round(bytes / 1e6))} Mo`;
}

export class Dictation {
  /** « arret », « chargement », « ecoute » ou « fin » (dernière phrase en cours). */
  private phase = "arret";
  private state: State | null = null;
  private dialog = $<HTMLDialogElement>("#dictation-dialog");
  private bar = $<HTMLElement>("#dictation-bar");
  private vocabularyLoaded = "";
  /** La dernière phrase écrite finissait par une virgule (ou ; : «) dite à voix haute. */
  private softEnd = false;

  constructor(
    private getEditor: () => Editor,
    private onChange: () => void,
    /** Message discret (à côté du nom du fichier). */
    private notify: (text: string) => void,
    /** Message d'erreur (fenêtre). */
    private fail: (text: string) => void,
  ) {
    // Ces messages vont à toutes les fenêtres : seule celle où la dictée a
    // été lancée écrit le texte.
    void listen<string>("dictee-texte", (e) => this.listening && this.write(e.payload));
    void listen<{ etat: string }>("dictee-etat", (e) => this.listening && this.setPhase(e.payload.etat));
    void listen<number>("dictee-niveau", (e) => {
      $("#dictation-level").style.width = `${Math.round(Math.min(1, e.payload * 3) * 100)}%`;
    });
    void listen<string>("dictee-erreur", (e) => this.listening && this.fail(t("Dictée : {0}", tMessage(e.payload))));
    void listen<Progress>("dictee-progression", (e) => this.showProgress(e.payload));

    $("#dictation-stop").addEventListener("click", () => this.stop());
    $("#dictation-bar").addEventListener("mousedown", (e) => e.preventDefault());
    $("#dictation-install-btn").addEventListener("click", () => void this.install());
    $("#dictation-cancel-btn").addEventListener("click", () => void invoke("dictee_annuler_installation"));
    $("#dictation-remove-btn").addEventListener("click", () => void this.uninstall());
    $("#dictation-start-btn").addEventListener("click", () => {
      this.dialog.close();
      void this.start();
    });
    this.dialog.addEventListener("close", () => void this.saveVocabulary());
    void this.refresh();
  }

  get listening() {
    return this.phase !== "arret";
  }

  get installed() {
    return !!this.state?.installe;
  }

  /** Bouton, menu ou raccourci : commence ou arrête. */
  async toggle() {
    if (this.listening) this.stop();
    else await this.start();
  }

  async start() {
    await this.refresh();
    if (!this.state?.installe) {
      await this.openSettings();
      return;
    }
    this.setPhase("chargement");
    try {
      await invoke("dictee_demarrer");
    } catch (e) {
      this.setPhase("arret");
      this.fail(t("Dictée : {0}", tMessage(e)));
    }
  }

  stop() {
    if (this.phase === "arret") return;
    this.setPhase("fin");
    void invoke("dictee_arreter");
  }

  async openSettings() {
    await this.refresh();
    await this.loadVocabulary();
    if (!this.dialog.open) this.dialog.showModal();
  }

  // --- Bandeau « Dictée en cours » --------------------------------------------

  private setPhase(phase: string) {
    this.phase = phase;
    const on = phase !== "arret";
    this.bar.hidden = !on;
    this.bar.dataset.phase = phase;
    $("#dictation-label").textContent =
      phase === "chargement"
        ? t("Préparation de la dictée…")
        : phase === "fin"
          ? t("Fin de la dictée…")
          : t("Dictée en cours : parlez, le texte s'écrit après chaque pause");
    $("#dictation-stop").title = t("Arrêter la dictée ({0})", shortcutLabel(DICTATION_SHORTCUT));
    if (!on) $("#dictation-level").style.width = "0";
    this.onChange();
  }

  // --- Écriture du texte reconnu ------------------------------------------------

  /** Écrit une phrase à l'endroit du curseur, avec une espace devant si besoin. */
  private write(text: string) {
    const editor = this.getEditor();
    const { state } = editor;
    const { from } = state.selection;
    const before = from > 1 ? state.doc.textBetween(from - 1, from, "\n", "\n") : "";
    let t = text;
    // Commande « virgule » au début : elle remplace le point mis par le
    // modèle à la fin de la phrase précédente.
    let replaceBefore = false;
    if (/^[,;:.!?…]/.test(t.replace(/^\u00a0/, "")) && /[.,;:!?]/.test(before)) replaceBefore = true;
    // Après une virgule dite à voix haute, pas de majuscule.
    if (this.softEnd && /^\p{Lu}\p{Ll}/u.test(t)) t = t[0].toLowerCase() + t.slice(1);
    this.softEnd = /[,;:]\s*$/.test(t);
    if (before && !replaceBefore && !/^[\u00a0,.)…\n]/.test(t) && !/[\s(«“"'’[-]$/.test(before)) t = " " + t;
    // Un remplacement peut contenir un retour à la ligne : nouveau paragraphe.
    const parts = t.split("\n");
    let chain = editor.chain().focus();
    if (replaceBefore) chain = chain.deleteRange({ from: from - 1, to: from });
    parts.forEach((part, i) => {
      if (i > 0) chain = chain.splitBlock();
      const clean = i > 0 ? part.replace(/^\s+/, "") : part;
      // Comme une frappe au clavier : le texte prend la mise en forme du
      // curseur (police, taille, gras…), et pas celle par défaut.
      if (clean)
        chain = chain.command(({ tr }) => {
          tr.insertText(clean);
          return true;
        });
    });
    chain.scrollIntoView().run();
  }

  // --- Fenêtre des réglages -------------------------------------------------------

  private async refresh() {
    try {
      this.state = await invoke<State>("dictee_etat");
    } catch {
      this.state = null;
    }
    this.renderSettings();
  }

  private renderSettings(progress?: Progress) {
    const s = this.state;
    const installing = !!progress || !!s?.installation_en_cours;
    const status = $("#dictation-status");
    const bar = $<HTMLProgressElement>("#dictation-progress");
    const step = $("#dictation-step");
    const installBtn = $<HTMLButtonElement>("#dictation-install-btn");
    const cancelBtn = $<HTMLButtonElement>("#dictation-cancel-btn");
    const removeBtn = $<HTMLButtonElement>("#dictation-remove-btn");
    const startBtn = $<HTMLButtonElement>("#dictation-start-btn");
    bar.hidden = !installing;
    cancelBtn.hidden = !installing;
    installBtn.hidden = installing || !s?.disponible || !!s?.installe;
    removeBtn.hidden = installing || !s?.installe;
    startBtn.hidden = installing || !s?.installe;
    $("#dictation-vocab").hidden = !s?.installe || installing;
    if (!s) {
      status.textContent = t("La dictée n'est pas disponible.");
    } else if (!s.disponible) {
      status.textContent = t("La dictée n'est pas disponible sur ce type d'ordinateur.");
    } else if (installing) {
      status.textContent = t("Installation de la dictée… Vous pouvez continuer à écrire pendant ce temps.");
    } else if (s.installe) {
      status.textContent = t("La dictée est installée ({0} sur le disque). Raccourci : {1}.", size(s.taille), shortcutLabel(DICTATION_SHORTCUT));
    } else {
      status.textContent = t("La dictée n'est pas encore installée. Il faut télécharger une fois environ {0} (moteur et modèle de reconnaissance) ; ensuite, elle marche sans Internet.", size(s.a_telecharger));
    }
    if (progress) {
      bar.max = progress.total || 1;
      bar.value = progress.fait;
      const pct = progress.total ? Math.floor((progress.fait / progress.total) * 100) : 0;
      step.textContent = t("{0} {1} % ({2} sur {3})", tMessage(progress.etape), pct, size(progress.fait), size(progress.total));
    } else if (!installing) {
      step.textContent = "";
    }
  }

  private showProgress(p: Progress) {
    this.renderSettings(p);
  }

  private async install() {
    if (this.state) this.state.installation_en_cours = true;
    this.renderSettings({ etape: t("Connexion…"), fait: 0, total: this.state?.a_telecharger ?? 0 });
    try {
      await invoke("dictee_installer");
      this.notify(t("La dictée est installée : cliquez sur le micro ou appuyez sur ") + shortcutLabel(DICTATION_SHORTCUT));
    } catch (e) {
      if (String(e) !== "annulé") this.fail(t("Dictée : {0}", tMessage(e)));
    }
    await this.refresh();
    if (this.state?.installe) await this.loadVocabulary();
  }

  private async uninstall() {
    try {
      await invoke("dictee_desinstaller");
      this.notify(t("La dictée a été désinstallée."));
    } catch (e) {
      this.fail(t("Dictée : {0}", tMessage(e)));
    }
    await this.refresh();
  }

  // --- Vocabulaire personnel ------------------------------------------------------

  private async loadVocabulary() {
    let v: Vocabulary = { commandes: true, mots: [], remplacements: [] };
    try {
      v = await invoke<Vocabulary>("dictee_vocabulaire");
    } catch {
      /* fichier absent : vocabulaire vide */
    }
    $<HTMLInputElement>("#dictation-commands").checked = v.commandes !== false;
    void this.loadCommands();
    $<HTMLTextAreaElement>("#dictation-words").value = v.mots.join("\n");
    $<HTMLTextAreaElement>("#dictation-replace").value = v.remplacements.map((r) => `${r.de} → ${r.vers.replace(/\n/g, "\\n")}`).join("\n");
    this.vocabularyLoaded = JSON.stringify(this.readVocabulary());
  }

  private readVocabulary(): Vocabulary {
    const mots = $<HTMLTextAreaElement>("#dictation-words")
      .value.split("\n")
      .map((l) => l.trim())
      .filter(Boolean);
    const remplacements = $<HTMLTextAreaElement>("#dictation-replace")
      .value.split("\n")
      .map((l) => l.split(/\s*(?:→|->|=>)\s*/))
      .filter((p) => p.length === 2 && p[0].trim())
      // « \n » dans le texte voulu : un retour à la ligne.
      .map(([de, vers]) => ({ de: de.trim(), vers: vers.trim().replace(/\\n/g, "\n") }));
    return { commandes: $<HTMLInputElement>("#dictation-commands").checked, mots, remplacements };
  }

  private async loadCommands() {
    const table = $("#dictation-commands-table");
    if (table.childElementCount) return;
    try {
      const list = await invoke<[string, string][]>("dictee_commandes");
      for (const [said, effect] of list) {
        const row = document.createElement("tr");
        const a = document.createElement("td");
        a.textContent = `« ${said} »`;
        const b = document.createElement("td");
        b.textContent = effect;
        row.append(a, b);
        table.append(row);
      }
    } catch {
      /* pas grave : la liste reste vide */
    }
  }

  private async saveVocabulary() {
    if (!this.state?.installe) return;
    const v = this.readVocabulary();
    if (JSON.stringify(v) === this.vocabularyLoaded) return;
    try {
      await invoke("dictee_enregistrer_vocabulaire", { vocabulaire: v });
      this.vocabularyLoaded = JSON.stringify(v);
    } catch (e) {
      this.fail(t("Dictée : {0}", tMessage(e)));
    }
  }
}
