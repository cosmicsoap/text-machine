// Traduction de l'interface. Le contenu du document n'est pas concerné.
//
// Le français est la langue source : les textes visibles passent par t("…"), et
// locales/*.json associe chaque phrase française à sa traduction.
//
// t("Enregistrer")                 → « Save » en anglais
// t("Version du {0}", date)        → {0}, {1}… remplacés dans l'ordre
// tp(n, "{0} mot", "{0} mots", n)  → singulier ou pluriel selon n
//
// Une phrase sans traduction s'affiche en français ; `npm run test:i18n` liste
// les manques.
//
// Langue choisie dans Affichage > Langue (« tm.lang »). « Comme le système »
// utilise la langue du système si elle est disponible, sinon l'anglais. Un
// changement prend effet au prochain démarrage.

type Entry = string | Partial<Record<Intl.LDMLPluralRule, string>>;
type Dictionary = Record<string, Entry>;

/** Langues disponibles, avec leur nom natif. */
export const LANGUAGES: { code: string; name: string; locale: string }[] = [
  { code: "fr", name: "Français", locale: "fr-FR" },
  { code: "en", name: "English", locale: "en-US" },
  { code: "es", name: "Español", locale: "es-ES" },
  { code: "de", name: "Deutsch", locale: "de-DE" },
  { code: "it", name: "Italiano", locale: "it-IT" },
  { code: "pt", name: "Português (Brasil)", locale: "pt-BR" },
  { code: "ru", name: "Русский", locale: "ru-RU" },
  { code: "zh", name: "简体中文", locale: "zh-CN" },
  { code: "ja", name: "日本語", locale: "ja-JP" },
];

/** Fichiers de langue chargés à la demande, pour limiter la taille au démarrage. */
const DICTIONARIES = import.meta.glob<Dictionary>("./locales/*.json", { import: "default" });

async function loadDictionary(lang: string): Promise<Dictionary> {
  if (lang === "fr") return {};
  try {
    return (await DICTIONARIES[`./locales/${lang}.json`]?.()) ?? {};
  } catch {
    return {};
  }
}

const KEY = "tm.lang";

/** Préférence : "auto" ou code de langue. */
export function languageChoice(): string {
  try {
    return localStorage.getItem(KEY) ?? "auto";
  } catch {
    return "auto";
  }
}

export function setLanguageChoice(choice: string) {
  try {
    localStorage.setItem(KEY, choice);
  } catch {
    /* non bloquant */
  }
}

/** Langue du système si elle est disponible, sinon l'anglais. */
export function systemLanguage(): string {
  for (const wanted of navigator.languages ?? [navigator.language]) {
    const code = wanted.toLowerCase().split("-")[0];
    if (LANGUAGES.some((l) => l.code === code)) return code;
  }
  return "en";
}

function resolve(choice: string) {
  return LANGUAGES.some((l) => l.code === choice) ? choice : systemLanguage();
}

/** Langue de l'interface, fixée au démarrage. */
export const LANG = resolve(languageChoice());
/** Locale utilisée pour les nombres et les dates. */
export const LOCALE = LANGUAGES.find((l) => l.code === LANG)!.locale;

const dictionary: Dictionary = await loadDictionary(LANG);
const pluralRules = new Intl.PluralRules(LOCALE);

function fill(text: string, args: unknown[]) {
  return text.replace(/\{(\d+)\}/g, (all, i) => (Number(i) < args.length ? String(args[Number(i)]) : all));
}

/** Traduit une phrase française ; {0}, {1}… sont remplacés par les arguments. */
export function t(french: string, ...args: unknown[]): string {
  const entry = dictionary[french];
  const text = typeof entry === "string" && entry ? entry : french;
  return fill(text, args);
}

/**
 * Traduit dans une autre langue que celle de l'interface (annonce d'un
 * changement de langue).
 */
export async function tIn(lang: string, french: string): Promise<string> {
  const entry = (await loadDictionary(lang))[french];
  return typeof entry === "string" && entry ? entry : french;
}

/**
 * Singulier ou pluriel selon `n`. Clé dans les fichiers de langue :
 * « singulier|pluriel ». La traduction est un objet indexé par forme plurielle
 * (one, few, many, other en russe ; other seul en japonais).
 */
export function tp(n: number, one: string, other: string, ...args: unknown[]): string {
  const entry = dictionary[`${one}|${other}`];
  const form = pluralRules.select(n);
  let text: string;
  if (entry && typeof entry === "object") text = entry[form] ?? entry.other ?? other;
  else if (LANG === "fr" || !entry) text = new Intl.PluralRules("fr-FR").select(n) === "one" ? one : other;
  else text = entry;
  return fill(text, args);
}

/** Formate un nombre selon la langue : 12 345 (fr), 12,345 (en)… */
export const num = (n: number, options?: Intl.NumberFormatOptions) => n.toLocaleString(LOCALE, options);

// --- Messages du cœur Rust ---
// Reçus en français, parfois avec une partie variable. Les phrases du
// dictionnaire contenant {0} servent de modèles.

let patterns: [RegExp, string][] | null = null;

/** Traduit un message d'erreur ou d'avancement reçu de Rust. */
export function tMessage(message: unknown): string {
  const text = String(message);
  if (LANG === "fr") return text;
  const exact = dictionary[text];
  if (typeof exact === "string" && exact) return exact;
  patterns ??= Object.keys(dictionary)
    .filter((k) => /\{\d\}/.test(k) && typeof dictionary[k] === "string")
    .map((k) => {
      const source = k
        .split(/(\{\d\})/)
        .map((part) => (/^\{\d\}$/.test(part) ? "([\\s\\S]*?)" : part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")))
        .join("");
      return [new RegExp(`^${source}$`), k] as [RegExp, string];
    });
  for (const [re, key] of patterns) {
    const m = re.exec(text);
    if (m) {
      const order = [...key.matchAll(/\{(\d)\}/g)].map((x) => Number(x[1]));
      const args: string[] = [];
      order.forEach((index, i) => (args[index] = m[i + 1]));
      return fill(dictionary[key] as string, args);
    }
  }
  return text;
}

// --- Textes de index.html ---
// Traduits au démarrage, attributs compris (title, placeholder, aria-label). Le
// document (.ProseMirror) est exclu.

const ATTRIBUTES = ["title", "placeholder", "aria-label", "data-placeholder", "label"];

/** Parcourt `root` et appelle `visit` pour chaque texte d'interface. */
export function walkStatic(root: Element, visit: (text: string, set: (value: string) => void) => void) {
  const skip = (el: Element | null) => !!el?.closest(".ProseMirror, script, style, [data-no-translate]");
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const node = n;
    const raw = node.textContent ?? "";
    const text = raw.trim().replace(/\s+/g, " ");
    if (!text || !/\p{L}/u.test(text) || skip(node.parentElement)) continue;
    visit(text, (value) => {
      const lead = raw.match(/^\s*/)![0];
      const tail = raw.match(/\s*$/)![0];
      node.textContent = lead + value + tail;
    });
  }
  for (const el of root.querySelectorAll("*")) {
    if (skip(el)) continue;
    for (const attr of ATTRIBUTES) {
      const value = el.getAttribute(attr)?.trim();
      if (value && /\p{L}/u.test(value)) visit(value, (v) => el.setAttribute(attr, v));
    }
  }
}

/** Traduit les textes de index.html. */
export function translateStatic(root: Element = document.body) {
  document.documentElement.lang = LANG;
  if (LANG === "fr") return;
  walkStatic(root, (text, set) => {
    const entry = dictionary[text];
    if (typeof entry === "string" && entry) set(entry);
  });
}
