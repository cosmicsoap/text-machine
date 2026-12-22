// Test de la typographie automatique (guillemets, apostrophes, tirets) et de
// la fenêtre Mise en page (formats de livre, taille personnalisée, numéro de
// la première page).
//
// Lancer : npm run test:typographie (dans le dossier app).

import { createServer } from "vite";
import { chromium } from "playwright";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const server = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), server: { port: 1434 }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
let failures = 0;
const show = (s) => JSON.stringify(s).replace(/\u00a0/g, "⍽");
const check = (name, got, wanted) => {
  const ok = JSON.stringify(got) === JSON.stringify(wanted);
  if (!ok) failures++;
  console.log(`${ok ? "ok    " : "ÉCHEC "} ${name}${ok ? "" : ` : ${show(got)} au lieu de ${show(wanted)}`}`);
};
const N = "\u00a0";

/** Une page neuve, avec un document d'un seul paragraphe vide. */
async function openApp(locale, prefs = {}) {
  const page = await browser.newPage({ viewport: { width: 1200, height: 900 }, locale });
  page.on("pageerror", (e) => { failures++; console.log("ÉCHEC  erreur de la page :", e.message); });
  await page.addInitScript({ path: `${here}tauri-mock.js` });
  await page.addInitScript((prefs) => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const doc = { type: "doc", content: [{ type: "paragraph" }] };
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) =>
      cmd === "open_document" ? { tabs: [{ id: "a", title: "Un", document: doc }], page: {} } : invoke(cmd, args);
    for (const [k, v] of Object.entries(prefs)) localStorage.setItem(`tm.${k}`, v);
  }, prefs);
  await page.goto("http://localhost:1434/");
  await page.waitForSelector(".ProseMirror p", { timeout: 20000 });
  await page.waitForTimeout(1200);
  return page;
}

const text = (page) => page.$$eval(".ProseMirror > *:not(.page-spacer)", (els) => els.map((e) => e.textContent).join("\n"));

/** Vide le document, tape `keys` et rend le texte obtenu. */
async function typed(page, keys) {
  await page.click(".ProseMirror");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  // Retour au texte normal (titre, liste…) après l'essai précédent.
  await page.keyboard.press("ControlOrMeta+Alt+0");
  await page.keyboard.type(keys);
  return text(page);
}

