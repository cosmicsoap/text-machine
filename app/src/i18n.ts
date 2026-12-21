// Langue de l'interface (menus, boutons, messages). Le texte du document,
// lui, n'est jamais traduit.
//
// Le français reste la langue « source » : dans le code, chaque texte visible
// est écrit en français et passe par t("…"). Les fichiers locales/*.json
// donnent, pour chaque phrase française, sa traduction dans une langue :
//
//   t("Enregistrer")                    → « Save » en anglais
//   t("Version du {0}", date)           → {0}, {1}… sont remplacés dans l'ordre
//   tp(n, "{0} mot", "{0} mots", n)     → singulier ou pluriel selon n
//
// Une phrase absente d'un fichier de langue s'affiche en français (rien ne
// casse). Le test `npm run test:i18n` liste les phrases qui manquent.
//
// La langue est choisie dans Affichage > Langue (gardée sous « tm.lang ») ;
// « Comme le système » prend celle de l'ordinateur si elle est disponible,
// sinon l'anglais. Le changement prend effet au prochain démarrage.

type Entry = string | Partial<Record<Intl.LDMLPluralRule, string>>;
type Dictionary = Record<string, Entry>;

/** Langues proposées, chacune écrite dans sa propre langue. */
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

/**
 * Les fichiers de langue, chargés à la demande : seule la langue choisie
 * est lue au démarrage (les neuf ensemble pesaient un tiers de l'appli).
 */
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

/** Le choix gardé : "auto" (comme le système) ou un code de langue. */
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
    /* pas grave */
  }
}

/** Langue de l'ordinateur, si Text Machine la connaît (sinon l'anglais). */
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

/** Langue de l'interface pour toute la durée de cette ouverture de l'appli. */
export const LANG = resolve(languageChoice());
/** Pour les nombres et les dates : « 1 234 » en français, « 1,234 » en anglais… */
export const LOCALE = LANGUAGES.find((l) => l.code === LANG)!.locale;

const dictionary: Dictionary = await loadDictionary(LANG);
const pluralRules = new Intl.PluralRules(LOCALE);

function fill(text: string, args: unknown[]) {
  return text.replace(/\{(\d+)\}/g, (all, i) => (Number(i) < args.length ? String(args[Number(i)]) : all));
}

/** Traduit une phrase française ; {0}, {1}… reçoivent les valeurs données. */
export function t(french: string, ...args: unknown[]): string {
  const entry = dictionary[french];
  const text = typeof entry === "string" && entry ? entry : french;
  return fill(text, args);
}

/** Traduit dans une autre langue que celle de l'interface (pour annoncer un changement). */
export async function tIn(lang: string, french: string): Promise<string> {
  const entry = (await loadDictionary(lang))[french];
  return typeof entry === "string" && entry ? entry : french;
}

/**
 * Singulier ou pluriel selon `n`. La clé dans les fichiers de langue est
 * « singulier|pluriel » ; sa traduction est un objet par forme de la langue
 * (le russe en a quatre : one, few, many, other ; le japonais une seule).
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

/** Un nombre écrit à la façon de la langue : 12 345 (fr), 12,345 (en)… */
export const num = (n: number, options?: Intl.NumberFormatOptions) => n.toLocaleString(LOCALE, options);

// --- Messages venus du cœur Rust ---
// Ils arrivent en français, parfois avec un morceau variable (un nom de
// fichier…). Chaque phrase du dictionnaire qui contient {0} sert de modèle.

let patterns: [RegExp, string][] | null = null;

/** Traduit un message d'erreur ou d'avancement venu du cœur Rust. */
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

// --- Textes écrits dans index.html ---
// Au démarrage, chaque texte et chaque bulle d'aide (title, placeholder,
// aria-label) de la fenêtre est traduit s'il est dans le dictionnaire. Le
// texte du document (.ProseMirror) n'est jamais touché.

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

/** Traduit les textes de index.html dans la langue choisie. */
export function translateStatic(root: Element = document.body) {
  document.documentElement.lang = LANG;
  if (LANG === "fr") return;
  walkStatic(root, (text, set) => {
    const entry = dictionary[text];
    if (typeof entry === "string" && entry) set(entry);
  });
}
