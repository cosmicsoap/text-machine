// Correcteur français Grammalecte (Outils > Correcteur Grammalecte).
//
// Grammalecte (https://grammalecte.net) n'est pas dans l'application : on
// l'installe à la demande (voir app/src-tauri/src/correcteur.rs et le crate
// tm-correcteur). Une fois installé, il tourne ici même, dans un « worker »
// (un programme à part de la page) : la frappe n'est jamais ralentie, et
// rien ne part sur Internet.
//
// Comment ça marche :
// 1. chaque paragraphe est envoyé au worker, qui rend ses fautes
//    (orthographe, grammaire, typographie) ;
// 2. les fautes sont soulignées (rouge : orthographe, bleu : grammaire et
//    typographie), sans toucher au document ;
// 3. le curseur dans une faute affiche une bulle : l'explication, les
//    corrections proposées (un clic remplace), « Ignorer » et, pour un mot
//    inconnu, « Ajouter au dictionnaire ».
// Les résultats sont gardés par texte de paragraphe : un paragraphe déjà
// vérifié ne l'est pas deux fois.

import type { Editor } from "@tiptap/core";
import { Extension } from "@tiptap/core";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import type { Node as PmNode } from "@tiptap/pm/model";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { t, tp, num, tMessage } from "./i18n";

/** Une faute trouvée dans un paragraphe. */
export interface Fault {
  start: number;
  end: number;
  kind: "spell" | "gram" | "typo";
  message: string;
  suggestions: string[];
  /** Règle de Grammalecte (pour « Ignorer »), ou le mot inconnu. */
  rule: string;
}

interface Progress {
  etape: string;
  fait: number;
  total: number;
}

/** Fautes de typographie : soulignées plus discrètement. */
const TYPO_TYPES = new Set(["typo", "apos", "esp", "nbsp", "eepi", "tu", "maj", "num", "virg", "unit", "liga"]);

// Partie du worker écrite pour Text Machine : elle reçoit les paragraphes
// et rend les fautes. Le reste (Grammalecte et ses dictionnaires) vient de
// `correcteur_code`.
const WORKER_GLUE = `
;helpers.loadFile = (p) => GRAMMALECTE_FICHIERS[p] ?? null;
let tmSpell = null;
onmessage = (e) => {
  const m = e.data;
  try {
    if (m.type === "init") {
      conj.init(helpers.loadFile("grammalecte/fr/conj_data.json"));
      phonet.init(helpers.loadFile("grammalecte/fr/phonet_data.json"));
      mfsp.init(helpers.loadFile("grammalecte/fr/mfsp_data.json"));
      thesaurus.init(helpers.loadFile("grammalecte/fr/thesaurus1_data.json"), helpers.loadFile("grammalecte/fr/thesaurus2_data.json"));
      gc_engine.load("JavaScript", "aHSL", "grammalecte/graphspell/_dictionaries");
      tmSpell = gc_engine.getSpellChecker();
      for (const [k, v] of Object.entries(m.options || {})) gc_engine.setOption(k, v);
      postMessage({ type: "ready" });
    } else if (m.type === "options") {
      for (const [k, v] of Object.entries(m.options)) gc_engine.setOption(k, v);
      postMessage({ type: "options" });
    } else if (m.type === "check") {
      // Les traits d'union conditionnels deviennent des espaces : même longueur.
      const text = m.text.replace(/\\u00ad/g, " ");
      const gram = gc_engine.parse(text, "FR", false, null, false) || [];
      const spell = tmSpell.parseParagraph(text) || [];
      postMessage({
        type: "result",
        text: m.text,
        gram: gram.map((g) => ({ start: g.nStart, end: g.nEnd, type: g.sType, message: g.sMessage, suggestions: g.aSuggestions || [], rule: g.sRuleId })),
        spell: spell.map((s) => ({ start: s.nStart, end: s.nEnd, word: s.sValue })),
      });
    } else if (m.type === "suggest") {
      const words = [];
      for (const list of tmSpell.suggest(m.word, 8)) for (const w of list) if (!words.includes(w)) words.push(w);
      postMessage({ type: "suggest", word: m.word, words });
    }
  } catch (err) {
    postMessage({ type: "error", text: m && m.text, message: String(err) });
  }
};
`;

