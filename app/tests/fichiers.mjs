// Test des fichiers et des menus : modification par un autre programme, reprise
// de la position, « À propos », menus Édition, Zoom, Raccourcis et Fichiers
// récents.
//
// Tauri est simulé par un disque en mémoire (window.__disk).
//
// npm run test:fichiers (dossier app)

import { createServer } from "vite";
import { chromium } from "playwright";
import { fileURLToPath } from "node:url";

const server = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), server: { port: 1432 }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
let failures = 0;
const check = (name, ok, detail = "") => {
  if (!ok) failures++;
  console.log(`${ok ? "ok    " : "ÉCHEC "} ${name}${ok ? "" : ` ${detail}`}`);
};

/** Simulation de Tauri, exécutée dans la page avant l'application. */
function fakeTauri() {
  const listeners = {};
  const callbacks = {};
  let next = 0;
  const text = (s) => ({ type: "paragraph", content: [{ type: "text", text: s }] });
  const saved = JSON.parse(sessionStorage.getItem("disk") ?? "null");
  const long = Array.from({ length: 120 }, (_, i) => text(`Paragraphe ${i} du deuxième onglet.`));
  const disk = (window.__disk = saved ?? {
    file: {
      tabs: [
        { id: "a", title: "Un", document: { type: "doc", content: [text("Texte du disque")] } },
        { id: "b", title: "Deux", document: { type: "doc", content: long } },
      ],
      page: {},
    },
    changed: false,
    writes: 0,
    versions: [],
    missing: null,
    asked: [],
  });
  window.__keep = () => sessionStorage.setItem("disk", JSON.stringify(disk));
  window.__emit = (event) => listeners[event]?.forEach((id) => callbacks[id]({ event, payload: null }));
  window.alert = (m) => disk.asked.push(String(m));
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: (f) => ((callbacks[++next] = f), next),
    unregisterCallback() {},
    convertFileSrc: (s) => s,
    async invoke(cmd, args) {
      switch (cmd) {
        case "plugin:app|version": return "1.2.3";
        case "plugin:event|listen": (listeners[args.event] ??= []).push(args.handler); return 1;
        case "plugin:dialog|message": case "plugin:dialog|ask": disk.asked.push(args.message); return "Cancel";
        case "load_session":
          return disk.missing
            ? { recent: [], lastFile: null, missingFile: disk.missing, defaultStyles: null }
            : { recent: disk.recent ?? ["/tmp/doc.docx", "/Users/lea/Documents/Roman/Chapitre.docx"], lastFile: "/tmp/doc.docx", defaultStyles: null };
        case "open_document":
          if (!args.aside) disk.changed = false;
          return structuredClone(disk.file);
        case "open_guide":
          return { tabs: [{ title: "Présentation", document: { type: "doc", content: [text("Bonjour")] }, children: [{ title: "Licences", document: { type: "doc", content: [text("Texte des licences")] } }] }], page: {} };
        case "renommer_document": {
          disk.asked.push(`${args.path} > ${args.name}`);
          if (args.name === "pris") throw "Un fichier « pris.docx » existe déjà dans ce dossier.";
          return `/tmp/${args.name}.docx`;
        }
        case "modeles_liste": return (disk.templates ?? []).map((name) => ({ name, path: `/modeles/${name}.docx` }));
        case "modeles_enregistrer":
          if (disk.templates?.includes(args.name) && !args.replace) throw "TM_MODELE_EXISTE";
          (disk.templates ??= []).push(args.name);
          return null;
        case "infos_systeme": return "macOS 26.1 (aarch64)";
        case "open_link": disk.link = args.target; return null;
        case "montrer_fichier": disk.shown = args.path; return null;
        case "clear_recent": disk.recent = []; return null;
        case "presse_papiers": return disk.clipboard;
        case "presse_papiers_image": {
          const bytes = new Uint8Array(12);
          bytes.set([1, 0, 0, 0, 1, 0, 0, 0, 255, 0, 0, 255]);
          return bytes.buffer;
        }
        case "file_changed": return disk.changed;
        case "save_document":
          if (disk.changed && !args.force) throw "TM_FICHIER_MODIFIE_AILLEURS";
          disk.changed = false;
          disk.file = structuredClone(args.file);
          disk.writes++;
          return null;
        case "save_version":
          disk.versions.push({ name: args.name, tabs: structuredClone(args.tabs) });
          return { id: String(disk.versions.length), name: args.name, date: args.date };
        case "close_now": disk.closed = true; return null;
        case "take_opened_files": case "list_system_fonts": case "list_imported_fonts": case "list_versions": return [];
        case "paths_exist": return (args?.paths ?? []).map(() => true);
        case "text_stats": return { words: 0, characters: 0, charactersNoSpaces: 0 };
        case "correcteur_etat": case "dictee_etat": return { installe: false };
        default: return null;
      }
    },
  };
  localStorage.setItem("tm.guideVersion", "1.2.3");
  localStorage.setItem("tm.lang", "fr");
}

