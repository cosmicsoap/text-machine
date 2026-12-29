// Site et nom de l'éditeur, fixés à la fabrication (secrets GitHub Actions, voir
// applications.yml). Sans adresse de site, l'application renvoie vers GitHub.

/** Adresse du site, sans barre oblique finale ; vide si non définie. */
export const SITE = (import.meta.env.VITE_SITE_ADRESSE ?? "").replace(/\/+$/, "");
/** Nom affiché dans « À propos » ; vide si non défini. */
export const SIGNATURE = import.meta.env.VITE_SITE_SIGNATURE ?? "";

/** Dépôt GitHub ; absent de l'application si un site est défini. */
export const DEPOT = import.meta.env.VITE_SITE_ADRESSE ? "" : "https://github.com/cosmicsoap/text-machine";
