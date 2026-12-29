// Réglages Tauri propres à une fabrication, écrits sur la sortie standard et
// passés à « tauri build --config ». Lit l'environnement :
//
// - VERSION : version de l'application ;
// - TAURI_SIGNING_PRIVATE_KEY : si présente, produit les fichiers de mise à
//   jour signés ;
// - VITE_SITE_ADRESSE : si présente, les mises à jour sont lues sur le site au
//   lieu de GitHub.

const { VERSION, TAURI_SIGNING_PRIVATE_KEY, VITE_SITE_ADRESSE } = process.env;

const config = {};
if (VERSION) config.version = VERSION;
if (TAURI_SIGNING_PRIVATE_KEY) config.bundle = { createUpdaterArtifacts: true };
else console.error("::warning::Secret TAURI_SIGNING_PRIVATE_KEY absent : pas de fichiers de mise à jour.");
if (VITE_SITE_ADRESSE) {
  const site = new URL(VITE_SITE_ADRESSE);
  if (site.protocol !== "https:") throw new Error("L'adresse du site doit commencer par https://");
  config.plugins = { updater: { endpoints: [`${site.href.replace(/\/+$/, "")}/telechargements/latest.json`] } };
}
console.log(JSON.stringify(config));