async function start(prepare, address = "http://localhost:1432/") {
  const context = await browser.newContext({ viewport: { width: 1100, height: 800 }, locale: "fr-FR" });
  const page = await context.newPage();
  page.on("pageerror", (e) => check("pas d'erreur dans la page", false, e.message));
  await page.addInitScript(fakeTauri);
  if (prepare) await page.addInitScript(prepare);
  await page.goto(address);
  await page.waitForSelector(".ProseMirror p");
  await page.waitForTimeout(600);
  const disk = () => page.evaluate(() => window.__disk);
  // Texte du premier onglet.
  const first = (tabs) => JSON.stringify(tabs[0].document);
  const type = async (s) => {
    await page.click(".ProseMirror p");
    await page.keyboard.press("End");
    await page.keyboard.type(s);
  };
  const changeElsewhere = () =>
    page.evaluate(() => {
      window.__disk.file.tabs[0].document.content[0].content[0].text = "Texte de Word";
      window.__disk.changed = true;
    });
  const dialogOpen = () => page.$eval("#conflict-dialog", (d) => d.open);
  return { context, page, disk, first, type, changeElsewhere, dialogOpen };
}

async function conflictKeep() {
  const { context, page, disk, first, type, changeElsewhere, dialogOpen } = await start();
  await type(" un");
  await page.waitForTimeout(1900);
  check("enregistrement ordinaire", (await disk()).writes === 1);
  await changeElsewhere();
  await type(" deux");
  await page.waitForTimeout(1900);
  check("modifié ailleurs : la question est posée", await dialogOpen());
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/conflit.png` });
  check("modifié ailleurs : rien n'est écrasé", first((await disk()).file.tabs).includes("Texte de Word"));
  await page.keyboard.press("Escape");
  await type(" trois");
  await page.waitForTimeout(1900);
  check("décider plus tard : toujours rien d'écrasé, sans redemander", (await disk()).writes === 1 && !(await dialogOpen()));
  await page.keyboard.press("Control+s");
  await page.waitForTimeout(200);
  check("Ctrl+S repose la question", await dialogOpen());
  await page.click('#conflict-dialog button[value="keep"]');
  await page.waitForTimeout(300);
  const d = await disk();
  check("garder mon texte : il est enregistré", first(d.file.tabs).includes("un deux trois"));
  check("garder mon texte : l'autre est une version", d.versions.length === 1 && first(d.versions[0].tabs).includes("Texte de Word"));
  await page.keyboard.type(" quatre"); // sans clic : le curseur doit être revenu dans le texte
  await page.waitForTimeout(1900);
  check("l'enregistrement automatique reprend", first((await disk()).file.tabs).includes("quatre"));
  await context.close();
}

async function conflictReload() {
  const { context, page, disk, first, type, changeElsewhere, dialogOpen } = await start();
  await type(" à moi");
  await changeElsewhere();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.waitForTimeout(200);
  check("retour dans la fenêtre : la question est posée", await dialogOpen());
  await page.click('#conflict-dialog button[value="reload"]');
  await page.waitForTimeout(400);
  const d = await disk();
  check("prendre le fichier : il est affiché", (await page.textContent(".ProseMirror")).includes("Texte de Word"));
  check("prendre le fichier : mon texte est une version", d.versions.length === 1 && first(d.versions[0].tabs).includes("à moi"));
  await context.close();
}

async function conflictClose() {
  const { context, page, disk, first, type, changeElsewhere } = await start();
  await changeElsewhere();
  await type(" derniers mots");
  await page.evaluate(() => window.__emit("before-close"));
  await page.waitForTimeout(500);
  const d = await disk();
  check("fermeture en plein conflit : l'application se ferme", d.closed === true);
  check("fermeture en plein conflit : mon texte est une version", d.versions.length === 1 && first(d.versions[0].tabs).includes("derniers mots"));
  check("fermeture en plein conflit : le fichier n'est pas écrasé", first(d.file.tabs).includes("Texte de Word"));
  await page.evaluate(() => ((window.__disk.asked = []), window.__keep()));
  await page.reload();
  await page.waitForTimeout(1200);
  check("lancement suivant : un message le dit", (await disk()).asked.some((m) => m.includes("Historique des versions")));
  await context.close();
}

async function samePlace() {
  const { context, page } = await start();
  await page.click('#tab-tree >> text="Deux"');
  await page.waitForTimeout(300);
  await page.click('.ProseMirror p:has-text("Paragraphe 5 du")');
  await page.$eval("#desk", (d) => (d.scrollTop = 1500));
  await page.waitForTimeout(900);
  const visible = () =>
    page.evaluate(() => {
      const top = document.querySelector("#desk").getBoundingClientRect().top;
      return [...document.querySelectorAll(".ProseMirror p")].findIndex((p) => p.getBoundingClientRect().bottom > top + 8);
    });
  const before = await visible();
  await page.reload();
  await page.waitForTimeout(2000);
  const after = await visible();
  check("relancer : même onglet", (await page.textContent(".ProseMirror")).includes("deuxième onglet"));
  check("relancer : même endroit à l'écran", before > 5 && Math.abs(before - after) <= 1, `(${before} → ${after})`);
  await page.keyboard.type("ICI");
  check("relancer : même curseur", /ICI/.test(await page.textContent('.ProseMirror p:has-text("aragraphe 5 du")')));
  await context.close();
}

async function missingAndAbout() {
  const { context, page, disk } = await start(() => (window.__disk.missing = "/tmp/Roman.docx"));
  await page.waitForTimeout(300);
  check("dernier fichier introuvable : un message le dit", (await disk()).asked.some((m) => m.includes("Roman.docx")));
  await page.evaluate(() => window.__emit("menu-about"));
  await page.waitForTimeout(200);
  check("À propos : version affichée", (await page.textContent("#about-version")).includes("1.2.3"));
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/a-propos.png` });
  await page.click("#about-licences");
  await page.waitForTimeout(400);
  check("À propos : les licences s'ouvrent dans le guide", (await page.textContent(".ProseMirror")).includes("Texte des licences"));
  await context.close();

  const s = await start();
  await s.page.click('[data-action="spellcheck"]');
  await s.page.reload();
  await s.page.waitForTimeout(800);
  check("correcteur du système : le choix est retenu", (await s.page.getAttribute(".ProseMirror", "spellcheck")) === "false");
  await s.context.close();
}

