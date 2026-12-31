// Test du plan : fiches, compteurs, numéros, déplacements, et données
// enregistrées avec le document.
//
// npm run test:plan (dossier app)

import { createServer } from "vite";
import { chromium } from "playwright";
import { fileURLToPath } from "node:url";

const server = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), server: { port: 1437 }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
let failures = 0;
const check = (name, ok, detail = "") => {
  if (!ok) failures++;
  console.log(`${ok ? "ok    " : "ÉCHEC "} ${name}${ok ? "" : ` ${detail}`}`);
};

function fakeTauri() {
  const doc = (...lines) => ({ type: "doc", content: lines.map((l) => ({ type: "paragraph", content: l ? [{ type: "text", text: l }] : [] })) });
  const files = {
    "/d/Roman.docx": {
      tabs: [
        { id: "p", title: "Prologue", document: doc("un deux"), unnumbered: true },
        { id: "a", title: "Arrivée", document: doc("un deux trois"), goal: 4, description: "Jeanne arrive." },
        {
          id: "b", title: "Clés", document: doc("un"), children: [
            { id: "b1", title: "Tiroir", document: doc("un deux"), goal: 10 },
            { id: "b2", title: "Lampe", document: doc("un deux trois"), goal: 10 },
          ],
        },
        { id: "o", title: "Personnages", document: doc("un deux trois quatre"), outsidePlan: true },
        { id: "c", title: "Départ", document: doc("") },
      ],
      page: {},
    },
  };
  window.__saved = null;
  let next = 0;
  const textOf = (n) => (n.text ?? "") + (n.content ?? []).map(textOf).join(n.type === "doc" ? "\n" : "");
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => ++next,
    unregisterCallback() {},
    convertFileSrc: (s) => s,
    async invoke(cmd, args) {
      switch (cmd) {
        case "plugin:app|version": return "1.2.3";
        case "plugin:dialog|message": return "Supprimer";
        case "load_session": return { recent: [], lastFile: "/d/Roman.docx", defaultStyles: null };
        case "same_file": return null;
        case "open_document": return structuredClone(files[args.path]);
        case "save_document": window.__saved = structuredClone(args.file); return null;
        case "take_opened_files": case "list_system_fonts": case "list_imported_fonts": case "list_versions": return [];
        case "paths_exist": return args.paths.map(() => true);
        case "text_stats": {
          const text = textOf(args.doc);
          return { words: text.split(/\s+/).filter(Boolean).length, characters: text.replace(/\n/g, "").length, charactersNoSpaces: 0 };
        }
        case "correcteur_etat": case "dictee_etat": return { installe: false };
        default: return null;
      }
    },
  };
  localStorage.setItem("tm.guideVersion", "1.2.3");
  if (!localStorage.getItem("tm.lang")) localStorage.setItem("tm.lang", "fr");
}

const context = await browser.newContext({ viewport: { width: 1360, height: 1000 }, locale: "fr-FR", deviceScaleFactor: process.env.CAPTURES ? 2 : 1 });
const page = await context.newPage();
page.setDefaultTimeout(5000);
page.on("pageerror", (e) => check("pas d'erreur dans la page", false, e.message));
await page.addInitScript(fakeTauri);
await page.goto("http://localhost:1437/");
await page.waitForSelector(".tab-row");
const wait = (ms = 200) => page.waitForTimeout(ms);
const capture = (name) => process.env.CAPTURES && page.screenshot({ path: `${process.env.CAPTURES}/${name}.png` });
/** « numéro titre écrits/objectif » de chaque fiche. */
const cards = async () =>
  (await page.$$eval(".plan-card", (l) =>
    l.map((c) => [c.querySelector(".plan-number").textContent, c.querySelector(".plan-title").value, `${c.querySelector(".plan-written").textContent}/${c.querySelector(".plan-goal").value}`].filter(Boolean).join(" ")),
  )).join(" | ").replace(/\s/g, " ");
const total = async () => (await page.textContent(".plan-numbers")).replace(/\s/g, " ");
const card = (id) => `.plan-card[data-id="${id}"]`;
const text = () => page.textContent("#editor .ProseMirror");
const menu = async (id, label) => {
  await page.click(`${card(id)} .plan-more`);
  await page.click(`.menu.popup .menu-item:has-text("${label}")`);
  await wait();
};
const drag = async (id, target, y) => {
  const from = await page.locator(`${card(id)} .plan-grip`).boundingBox();
  const to = await page.locator(card(target)).boundingBox();
  await page.mouse.move(from.x + 8, from.y + 12);
  await page.mouse.down();
  await page.mouse.move(to.x + 60, to.y + to.height * y, { steps: 5 });
  await page.mouse.up();
  await wait();
};
const saved = async () => {
  await page.keyboard.press("Control+s");
  await wait();
  return page.evaluate(() => window.__saved.tabs);
};

