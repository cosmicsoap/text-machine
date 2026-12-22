// Fichier > Nouveau à partir d'un modèle… : une fenêtre avec les modèles
// proposés d'office (écrits ici, dans la langue de l'interface) et ceux de
// l'utilisateur, de simples documents dans « Documents/Text Machine/Modèles »
// (src-tauri/src/modeles.rs). On travaille toujours sur une copie sans nom.

import type { JSONContent } from "@tiptap/core";
import { invoke } from "@tauri-apps/api/core";

import { LOCALE, t, tMessage } from "./i18n";
import type { TabData } from "./tabs";

// --- Petites briques pour écrire un document -----------------------------------

const text = (s: string): JSONContent[] => (s ? [{ type: "text", text: s }] : []);
const p = (s = "", attrs: Record<string, unknown> = {}): JSONContent => ({ type: "paragraph", attrs, content: text(s) });
/** Niveau 1 : le titre du document ; 2 : « Titre 1 » ; 3 : « Titre 2 ». */
const h = (level: number, s: string): JSONContent => ({ type: "heading", attrs: { level }, content: text(s) });
const subtitle = (s: string) => p(s, { customStyle: "sous-titre" });
const right = (s: string) => p(s, { textAlign: "right" });
/** Plusieurs lignes dans un même paragraphe. */
const lines = (...all: string[]): JSONContent => ({
  type: "paragraph",
  content: all.flatMap((s, i) => (i ? [{ type: "hardBreak" }, ...text(s)] : text(s))),
});
const bullets = (...all: string[]): JSONContent => ({
  type: "bulletList",
  content: all.map((s) => ({ type: "listItem", content: [p(s)] })),
});
const tasks = (...all: string[]): JSONContent => ({
  type: "taskList",
  content: all.map((s) => ({ type: "taskItem", attrs: { checked: false }, content: [p(s)] })),
});
const doc = (...content: JSONContent[]): JSONContent => ({ type: "doc", content });
const oneTab = (...content: JSONContent[]): TabData[] => [{ title: t("Onglet 1"), document: doc(...content) }];

const today = () => new Date().toLocaleDateString(LOCALE, { day: "numeric", month: "long", year: "numeric" });

interface Template {
  name: string;
  detail: string;
  tabs: () => TabData[];
  /** Où placer le curseur dans le premier onglet (« start » sinon). */
  cursor?: "end";
}