async function menus() {
  const { context, page, type } = await start();
  const clip = (value) => page.evaluate((v) => (window.__disk.clipboard = v), value);
  const html = () => page.$eval(".ProseMirror", (e) => e.innerHTML);
  const menu = async (name, item) => {
    await page.click(`#menubar >> text="${name}"`);
    if (item) await page.click(`.menu.popup > .menu-item:has(.label:text-is("${item}"))`);
    await page.waitForTimeout(150);
  };
  await type(" ");
  await clip({ texte: "gras", html: "<b>gras</b>" });
  await menu("Édition", "Coller");
  check("Coller garde la mise en forme", /<strong>gras<\/strong>/.test(await html()));
  await clip({ texte: "simple", html: "<b>simple</b>" });
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+Shift+V");
  await page.waitForTimeout(200);
  check("Coller sans mise en forme", (await html()).includes("simple") && !/<strong>[^<]*simple/.test(await html()));
  await page.keyboard.press("Shift+Home");
  await menu("Édition", "Couper");
  check("Couper enlève la sélection", !(await html()).includes("simple"));
  await clip({ texte: null, html: null });
  await menu("Édition", "Coller");
  await page.waitForTimeout(300);
  check("Coller une image", (await html()).includes("data:image/png"));

  const zoom = () => page.$eval("#zoom", (z) => z.value);
  await page.keyboard.press("Control+=");
  check("Ctrl et + agrandit", (await zoom()) === "1.25");
  await page.keyboard.press("Control+-");
  await page.keyboard.press("Control+-");
  check("Ctrl et - réduit", (await zoom()) === "0.9");
  await page.keyboard.press("Control+0");
  check("Ctrl et 0 revient à 100 %", (await zoom()) === "1");

  await page.keyboard.press("Control+/");
  const list = await page.textContent("#shortcuts-list");
  check("Raccourcis : la liste vient des menus", ["Gras", "Ctrl+B", "Coller sans mise en forme", "Ctrl+Maj+V", "Titres 1 à 5"].every((s) => list.includes(s)), list.slice(0, 200));
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/raccourcis.png` });
  await page.keyboard.press("Escape");
  await page.waitForTimeout(100);
  await page.keyboard.type("SUITE");
  check("Raccourcis fermés : on peut continuer à écrire", (await page.textContent(".ProseMirror")).includes("SUITE"));

  await menu("Fichier");
  await page.hover('.menu.popup .menu-item:has(.label:text-is("Fichiers récents"))');
  const recent = page.locator('.has-sub:has(> .menu-item .label:text-is("Fichiers récents")) .submenu');
  check("Fichiers récents : le dossier est affiché", (await recent.textContent()).includes("~/Documents/Roman"));
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/recents.png` });
  await recent.locator('text="Vider la liste"').click();
  await page.waitForTimeout(150);
  await menu("Fichier");
  check("Fichiers récents : la liste se vide", (await page.textContent(".menu.popup")).includes("Aucun fichier récent"));
  await context.close();
}