await wait(500);
check("au départ : la liste des onglets", (await page.isVisible("#tab-tree")) && !(await page.isVisible("#plan-view")));
await page.click('[data-view="plan"]');
await wait(400);
check("fiches, numéros et compteurs", (await cards()) === "Prologue 2/ | 1. Arrivée 3/4 | 2. Clés 6/ | 2.1 Tiroir 2/10 | 2.2 Lampe 3/10 | 3. Départ 0/", await cards());
check("total : sans l'onglet hors du plan", (await total()) === "11 / 24 mots (46 %)", await total());
check("onglet hors du plan listé à part", (await page.$$eval("#plan-outside .plan-outside-title", (l) => l.map((e) => e.textContent).join())) === "Personnages");
await capture("plan");

await page.click(`${card("b1")} .goal-bar`);
check("clic sur une fiche : son texte s'affiche", (await text()) === "un deux", await text());
await page.keyboard.press("Control+End");
await page.keyboard.type(" trois quatre");
await wait(600);
check("écrire : compteurs du sous-onglet, du chapitre et du total", (await cards()).includes("2. Clés 8/ | 2.1 Tiroir 4/10") && (await total()).startsWith("13 / 24"), `${await cards()} ${await total()}`);

await page.click(`${card("c")} .plan-description`);
await page.keyboard.type("Fin ouverte");
await wait(700);
await page.keyboard.type(" ou non");
check("description : le curseur reste dans la fiche", (await page.inputValue(`${card("c")} .plan-description`)) === "Fin ouverte ou non" && (await text()) === "");
await page.fill(`${card("c")} .plan-goal`, "1000");
await page.fill(`${card("c")} .plan-title`, "Le départ");
await page.keyboard.press("Enter");
await page.keyboard.type("Mot");
await wait(600);
check("Entrée dans une fiche : retour au texte", (await text()) === "Mot", await text());
let tabs = await saved();
let last = tabs.at(-1);
check("le plan est enregistré avec le document", last.description === "Fin ouverte ou non" && last.goal === 1000 && last.title === "Le départ" && tabs[0].unnumbered && tabs[3].outsidePlan, JSON.stringify(last));

await page.selectOption("#plan-unit", "signs");
check("signes : objectif converti", (await cards()).includes("3. Le départ 3/6 000"), await cards());
await page.fill(`${card("c")} .plan-goal`, "1500");
last = (await saved()).at(-1);
check("objectif en signes : gardé exact, mots déduits", last.goalSigns === 1500 && last.goal === 250, JSON.stringify(last));
await page.selectOption("#plan-unit", "words");

await menu("a", "Descendre");
check("Descendre : le chapitre passe sous le suivant et ses sous-onglets", (await cards()).startsWith("Prologue 2/ | 1. Clés 8/ | 1.1 Tiroir 4/10 | 1.2 Lampe 3/10 | 2. Arrivée 3/4"), await cards());
await menu("a", "Descendre");
check("Descendre saute l'onglet hors du plan", (await cards()).endsWith("2. Le départ 1/250 | 3. Arrivée 3/4"), await cards());
await menu("a", "Monter");
await menu("a", "Monter");
check("Monter : retour à la place de départ", (await cards()).startsWith("Prologue 2/ | 1. Arrivée 3/4 | 2. Clés"), await cards());

await drag("b2", "b1", 0.1);
check("glisser avant une fiche", (await cards()).includes("2.1 Lampe 3/10 | 2.2 Tiroir 4/10"), await cards());
await drag("c", "b", 0.9);
check("glisser sous un chapitre déplié : premier sous-onglet", (await cards()).includes("2. Clés 9/ | 2.1 Le départ 1/250 | 2.2 Lampe"), await cards());
await drag("c", "p", 0.1);
check("glisser en premier", (await cards()).startsWith("1. Le départ 1/250 | Prologue"), await cards());

await page.click(`${card("b")} .plan-fold`);
check("replier : les sous-onglets sont cachés et comptés", (await cards()).endsWith("3. Clés 8/"), await cards());
await page.click(`${card("b")} .plan-fold`);
await menu("p", "Numéroter");
check("remettre un numéro", (await cards()).includes("2. Prologue"), await cards());
await menu("b", "Sortir du plan");
check("sortir du plan : l'onglet et ses sous-onglets", (await page.$$eval("#plan-outside li", (l) => l.length)) === 4 && !(await cards()).includes("Clés"), await cards());
await page.click('#plan-outside [data-id="b"] .round');
await page.click('.menu.popup .menu-item:has-text("Remettre")');
await wait();
check("remettre dans le plan", (await cards()).includes("4. Clés 8/ | 4.1 Lampe"), await cards());

await menu("b", "Ajouter un sous-onglet");
await page.keyboard.type("Cave");
await wait();
check("ajouter un sous-onglet : on tape son nom", (await cards()).includes("4.3 Cave 0/"), await cards());
await page.click("#plan-add");
await page.keyboard.type("Épilogue");
await wait();
check("ajouter un chapitre", (await cards()).endsWith("5. Épilogue 0/"), await cards());

await page.click('[data-view="tabs"]');
check("retour aux onglets", (await page.$$eval(".tab-title", (l) => l.map((e) => e.textContent))).includes("Cave"));
await page.click('[data-view="plan"]');
await page.reload();
await page.waitForSelector(".plan-card");
check("la vue choisie revient au lancement", await page.isVisible("#plan-view"));

await browser.close();
await server.close();
console.log(failures ? `\n${failures} échec(s).` : "\nTout va bien.");
process.exit(failures ? 1 : 0);
