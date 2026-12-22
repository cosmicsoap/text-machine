// Mode sombre : thème clair, sombre, ou celui du système (par défaut).
// Le choix est gardé par la fenêtre (localStorage « tm.theme »).
//
// Tout passe par l'attribut data-theme de <html> ("light" ou "dark") : les
// couleurs de l'interface sont des variables CSS (--ink, --desk…) que
// styles.css redéfinit en mode sombre. La page du document, elle, est
// assombrie par un filtre qui inverse les couleurs (le noir devient blanc,
// le surligneur jaune reste jaune) ; les images sont ré-inversées pour
// garder leurs vraies couleurs. Les fichiers, l'impression et le PDF ne
// changent jamais : ils restent en noir sur blanc.
//
// La classe « page-light » sur <html> garde la page blanche en mode sombre.

import { getCurrentWindow } from "@tauri-apps/api/window";

import { t } from "./i18n";

export type ThemeChoice = "system" | "light" | "dark";

export const THEME_LABELS: [ThemeChoice, string][] = [
  ["system", t("Comme le système")],
  ["light", t("Clair")],
  ["dark", t("Sombre")],
];

const KEY = "tm.theme";
const PAGE_KEY = "tm.themePageLight";
const media = window.matchMedia("(prefers-color-scheme: dark)");

function read(key: string, fallback: string) {
  try {
    return localStorage.getItem(key) ?? fallback;
  } catch {
    return fallback;
  }
}

function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* pas grave */
  }
}

let choice: ThemeChoice = (["system", "light", "dark"] as const).find((t) => t === read(KEY, "system")) ?? "system";
let pageLight = read(PAGE_KEY, "0") === "1";

export const themeChoice = () => choice;
export const keepPageLight = () => pageLight;
export const isDark = () => document.documentElement.dataset.theme === "dark";

function apply() {
  const dark = choice === "dark" || (choice === "system" && media.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  document.documentElement.classList.toggle("page-light", pageLight);
}

export function setTheme(next: ThemeChoice) {
  choice = next;
  write(KEY, next);
  // La barre de titre de la fenêtre suit aussi (null = celle du système).
  void getCurrentWindow()
    .setTheme(next === "system" ? null : next)
    .catch(() => {})
    .finally(apply);
  apply();
}

export function setKeepPageLight(on: boolean) {
  pageLight = on;
  write(PAGE_KEY, on ? "1" : "0");
  apply();
}

/** À appeler une fois au démarrage, avant d'afficher quoi que ce soit. */
export function initTheme() {
  apply();
  media.addEventListener("change", apply);
  // Le thème a été changé dans une autre fenêtre.
  window.addEventListener("storage", (e) => {
    if (e.key !== KEY && e.key !== PAGE_KEY) return;
    choice = (read(KEY, "system") as ThemeChoice) || "system";
    pageLight = read(PAGE_KEY, "0") === "1";
    apply();
  });
  if (choice !== "system") void getCurrentWindow().setTheme(choice).catch(() => {});
}