async function renameSettingsChars() {
  const { context, page, type } = await start();
  const menu = async (name, item) => {
    await page.click(`#menubar >> text="${name}"`);
    await page.click(`.menu.popup > .menu-item:has(.label:text-is("${item}"))`);
    await page.waitForTimeout(150);
  };
  const disk = () => page.evaluate(() => window.__disk);
  const capture = (name) => process.env.CAPTURES && page.screenshot({ path: `${process.env.CAPTURES}/${name}.png` });
  const name = () => page.textContent("#file-name");
  const rename = async (to) => {
    await page.fill("#text-input", to);
    await page.keyboard.press("Enter");
    await page.waitForTimeout(300);
  };
  await type("a");
  await menu("Fichier", "Renommer…");
  check("Renommer : le nom actuel, sans l'extension", (await page.inputValue("#text-input")) === "doc" && (await page.textContent("#text-label")).includes(".docx"));
  await rename("Roman");
  check("Renommer : le nouveau nom s'affiche", (await name()) === "Roman.docx", await name());
  check("Renommer : tout était enregistré avant", (await disk()).writes === 1, String((await disk()).writes));
  await page.click("#file-name");
  await rename("pris");
  check("Renommer : nom déjà pris, rien ne change", (await name()) === "Roman.docx" && (await disk()).asked.some((m) => m.includes("existe déjà")));
  await page.keyboard.type("SUITE");
  check("Renommer : on peut continuer à écrire", (await page.textContent(".ProseMirror")).includes("SUITE"));
  await menu("Fichier", "Montrer dans le gestionnaire de fichiers");
  check("Montrer le fichier : le bon chemin", (await disk()).shown === "/tmp/Roman.docx");

  await menu("Fichier", "Réglages…");
  const setting = (label) => page.locator(`.setting:has(.setting-text:text("${label}"))`);
  check("Réglages : les guillemets sont allumés", await setting("Guillemets et tirets automatiques").locator("input").isChecked());
  await capture("reglages");
  await setting("Guillemets et tirets automatiques").locator("input").uncheck();
  check("Réglages : un réglage lié se grise", await setting("Style des guillemets").locator("select").isDisabled());
  await setting("Thème").locator("select").selectOption("dark");
  check("Réglages : le thème change tout de suite", (await page.getAttribute("html", "data-theme")) === "dark");
  await capture("reglages-sombre");
  await setting("Thème").locator("select").selectOption("light");
  await setting("Votre nom").locator("input").fill("Léa");
  await page.keyboard.press("Enter");
  check("Réglages : le nom est gardé, la fenêtre reste ouverte", (await page.evaluate(() => localStorage.getItem("tm.author"))) === "Léa" && (await page.isVisible("#settings-dialog")));
  await setting("Dossier d'enregistrement").locator("button").click();
  await page.click('#folder-dialog button[value="ok"]');
  check("Réglages : retour après une autre fenêtre", await page.isVisible("#settings-dialog"));
  await page.click('#settings-dialog button[value="ok"]');
  await page.waitForTimeout(150);
  await page.keyboard.type(`"`);
  check("Réglages : le choix s'applique au texte", (await page.textContent(".ProseMirror")).includes(`SUITE"`), await page.textContent(".ProseMirror"));

  await menu("Insertion", "Caractères spéciaux…");
  await page.click('#chars-list button:text-is("É")');
  await page.click('#chars-list button:text-is("→")');
  await capture("caracteres");
  await page.click('#chars-dialog button[value="ok"]');
  await page.waitForTimeout(150);
  await page.keyboard.type("FIN");
  check("Caractères spéciaux : insérés au curseur", (await page.textContent(".ProseMirror")).includes(`SUITE"É→FIN`), await page.textContent(".ProseMirror"));
  await menu("Insertion", "Caractères spéciaux…");
  check("Caractères spéciaux : les derniers utilisés", (await page.textContent("#chars-list section:first-child .chars-grid")) === "→É");
  await context.close();
}