const BUILTIN: Template[] = [
  {
    name: t("Lettre"),
    detail: t("Expéditeur, destinataire, objet et formule de politesse"),
    tabs: () =>
      oneTab(
        lines(t("Prénom Nom"), t("Adresse"), t("Code postal et ville")),
        { ...lines(t("Nom du destinataire"), t("Adresse"), t("Code postal et ville")), attrs: { textAlign: "right" } },
        right(today()),
        p(t("Objet : le sujet de la lettre")),
        p(t("Madame, Monsieur,")),
        p(t("Écrivez ici le texte de la lettre.")),
        p(t("Je vous prie d'agréer, Madame, Monsieur, mes salutations distinguées.")),
        right(t("Prénom Nom")),
      ),
  },
  {
    name: t("CV"),
    detail: t("Expérience, formation, compétences et langues"),
    tabs: () => {
      const job = [h(3, t("Poste, entreprise")), p(t("Dates et lieu")), bullets(t("Ce que vous avez fait, en une ligne"))];
      return oneTab(
        h(1, t("Prénom Nom")),
        subtitle(t("Métier ou poste recherché")),
        p(t("Téléphone, e-mail, ville")),
        h(2, t("Expérience")),
        ...job,
        ...job,
        h(2, t("Formation")),
        h(3, t("Diplôme, école")),
        p(t("Dates et lieu")),
        h(2, t("Compétences")),
        bullets(t("Une compétence"), t("Une compétence")),
        h(2, t("Langues parlées")),
        bullets(t("Langue, niveau")),
      );
    },
  },
  {
    name: t("Compte rendu de réunion"),
    detail: t("Participants, ordre du jour, décisions et tâches"),
    tabs: () =>
      oneTab(
        h(1, t("Compte rendu de réunion")),
        subtitle(today()),
        h(2, t("Participants")),
        bullets(t("Prénom Nom")),
        h(2, t("Ordre du jour")),
        bullets(t("Premier point"), t("Deuxième point")),
        h(2, t("Décisions")),
        bullets(t("Ce qui a été décidé")),
        h(2, t("À faire")),
        tasks(t("Tâche, personne, date limite"), t("Tâche, personne, date limite")),
        h(2, t("Prochaine réunion")),
        p(t("Dates et lieu")),
      ),
  },
  {
    name: t("Rapport"),
    detail: t("Page de titre, table des matières et parties"),
    tabs: () => {
      const part = (title: string) => [h(2, title), p(t("Écrivez ici."))];
      return oneTab(
        h(1, t("Titre du rapport")),
        subtitle(t("Prénom Nom")),
        subtitle(today()),
        { type: "tableOfContents" },
        { type: "pageBreak" },
        ...part(t("Introduction")),
        ...part(t("Première partie")),
        ...part(t("Deuxième partie")),
        ...part(t("Conclusion")),
      );
    },
  },
  {
    name: t("Roman"),
    detail: t("Un onglet par chapitre, les personnages et un tableau d'idées"),
    cursor: "end",
    tabs: () => [
      ...[1, 2, 3].map((n) => ({
        title: t("Chapitre {0}", n),
        document: doc(h(2, t("Chapitre {0}", n)), p()),
      })),
      {
        title: t("Personnages"),
        document: doc(h(2, t("Personnages")), h(3, t("Prénom Nom")), bullets(t("Son caractère"), t("Ce qu'il ou elle veut"), t("Son secret"))),
      },
      {
        title: t("Idées"),
        document: doc({ type: "postitBoard", content: [{ type: "postit", attrs: { color: "jaune" }, content: text(t("Une idée pour la suite")) }] }),
      },
    ],
  },
];

// --- La fenêtre ------------------------------------------------------------------

interface Options {
  /** Commence un document sans nom avec ces onglets. */
  create: (tabs: TabData[], cursor: "start" | "end") => Promise<void>;
  /** Commence un document sans nom, copie du modèle `path`. */
  openCopy: (path: string) => Promise<void>;
}

const $ = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!;

export class Templates {
  private dialog = $<HTMLDialogElement>("#templates-dialog");

  constructor(private options: Options) {
    $("#templates-builtin").append(
      ...BUILTIN.map((m) => this.card(m.name, m.detail, () => this.options.create(m.tabs(), m.cursor ?? "start"))),
    );
    $("#templates-folder").addEventListener("click", async () => {
      try {
        await invoke("open_link", { target: await invoke<string>("modeles_dossier") });
      } catch (e) {
        alert(tMessage(e));
      }
    });
    // De retour du Finder, où l'on a pu ajouter ou retirer un modèle.
    window.addEventListener("focus", () => {
      if (this.dialog.open) void this.renderOwn();
    });
  }

  private card(name: string, detail: string, choose: () => Promise<void>) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "template-card";
    const title = document.createElement("strong");
    title.textContent = name;
    button.append(title);
    if (detail) {
      const small = document.createElement("small");
      small.textContent = detail;
      button.append(small);
    }
    button.addEventListener("click", () => {
      this.dialog.close();
      void choose();
    });
    return button;
  }

  // Le dossier n'est lu qu'ici : sur Mac, le premier accès à « Documents »
  // demande l'autorisation, autant que ce soit au moment où l'on en a besoin.
  private async renderOwn() {
    const own = await invoke<{ name: string; path: string }[]>("modeles_liste").catch(() => null);
    $("#templates-own").replaceChildren(
      ...(own ?? []).map((m) => this.card(m.name, "", () => this.options.openCopy(m.path))),
    );
    $("#templates-empty").hidden = !!own?.length;
  }

  async open() {
    this.dialog.showModal();
    await this.renderOwn();
  }
}