const key = new PluginKey<DecorationSet>("grammar");

/** Le texte d'un paragraphe, une position par caractère (comme ProseMirror). */
function blockText(node: PmNode): string {
  return node.textBetween(0, node.content.size, undefined, " ");
}

function prefs(name: string, fallback: string) {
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

export class Grammar {
  installed = false;
  private worker: Worker | null = null;
  private ready = false;
  private starting: Promise<void> | null = null;
  /** Fautes par texte de paragraphe. */
  private cache = new Map<string, Fault[]>();
  /** Paragraphes envoyés au worker, pas encore revenus. */
  private waiting = new Set<string>();
  private timer: number | undefined;
  /** Fautes ignorées pendant cette session (« règle|passage »). */
  private ignored = new Set<string>();
  /** Mots ajoutés au dictionnaire personnel (gardés sur l'ordinateur). */
  private personal = new Set<string>(JSON.parse(prefs("dictionnaire", "[]")) as string[]);
  private bubble = document.getElementById("grammar-bubble") as HTMLElement;
  private suggestWaiters = new Map<string, (words: string[]) => void>();
  private dialog = document.getElementById("grammar-dialog") as HTMLDialogElement;
  private unlisten: (() => void) | null = null;

  constructor(
    private getEditor: () => Editor,
    /** Appelé quand le correcteur s'allume ou s'éteint (menu, barre d'outils). */
    private onChange: () => void,
  ) {
    this.bubble.addEventListener("mousedown", (e) => e.preventDefault());
    this.dialog.querySelector("#grammar-install-btn")!.addEventListener("click", () => void this.install());
    this.dialog.querySelector("#grammar-cancel-btn")!.addEventListener("click", () => void invoke("correcteur_annuler_installation"));
    this.dialog.querySelector("#grammar-remove-btn")!.addEventListener("click", () => void this.uninstall());
    this.dialog.querySelector("#grammar-words-btn")!.addEventListener("click", () => this.clearPersonal());
  }

  /** Le correcteur est-il allumé (et installé) ? */
  get enabled() {
    return this.installed && prefs("grammalecte", "1") === "1";
  }

  get typography() {
    return prefs("grammalecteTypo", "1") === "1";
  }

  get nbsp() {
    return prefs("grammalecteNbsp", "0") === "1";
  }

  private options() {
    const typo = this.typography;
    return { typo, apos: typo, eepi: typo, nbsp: this.nbsp };
  }

  /** Au démarrage : le correcteur est-il installé ? Si oui et allumé, on le lance. */
  async init() {
    const state = await invoke<{ installe: boolean }>("correcteur_etat").catch(() => ({ installe: false }));
    this.installed = state.installe;
    if (this.enabled) void this.start();
    this.onChange();
  }

  setEnabled(on: boolean) {
    setPref("grammalecte", on ? "1" : "0");
    if (on && this.installed) void this.start();
    this.refresh();
    this.onChange();
  }

  setTypography(on: boolean) {
    setPref("grammalecteTypo", on ? "1" : "0");
    this.sendOptions();
  }

  setNbsp(on: boolean) {
    setPref("grammalecteNbsp", on ? "1" : "0");
    this.sendOptions();
  }

  private sendOptions() {
    // Les anciennes fautes ne valent plus : tout est revérifié.
    this.cache.clear();
    this.worker?.postMessage({ type: "options", options: this.options() });
    this.refresh();
    this.schedule();
  }

  private start(): Promise<void> {
    if (this.ready) return Promise.resolve();
    this.starting ??= (async () => {
      try {
        const code = await invoke<string>("correcteur_code");
        const url = URL.createObjectURL(new Blob([code, WORKER_GLUE], { type: "text/javascript" }));
        const worker = new Worker(url);
        URL.revokeObjectURL(url);
        worker.onmessage = (e) => this.received(e.data);
        worker.onerror = (e) => console.error("Grammalecte :", e.message);
        this.worker = worker;
        await new Promise<void>((resolve, reject) => {
          const first = (e: MessageEvent) => {
            if (e.data?.type === "ready") resolve();
            else if (e.data?.type === "error") reject(new Error(e.data.message));
          };
          worker.addEventListener("message", first, { once: true });
          // Programme abîmé (installation incomplète…) : on n'attend pas pour rien.
          worker.addEventListener("error", (e) => reject(new Error(e.message)), { once: true });
          worker.postMessage({ type: "init", options: this.options() });
        });
        this.ready = true;
        this.schedule();
      } catch (e) {
        console.error("Grammalecte :", e);
        this.worker?.terminate();
        this.worker = null;
        this.starting = null;
      }
    })();
    return this.starting;
  }

  private stop() {
    this.worker?.terminate();
    this.worker = null;
    this.ready = false;
    this.starting = null;
    this.waiting.clear();
  }

  // --- Vérification ---

  /** Après une modification : vérifie les paragraphes nouveaux, un peu plus tard. */
  schedule() {
    if (!this.enabled) return;
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => this.checkAll(), 400);
  }

  private checkAll() {
    if (!this.ready || !this.worker) return;
    const { doc } = this.getEditor().state;
    const seen = new Set<string>();
    doc.descendants((node) => {
      if (!node.isTextblock) return true;
      if (node.type.spec.code) return false;
      const text = blockText(node);
      if (text.trim().length > 1 && !this.cache.has(text) && !this.waiting.has(text) && !seen.has(text)) {
        seen.add(text);
        this.waiting.add(text);
        this.worker!.postMessage({ type: "check", text });
      }
      return false;
    });
    // La mémoire ne grossit pas sans fin : on oublie ce qui n'est plus là.
    if (this.cache.size > 5000) this.cache.clear();
  }

  private received(data: { type: string; [k: string]: unknown }) {
    if (data.type === "result") {
      const text = data.text as string;
      this.waiting.delete(text);
      const gram = (data.gram as { start: number; end: number; type: string; message: string; suggestions: string[]; rule: string }[]).map(
        (g): Fault => ({
          start: g.start,
          end: g.end,
          kind: TYPO_TYPES.has(g.type) ? "typo" : "gram",
          message: g.message,
          suggestions: g.suggestions,
          rule: g.rule,
        }),
      );
      const spell = (data.spell as { start: number; end: number; word: string }[]).map(
        (s): Fault => ({ start: s.start, end: s.end, kind: "spell", message: t("Mot inconnu du dictionnaire."), suggestions: [], rule: s.word }),
      );
      this.cache.set(text, [...spell, ...gram]);
      // Quand plus rien n'est en attente, on redessine (une seule fois).
      if (!this.waiting.size) this.refresh();
    } else if (data.type === "suggest") {
      this.suggestWaiters.get(data.word as string)?.(data.words as string[]);
      this.suggestWaiters.delete(data.word as string);
    } else if (data.type === "error") {
      if (typeof data.text === "string") {
        this.waiting.delete(data.text);
        this.cache.set(data.text, []);
      }
      console.error("Grammalecte :", data.message);
    }
  }

  /** Redessine les soulignements. */
  refresh() {
    const editor = this.getEditor();
    editor.view.dispatch(editor.state.tr.setMeta(key, "refresh"));
  }

  private visible(text: string, fault: Fault): boolean {
    if (fault.kind === "spell" && this.personal.has(fault.rule)) return false;
    return !this.ignored.has(`${fault.rule}|${text.slice(fault.start, fault.end)}`);
  }

  decorations(state: EditorState): DecorationSet {
    if (!this.enabled) return DecorationSet.empty;
    const decos: Decoration[] = [];
    state.doc.descendants((node, pos) => {
      if (!node.isTextblock) return true;
      const text = blockText(node);
      for (const fault of this.cache.get(text) ?? []) {
        if (!this.visible(text, fault) || fault.end <= fault.start) continue;
        decos.push(
          Decoration.inline(pos + 1 + fault.start, pos + 1 + fault.end, { class: `gl-fault gl-${fault.kind}` }, { fault, text }),
        );
      }
      return false;
    });
    return DecorationSet.create(state.doc, decos);
  }

  // --- La bulle sous une faute ---

  /** La faute sous le curseur, s'il y en a une. */
  private faultAtCursor(): { from: number; to: number; fault: Fault; text: string } | null {
    const { state } = this.getEditor();
    const set = key.getState(state);
    if (!set || !state.selection.empty) return null;
    const pos = state.selection.from;
    const found = set.find(pos, pos).find((d) => d.from <= pos && pos <= d.to);
    if (!found) return null;
    const spec = found.spec as { fault: Fault; text: string };
    return { from: found.from, to: found.to, ...spec };
  }

  async refreshBubble() {
    const editor = this.getEditor();
    const at = this.enabled && editor.isFocused ? this.faultAtCursor() : null;
    if (!at) {
      this.bubble.hidden = true;
      return;
    }
    const { fault } = at;
    let suggestions = fault.suggestions;
    if (fault.kind === "spell") suggestions = await this.suggest(fault.rule);
    // Le curseur a pu bouger pendant la recherche des suggestions.
    const still = this.faultAtCursor();
    if (!still || still.from !== at.from || still.to !== at.to) return;

    this.bubble.replaceChildren();
    const message = document.createElement("p");
    message.className = "grammar-message";
    message.textContent = fault.message;
    this.bubble.append(message);
    const list = document.createElement("div");
    list.className = "grammar-suggestions";
    for (const s of suggestions.slice(0, 6)) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "grammar-suggestion";
      b.textContent = s.replace(/ /g, "⍽") || "(supprimer)";
      b.title = t("Remplacer");
      b.addEventListener("click", () => this.replace(at.from, at.to, s));
      list.append(b);
    }
    if (!suggestions.length) {
      const none = document.createElement("span");
      none.className = "grammar-none";
      none.textContent = t("Pas de proposition");
      list.append(none);
    }
    this.bubble.append(list);
    const actions = document.createElement("div");
    actions.className = "grammar-actions";
    const ignore = document.createElement("button");
    ignore.type = "button";
    ignore.textContent = t("Ignorer");
    ignore.addEventListener("click", () => {
      this.ignored.add(`${fault.rule}|${at.text.slice(fault.start, fault.end)}`);
      this.bubble.hidden = true;
      this.refresh();
    });
    actions.append(ignore);
    if (fault.kind === "spell") {
      const add = document.createElement("button");
      add.type = "button";
      add.textContent = t("Ajouter au dictionnaire");
      add.addEventListener("click", () => {
        this.personal.add(fault.rule);
        setPref("dictionnaire", JSON.stringify([...this.personal]));
        this.bubble.hidden = true;
        this.refresh();
      });
      actions.append(add);
    }
    this.bubble.append(actions);

    this.bubble.hidden = false;
    const coords = editor.view.coordsAtPos(at.from);
    const box = this.bubble.getBoundingClientRect();
    this.bubble.style.left = `${Math.min(window.innerWidth - box.width - 8, Math.max(8, coords.left))}px`;
    const below = coords.bottom + 6;
    this.bubble.style.top = `${below + box.height > window.innerHeight - 8 ? coords.top - box.height - 6 : below}px`;
  }

  hideBubble() {
    this.bubble.hidden = true;
  }

  private suggest(word: string): Promise<string[]> {
    if (!this.worker) return Promise.resolve([]);
    return new Promise((resolve) => {
      this.suggestWaiters.set(word, resolve);
      this.worker!.postMessage({ type: "suggest", word });
      window.setTimeout(() => {
        if (this.suggestWaiters.delete(word)) resolve([]);
      }, 2000);
    });
  }

  private replace(from: number, to: number, text: string) {
    const editor = this.getEditor();
    editor.chain().focus().insertContentAt({ from, to }, text).run();
    this.bubble.hidden = true;
  }

  private clearPersonal() {
    this.personal.clear();
    setPref("dictionnaire", "[]");
    this.renderDialog();
    this.refresh();
  }

  // --- Fenêtre : installer, désinstaller, réglages ---

  async openDialog() {
    this.renderDialog();
    this.dialog.showModal();
  }

  private renderDialog(progress?: Progress) {
    const q = <T extends HTMLElement>(sel: string) => this.dialog.querySelector<T>(sel)!;
    const installing = !!progress;
    q("#grammar-status").textContent = this.installed
      ? t("Grammalecte est installé. Il vérifie l'orthographe, la grammaire et la typographie pendant que vous écrivez, sans Internet.")
      : t("Grammalecte n'est pas encore installé (environ 7 Mo à télécharger depuis le site des extensions de Mozilla, une seule fois).");
    q("#grammar-install-btn").hidden = this.installed || installing;
    q("#grammar-cancel-btn").hidden = !installing;
    q("#grammar-remove-btn").hidden = !this.installed || installing;
    q("#grammar-options").hidden = !this.installed;
    const bar = q<HTMLProgressElement>("#grammar-progress");
    bar.hidden = !installing;
    if (progress) {
      bar.max = Math.max(1, progress.total);
      bar.value = progress.fait;
      q("#grammar-step").textContent = tMessage(progress.etape);
    } else {
      q("#grammar-step").textContent = "";
    }
    q<HTMLInputElement>("#grammar-on").checked = this.enabled;
    q<HTMLInputElement>("#grammar-typo").checked = this.typography;
    q<HTMLInputElement>("#grammar-nbsp").checked = this.nbsp;
    const words = q("#grammar-words-btn");
    words.textContent = tp(this.personal.size, "Vider le dictionnaire personnel ({0} mot)", "Vider le dictionnaire personnel ({0} mots)", num(this.personal.size));
    words.hidden = !this.personal.size;
  }

  private async install() {
    this.unlisten ??= await listen<Progress>("correcteur-progression", (e) => this.renderDialog(e.payload));
    this.renderDialog({ etape: t("Connexion…"), fait: 0, total: 1 });
    try {
      await invoke("correcteur_installer");
      this.installed = true;
      setPref("grammalecte", "1");
      this.renderDialog();
      void this.start();
      this.onChange();
    } catch (e) {
      this.renderDialog();
      if (String(e) !== "annulé") alert(t("Installation impossible : {0}", tMessage(e)));
    }
  }

  private async uninstall() {
    this.stop();
    try {
      await invoke("correcteur_desinstaller");
    } catch (e) {
      alert(tMessage(e));
    }
    this.installed = false;
    this.cache.clear();
    this.renderDialog();
    this.refresh();
    this.onChange();
  }

  /** Les cases de la fenêtre. */
  bindDialog() {
    const q = <T extends HTMLElement>(sel: string) => this.dialog.querySelector<T>(sel)!;
    q<HTMLInputElement>("#grammar-on").addEventListener("change", (e) => this.setEnabled((e.target as HTMLInputElement).checked));
    q<HTMLInputElement>("#grammar-typo").addEventListener("change", (e) => this.setTypography((e.target as HTMLInputElement).checked));
    q<HTMLInputElement>("#grammar-nbsp").addEventListener("change", (e) => this.setNbsp((e.target as HTMLInputElement).checked));
  }
}

/** L'extension TipTap : soulignements, revérification après chaque frappe. */
export function grammarExtension(getGrammar: () => Grammar | null) {
  return Extension.create({
    name: "grammar",
    addProseMirrorPlugins() {
      return [
        new Plugin<DecorationSet>({
          key,
          state: {
            init: () => DecorationSet.empty,
            apply: (tr, set, _old, state) => {
              const grammar = getGrammar();
              if (!grammar) return DecorationSet.empty;
              if (tr.getMeta(key) === "refresh") return grammar.decorations(state);
              if (tr.docChanged) {
                grammar.schedule();
                return set.map(tr.mapping, tr.doc);
              }
              return set;
            },
          },
          props: {
            decorations: (state) => key.getState(state),
          },
        }),
      ];
    },
  });
}