async function tableAndReport() {
  const { context, page, type } = await start();
  const capture = (name) => process.env.CAPTURES && page.screenshot({ path: `${process.env.CAPTURES}/${name}.png` });
  const size = () => page.$$eval(".ProseMirror table", (l) => l.map((t) => [t.rows.length, t.rows[0].cells.length, t.querySelectorAll("th").length].join()));
  await type("a");
  await page.click(`#menubar >> text="Insertion"`);
  await page.hover('.menu.popup .menu-item:has(.label:text-is("Tableau"))');
  // 4 colonnes, 2 lignes.
  await page.hover(".table-grid > div:nth-child(14)");
  check("Tableau : la taille s'affiche", (await page.textContent(".table-grid-label")) === "4 × 2");
  await capture("tableau");
  await page.click(".table-grid > div:nth-child(14)");
  await page.waitForTimeout(150);
  check("Tableau : la grille insère la bonne taille", (await size()).join() === "2,4,4", (await size()).join());
  await page.keyboard.press("Control+End");
  await page.click(`#menubar >> text="Insertion"`);
  await page.hover('.menu.popup .menu-item:has(.label:text-is("Tableau"))');
  await page.click('text="Autre taille…"');
  await page.fill('#table-dialog [name="cols"]', "2");
  await page.fill('#table-dialog [name="rows"]', "12");
  await page.uncheck('#table-dialog [name="header"]');
  await page.click('#table-dialog button[value="ok"]');
  await page.waitForTimeout(200);
  check("Tableau : taille exacte, sans en-tête", (await size()).includes("12,2,0"), JSON.stringify(await size()));
  await page.keyboard.type("CASE");
  check("Tableau : on écrit dans la première case", await page.$$eval(".ProseMirror table", (l) => l.at(-1).rows[0].cells[0].textContent === "CASE"));

  await page.$eval('.toolbar [data-action="table"], .toolbar-more-panel [data-action="table"]', (b) => b.click());
  check("Tableau : la grille s'ouvre aussi depuis la barre d'outils", await page.isVisible(".menu.popup > .table-grid-box"));
  await page.keyboard.press("Escape");

  await page.click(`#menubar >> text="Aide"`);
  await page.click('.menu.popup > .menu-item:has(.label:text-is("Signaler un problème…"))');
  await page.waitForSelector("#report-dialog[open]");
  await page.click("#report-open");
  const link = () => page.evaluate(() => window.__disk.link);
  check("Signaler : rien sans description", !(await link()));
  await page.fill("#report-text", "Le zoom saute\nQuand je clique & que j'écris");
  await capture("signaler");
  await page.click("#report-open");
  await page.waitForTimeout(150);
  const url = new URL((await link()) ?? "about:blank");
  const body = url.searchParams.get("body") ?? "";
  check("Signaler : page GitHub remplie", url.pathname === "/cosmicsoap/text-machine/issues/new" && url.searchParams.get("title") === "Le zoom saute" && body.includes("clique & que") && body.includes("1.2.3") && body.includes("macOS 26.1"), url.href);
  check("Signaler : ni nom ni texte du document", !/doc\.docx|Texte du disque|CASE/.test(body));
  check("Signaler : la fenêtre se ferme", !(await page.isVisible("#report-dialog")));
  await context.close();
}