try {
  let page = await openApp("fr-FR");
  check("guillemets français", await typed(page, `Il dit "bonjour" et part.`), `Il dit «${N}bonjour${N}» et part.`);
  check("espaces déjà tapées", await typed(page, `Il dit " bonjour " et part.`), `Il dit «${N}bonjour${N}» et part.`);
  check("deux citations", await typed(page, `"a" ("b")`), `«${N}a${N}» («${N}b${N}»)`);
  check("après une apostrophe", await typed(page, `l'"ami"`), `l’«${N}ami${N}»`);
  check("guillemets vides", await typed(page, `""`), `«${N}»`);
  check("apostrophe", await typed(page, `l'ami d'hier`), `l’ami d’hier`);
  check("tiret", await typed(page, `mot -- mot`), `mot – mot`);
  check("tiret long", await typed(page, `mot --- mot`), `mot — mot`);
  check("tiret de dialogue", await typed(page, `-- Bonjour`), `— Bonjour`);
  check("trait d'union gardé", await typed(page, `peut-être`), `peut-être`);
  check("points de suspension", await typed(page, `Euh...`), `Euh…`);
  await typed(page, `a`);
  await typed(page, `---`);
  check("ligne horizontale", await page.$$eval(".ProseMirror hr", (l) => l.length), 1);

  await typed(page, `l'`);
  await page.keyboard.press("Backspace");
  check("Retour arrière rend le signe tapé", await text(page), `l'`);
  await page.keyboard.press("Backspace");
  check("puis efface", await text(page), `l`);
  await typed(page, `l"`);
  await page.keyboard.press("ControlOrMeta+z");
  check("Annuler rend le signe tapé", await text(page), `l"`);

  await typed(page, "```");
  await page.keyboard.type(` x = "a" -- 'b'...`);
  check("rien ne change dans le code", (await page.textContent(".ProseMirror pre code")).trim(), `x = "a" -- 'b'...`);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Backspace");

  // En mode suggestion, le signe remplacé ne laisse pas de texte barré.
  await typed(page, `a`);
  await page.keyboard.press("ControlOrMeta+Alt+Shift+x");
  await page.keyboard.type(` "b" -- l'ami...`);
  check("mode suggestion", [await text(page), await page.$$eval(".ProseMirror del", (l) => l.length), await page.$$eval(".ProseMirror ins", (l) => l.length > 0)], [`a «${N}b${N}» – l’ami…`, 0, true]);
  await page.keyboard.press("ControlOrMeta+Alt+Shift+x");

  // Rechercher avec les signes du clavier.
  await typed(page, `l'ami`);
  await page.keyboard.press("ControlOrMeta+f");
  await page.keyboard.type(`l'ami`);
  await page.waitForTimeout(300);
  check("la recherche trouve l’apostrophe courbe", await page.$$eval(".search-match", (l) => l.length), 1);
  await page.keyboard.press("Escape");

  // Mise en page.
  const openDialog = async () => {
    await page.click(`#menubar >> text="Fichier"`);
    await page.click(`.menu.popup > .menu-item:has(.label:text-is("Mise en page…"))`);
    await page.waitForSelector("#page-dialog[open]");
  };
  const ok = async () => {
    await page.click(`#page-dialog button[value="ok"]`);
    await page.waitForTimeout(400);
  };
  const paper = () =>
    page.evaluate(() => {
      const p = document.querySelector("#sheets").parentElement.style;
      const cm = (v) => +((parseFloat(p.getPropertyValue(v)) * 2.54) / 96).toFixed(2);
      return [cm("--page-w"), cm("--page-h"), cm("--m-left")];
    });
  await openDialog();
  await page.selectOption(`#page-dialog [name="size"]`, "Pocket");
  await page.fill(`[name="firstPageNumber"]`, "12");
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/mise-en-page.png` });
  await ok();
  await page.keyboard.type("!");
  check("on peut écrire tout de suite après", (await text(page)).includes("!"), true);
  check("livre de poche, marges réduites", await paper(), [11, 18, 1.5]);
  check("premier numéro", await page.textContent(".page-number"), "12");
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/poche.png` });
  await openDialog();
  check("orientation montrée", await page.isVisible("#page-orientation"), true);
  await page.selectOption(`#page-dialog [name="size"]`, "Custom");
  check("taille à choisir", [await page.isVisible("#page-custom"), await page.isVisible("#page-orientation")], [true, false]);
  check("taille de départ", await page.inputValue(`[name="customWidth"]`), "11");
  await page.fill(`[name="customWidth"]`, "20");
  await page.fill(`[name="customHeight"]`, "12.5");
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/perso.png` });
  await ok();
  check("taille personnalisée, plus large que haute", await paper(), [20, 12.5, 1.5]);
  await openDialog();
  check("taille retrouvée", [await page.inputValue(`[name="customWidth"]`), await page.inputValue(`[name="customHeight"]`)], ["20", "12.5"]);
  await page.fill(`[name="left"]`, "10");
  await page.fill(`[name="right"]`, "10");
  await ok();
  check("il reste de la place pour le texte", (await paper())[2], 8.5);
  await page.close();

  page = await openApp("fr-FR", { quotes: "english" });
  check("guillemets anglais", await typed(page, `"it's 'ok'"`), `“it’s ‘ok’”`);
  await page.close();
  page = await openApp("fr-FR", { typography: "0" });
  check("option éteinte", await typed(page, `"l'ami" -- ...`), `"l'ami" -- ...`);
} catch (e) {
  failures++;
  console.log("ÉCHEC ", e);
} finally {
  await browser.close();
  await server.close();
}
console.log(failures ? `${failures} problème(s).` : "Tout va bien.");
process.exit(failures ? 1 : 0);