/** Application fabriquée avec une adresse de site et une signature. */
async function site() {
  process.env.VITE_SITE_ADRESSE = "https://exemple.test/";
  process.env.VITE_SITE_SIGNATURE = "Éditeur d'essai";
  const other = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), server: { port: 1433 }, cacheDir: "node_modules/.vite-site", logLevel: "error" });
  await other.listen();
  try {
    const { context, page } = await start(() => {
      navigator.clipboard.writeText = async (text) => void (window.__copied = text);
    }, "http://localhost:1433/");
    const link = () => page.evaluate(() => window.__disk.link);
    await page.click(`#menubar >> text="Aide"`);
    await page.click('.menu.popup > .menu-item:has(.label:text-is("À propos de Typing Machine"))');
    check("Site : signature dans À propos", (await page.textContent("#about-signature")) === "Créé par Éditeur d'essai");
    await page.click("#about-project");
    check("Site : page du projet", (await link()) === "https://exemple.test", await link());
    await page.keyboard.press("Escape");

    await page.click(`#menubar >> text="Aide"`);
    await page.click('.menu.popup > .menu-item:has(.label:text-is("Signaler un problème…"))');
    await page.waitForSelector("#report-dialog[open]");
    check("Site : la fenêtre ne parle plus de GitHub", !/github/i.test(await page.textContent("#report-dialog")));
    await page.fill("#report-text", "Le zoom saute\nQuand je clique & que j'écris #1");
    await page.click("#report-open");
    await page.waitForTimeout(150);
    check("Site : page de contact ouverte", (await link()) === "https://exemple.test/#contact", await link());
    const copied = await page.evaluate(() => window.__copied ?? "");
    check("Site : texte copié", copied.includes("clique & que j'écris #1") && copied.includes("1.2.3"), copied);
    check("Site : la fenêtre dit de coller", (await page.textContent("#report-status")).startsWith("Texte copié"));
    await context.close();
  } finally {
    await other.close();
  }
}

async function templates() {
  const { context, page, type } = await start();
  const capture = (name) => process.env.CAPTURES && page.screenshot({ path: `${process.env.CAPTURES}/${name}.png` });
  const menu = async (label) => {
    await page.click(`#menubar >> text="Fichier"`);
    await page.click(`.menu.popup > .menu-item:has(.label:text-is("${label}"))`);
  };
  const card = (name) => page.click(`.template-card:has(strong:text-is("${name}"))`);
  const settle = () => page.waitForTimeout(250);
  const name = () => page.textContent("#file-name");
  const writes = () => page.evaluate(() => window.__disk.writes);

  await menu("Nouveau à partir d'un modèle…");
  await page.waitForSelector("#templates-dialog[open]");
  check("Modèles : pas encore de modèle à soi", await page.isVisible("#templates-empty"));
  await capture("modeles");
  await card("Lettre");
  await settle();
  check("Modèles : la lettre est un document sans nom", (await name()) === "Sans titre");
  check("Modèles : contenu de la lettre", /Prénom Nom[^]*Madame, Monsieur,/.test(await page.textContent(".ProseMirror")));
  await capture("lettre");
  const before = await writes();

  // Chaque modèle s'affiche en entier (un contenu invalide donnerait une page
  // vide).
  for (const [model, expected] of [["CV", "Diplôme, école"], ["Compte rendu de réunion", "Prochaine réunion"], ["Rapport", "Conclusion"], ["Roman", "Chapitre 1"]]) {
    await menu("Nouveau à partir d'un modèle…");
    await card(model);
    await settle();
    check(`Modèles : ${model}`, (await page.textContent(".ProseMirror")).includes(expected), await page.textContent(".ProseMirror"));
    if (model === "Rapport") {
      await page.waitForTimeout(1500);
      const pages = await page.$$eval(".ProseMirror [class*=toc] *", (l) => l.filter((e) => !e.children.length && /^\d+$/.test(e.textContent)).map((e) => e.textContent));
      check("Modèles : la table des matières renvoie à la page 2", pages.length === 4 && pages.every((n) => n === "2"), pages.join());
    }
    await capture(model);
  }
  await page.keyboard.type("Il était une fois");
  check("Modèles : on écrit sous le titre du chapitre", (await page.textContent(".ProseMirror p")) === "Il était une fois");
  const panel = await page.evaluate(() => document.body.innerText);
  check("Modèles : le roman a ses onglets", ["Chapitre 3", "Personnages", "Idées"].every((s) => panel.includes(s)));
  await page.click('text="Idées"');
  await settle();
  check("Modèles : le tableau d'idées est un Post-it", (await page.textContent(".ProseMirror")).includes("Une idée pour la suite"));

  for (const answer of ["un nouveau", "le même nom"]) {
    await menu("Enregistrer comme modèle…");
    await page.fill("#text-dialog input", "Mon modèle");
    await page.click("#text-ok");
    await settle();
    const asked = await page.evaluate(() => window.__disk.asked.at(-1) ?? "");
    check(`Modèles : enregistrer sous ${answer}`, answer === "un nouveau" ? !asked.includes("Mon modèle") : asked.includes("existe déjà"), asked);
  }
  check("Modèles : pas remplacé sans accord", (await page.evaluate(() => window.__disk.templates.length)) === 1);
  await menu("Nouveau à partir d'un modèle…");
  await card("Mon modèle");
  await settle();
  check("Modèles : le sien s'ouvre en copie sans nom", (await name()) === "Sans titre" && (await page.textContent(".ProseMirror")).includes("Texte du disque"));
  await type("x");
  await page.waitForTimeout(1800);
  check("Modèles : le fichier du modèle n'est jamais réécrit", (await writes()) === before);
  await context.close();
}

try {
  // Tests indépendants, chacun dans sa page : exécution en parallèle.
  await Promise.all([conflictKeep(), conflictReload(), conflictClose(), samePlace(), missingAndAbout(), menus(), renameSettingsChars(), tableAndReport(), templates()]);
  // À part : change l'environnement lu par Vite.
  await site();
} finally {
  await browser.close();
  await server.close();
}
if (failures) {
  console.log(`\n${failures} échec(s).`);
  process.exit(1);
}
console.log("\nTout va bien.");
