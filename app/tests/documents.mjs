// Test des documents ouverts en même temps (les onglets du haut) : chacun
// garde son texte, son historique d'annulation et son fichier ; un même
// fichier n'est jamais ouvert deux fois ; rien ne se perd en changeant
// d'onglet, en fermant ou en relançant.
//
// Tauri est remplacé par un faux « disque » en mémoire (window.__disk).
//
// Lancer : npm run test:documents (dans le dossier app).

import { createServer } from "vite";
import { chromium } from "playwright";
import { fileURLToPath } from "node:url";

const server = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), server: { port: 1435 }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
let failures = 0;
const check = (name, ok, detail = "") => {
  if (!ok) failures++;
  console.log(`${ok ? "ok    " : "ÉCHEC "} ${name}${ok ? "" : ` ${detail}`}`);
};

/** Le faux Tauri (exécuté dans la page, avant l'application). */
function fakeTauri() {
  const listeners = {};
  const callbacks = {};
  let next = 0;
  const doc = (s) => ({ tabs: [{ id: "a", title: "Un", document: { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: s }] }] } }], page: {} });
  const disk = (window.__disk = JSON.parse(sessionStorage.getItem("disk") ?? "null") ?? {
    files: { "/d/A.docx": doc("Texte A"), "/d/B.docx": doc("Texte B"), "/d/C.docx": doc("Texte C"), "/e/A.docx": doc("Autre A") },
    drafts: {},
    session: { recent: [], lastFile: "/d/A.docx", defaultStyles: null },
    // Même fichier, écrit autrement.
    aliases: { "/D/a.docx": "/d/A.docx" },
    changed: [],
    opened: [],
    asked: [],
    versions: [],
    delay: 0,
    readOnly: [],
    answer: null,
    saveAs: null,
  });
  window.__keep = () => sessionStorage.setItem("disk", JSON.stringify(disk));
  window.__emit = (event, payload = null) => listeners[event]?.forEach((id) => callbacks[id]({ event, payload }));
  window.alert = (m) => disk.asked.push(String(m));
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: (f) => ((callbacks[++next] = f), next),
    unregisterCallback() {},
    convertFileSrc: (s) => s,
    async invoke(cmd, args) {
      const real = (p) => disk.aliases[p] ?? p;
      switch (cmd) {
        case "plugin:app|version": return "1.2.3";
        case "plugin:event|listen": (listeners[args.event] ??= []).push(args.handler); return 1;
        case "plugin:dialog|message": disk.asked.push(args.message); return disk.answer ?? "Cancel";
        case "plugin:dialog|save": return disk.saveAs;
        case "load_session": return structuredClone(disk.session);
        case "save_open_docs": disk.session.windows = { main: structuredClone(args.open) }; return null;
        case "same_file": { const i = args.others.findIndex((o) => real(o) === real(args.path)); return i < 0 ? null : i; }
        case "open_document":
          if (!disk.files[args.path]) throw `Fichier introuvable : ${args.path}`;
          disk.reads = [...(disk.reads ?? []), args.path];
          return structuredClone(disk.files[args.path]);
        case "save_document": {
          const file = structuredClone(args.file);
          await new Promise((r) => setTimeout(r, disk.delay));
          if (disk.readOnly.includes(args.path)) throw "Disque débranché";
          if (disk.changed.includes(args.path) && !args.force) throw "TM_FICHIER_MODIFIE_AILLEURS";
          disk.files[args.path] = file;
          return null;
        }
        case "save_draft": disk.drafts[args.id] = structuredClone(args.file); return null;
        case "load_draft": return structuredClone(disk.drafts[args.id] ?? null);
        case "delete_draft": delete disk.drafts[args.id]; return null;
        case "save_version": disk.versions.push(args); return { id: "v", name: args.name, date: args.date };
        case "file_changed": return disk.changed.includes(args.path);
        case "take_opened_files": return disk.opened.splice(0);
        case "open_guide": return doc("Le guide");
        case "close_now": disk.closed = args; return null;
        // Les autres fenêtres : le test regarde ce qui leur est envoyé.
        case "autres_fenetres": return disk.elsewhere ? 1 : 0;
        case "ouvert_ailleurs": return (disk.elsewhere ?? []).includes(args.path);
        case "ouvrir_a_cote":
          disk.beside = { doc: args.doc, noted: structuredClone(disk.session.windows.main.docs) };
          disk.elsewhere = [args.doc.path];
          return null;
        case "list_system_fonts": case "list_imported_fonts": case "list_versions": return [];
        case "paths_exist": return args.paths.map((p) => !!disk.files[p]);
        case "text_stats": return { words: 0, characters: 0, charactersNoSpaces: 0 };
        case "correcteur_etat": case "dictee_etat": return { installe: false };
        default: return null;
      }
    },
  };
  localStorage.setItem("tm.guideVersion", "1.2.3");
  localStorage.setItem("tm.lang", "fr");
}

async function start(prepare) {
  const context = await browser.newContext({ viewport: { width: 1100, height: 800 }, locale: "fr-FR", deviceScaleFactor: process.env.CAPTURES ? 2 : 1 });
  const page = await context.newPage();
  page.on("pageerror", (e) => check("pas d'erreur dans la page", false, e.message));
  await page.addInitScript(fakeTauri);
  if (prepare) await page.addInitScript(prepare);
  await page.goto("http://localhost:1435/");
  await page.waitForSelector(".ProseMirror p");
  await page.waitForTimeout(500);
  const wait = (ms = 250) => page.waitForTimeout(ms);
  return {
    context,
    page,
    wait,
    disk: () => page.evaluate(() => window.__disk),
    set: (values) => page.evaluate((v) => void Object.assign(window.__disk, v), values),
    text: () => page.textContent(".ProseMirror"),
    names: () => page.$$eval(".doc-tab-name", (l) => l.map((e) => e.textContent)),
    active: () => page.textContent(".doc-tab.active .doc-tab-name"),
    show: async (name) => { await page.click(`.doc-tab:has(.doc-tab-name:text-is("${name}"))`); await wait(); },
    close: async (name) => { await page.click(`.doc-tab:has(.doc-tab-name:text-is("${name}")) .doc-tab-close`); await wait(); },
    openFiles: async (...paths) => {
      await page.evaluate((p) => { window.__disk.opened = p; window.__emit("open-files"); }, paths);
      await wait(400);
    },
    type: async (s) => { await page.click(".ProseMirror p"); await page.keyboard.press("End"); await page.keyboard.type(s); },
    capture: (name) => process.env.CAPTURES && page.screenshot({ path: `${process.env.CAPTURES}/${name}.png` }),
  };
}
const content = (file) => JSON.stringify(file?.tabs[0].document);

async function switching() {
  const s = await start();
  const { page, disk, names, active, show, openFiles, type, text, wait } = s;
  check("au départ : un onglet, le dernier fichier", (await names()).join() === "A.docx" && (await text()) === "Texte A");
  await openFiles("/d/B.docx", "/d/C.docx");
  check("deux fichiers ouverts : deux onglets de plus", (await names()).join() === "A.docx,B.docx,C.docx" && (await active()) === "C.docx");
  await s.capture("onglets");
  await show("A.docx");
  await type(" modifié");
  await show("B.docx"); // tout de suite, sans attendre l'enregistrement automatique
  let d = await disk();
  check("changer d'onglet enregistre le document quitté", content(d.files["/d/A.docx"]).includes("Texte A modifié"));
  check("changer d'onglet : le bon texte s'affiche", (await text()) === "Texte B");
  await type(" aussi");
  await wait(1900);
  d = await disk();
  check("chaque document s'enregistre dans son fichier", content(d.files["/d/B.docx"]).includes("Texte B aussi") && content(d.files["/d/A.docx"]).includes("Texte A modifié"));
  await show("A.docx");
  await page.keyboard.press("Control+z");
  check("annuler marche encore après un aller-retour", (await text()) === "Texte A", await text());
  await page.keyboard.press("Control+Tab");
  await wait();
  check("Ctrl+Tab : document suivant", (await active()) === "B.docx");
  check("Ctrl+Tab : l'annulation d'à côté est enregistrée", !content((await disk()).files["/d/A.docx"]).includes("modifié"));
  await page.keyboard.type("Z");
  check("Ctrl+Tab : on peut écrire tout de suite", (await text()).includes("Z"));

  // Une écriture lente : on change d'onglet et on tape pendant ce temps.
  await s.set({ delay: 300 });
  await show("A.docx");
  await wait(500);
  await type(" lent");
  await page.keyboard.press("Control+s");
  await show("C.docx");
  await wait(1200);
  await type(" vite");
  await wait(2300);
  d = await disk();
  check("écriture lente : aucun mélange", content(d.files["/d/A.docx"]).includes("Texte A lent") && content(d.files["/d/C.docx"]).includes("Texte C vite"), content(d.files["/d/A.docx"]));
  await s.context.close();
}

async function sameFile() {
  const s = await start();
  await s.openFiles("/d/B.docx");
  await s.openFiles("/d/A.docx");
  check("fichier déjà ouvert : on montre son onglet", (await s.names()).join() === "A.docx,B.docx" && (await s.active()) === "A.docx");
  await s.show("B.docx");
  await s.openFiles("/D/a.docx");
  check("même fichier écrit autrement : pas de deuxième copie", (await s.names()).length === 2 && (await s.active()) === "A.docx");
  await s.openFiles("/e/A.docx");
  check("deux fichiers du même nom : le dossier est montré", (await s.names()).includes("A.docx — d") && (await s.names()).includes("A.docx — e"), (await s.names()).join());
  await s.set({ saveAs: "/d/B.docx" });
  await s.page.keyboard.press("Control+Shift+S");
  await s.wait();
  const d = await s.disk();
  check("Enregistrer sous le nom d'un document ouvert : refusé", d.asked.some((m) => m.includes("déjà ouvert")) && content(d.files["/d/B.docx"]).includes("Texte B"));
  await s.context.close();
}

async function untitled() {
  const s = await start();
  const { page, disk, names, active, show, type, wait, text } = s;
  await page.click("#doc-new");
  await wait();
  check("+ : un nouvel onglet vide", (await names()).join() === "A.docx,Sans titre" && (await text()) === "");
  await page.keyboard.type("Premier brouillon");
  await page.keyboard.press("Control+n");
  await wait();
  await page.keyboard.type("Second brouillon");
  await show("Sans titre");
  check("plusieurs documents sans titre, chacun son texte", (await names()).join() === "A.docx,Sans titre,Sans titre 2" && (await text()) === "Premier brouillon");
  let d = await disk();
  check("aucune question en changeant d'onglet", d.asked.length === 0);
  check("chacun son brouillon", Object.values(d.drafts).map(content).filter((c) => /Premier|Second/.test(c)).length === 2);

  // Relancer : tout revient.
  await page.evaluate(() => window.__keep());
  await page.reload();
  await wait(1000);
  check("relancer : tous les onglets reviennent", (await names()).join() === "A.docx,Sans titre,Sans titre 2" && (await text()) === "Premier brouillon", (await names()).join());
  await show("Sans titre 2");
  check("relancer : l'autre brouillon aussi", (await text()) === "Second brouillon");
  await show("A.docx");
  check("relancer : et le fichier", (await text()) === "Texte A");
  await page.keyboard.press("Control+Tab");
  await wait();

  // Fermer un document sans titre : on demande.
  await s.set({ answer: "Annuler" });
  await page.keyboard.press("Control+w");
  await wait();
  check("fermer sans titre, annuler : il reste", (await names()).length === 3 && (await disk()).asked.length === 1);
  await s.set({ answer: "Enregistrer…", saveAs: "/d/Neuf.docx" });
  await page.keyboard.press("Control+w");
  await wait(400);
  d = await disk();
  check("fermer sans titre, enregistrer : dans un fichier", content(d.files["/d/Neuf.docx"]).includes("Premier brouillon") && (await names()).length === 2, (await names()).join());
  await s.set({ answer: "Ne pas enregistrer" });
  await s.close("Sans titre");
  d = await disk();
  check("fermer sans titre, ne pas enregistrer : le brouillon s'en va", (await names()).join() === "A.docx" && Object.keys(d.drafts).length === 0, JSON.stringify(Object.keys(d.drafts)));
  await type(" fin");
  await page.keyboard.press("Control+w");
  await wait();
  d = await disk();
  check("fermer le dernier : page vide, tout est enregistré", (await names()).join() === "Sans titre" && (await text()) === "" && content(d.files["/d/A.docx"]).includes("Texte A fin"));
  await s.openFiles("/d/B.docx");
  check("ouvrir depuis une page vide : elle est remplacée", (await names()).join() === "B.docx");
  check("aucun fichier abîmé", (await active()) === "B.docx" && content((await disk()).files["/d/A.docx"]).includes("Texte A fin"));
  await s.context.close();
}

async function closing() {
  const s = await start();
  const { page, disk, names, active, show, close, type, wait, text } = s;
  await s.openFiles("/d/B.docx", "/d/C.docx");
  await show("A.docx");
  await page.keyboard.press("Control+w");
  await wait();
  check("fermer : on revient au document d'avant", (await names()).join() === "B.docx,C.docx" && (await active()) === "C.docx");
  await close("B.docx");
  check("fermer un onglet de côté : l'affiché ne bouge pas", (await names()).join() === "C.docx" && (await text()) === "Texte C");
  await page.click('#menubar >> text="Aide"');
  await page.click('.menu.popup > .menu-item:has(.label:text-is("Guide de Text Machine"))');
  await wait(400);
  check("le guide a son onglet", (await names()).join() === "C.docx,Guide de Text Machine" && (await text()) === "Le guide");
  await type(" essai");
  await show("C.docx");
  check("quitter le guide de l'œil : pas de bandeau", (await text()) === "Texte C" && !(await page.isVisible("#guide-bar")));
  await show("Guide de Text Machine");
  await page.click("#guide-close");
  await wait();
  check("fermer le guide : retour au document", (await names()).join() === "C.docx" && (await text()) === "Texte C");
  check("le guide n'est jamais enregistré", Object.values((await disk()).files).every((f) => !content(f).includes("guide")));

  // Glisser un onglet.
  await s.openFiles("/d/A.docx");
  await page.dragAndDrop('.doc-tab:has-text("A.docx")', '.doc-tab:has-text("C.docx")', { targetPosition: { x: 10, y: 15 } });
  await wait();
  check("glisser un onglet change l'ordre", (await names()).join() === "A.docx,C.docx", (await names()).join());
  check("l'ordre est retenu", (await disk()).session.windows.main.docs.map((d) => d.path).join() === "/d/A.docx,/d/C.docx");
  await s.context.close();
}

async function trouble() {
  const s = await start();
  const { page, disk, names, show, type, wait, text } = s;
  await s.openFiles("/d/B.docx");
  // Le disque de B ne répond plus.
  await s.set({ readOnly: ["/d/B.docx"] });
  await type(" précieux");
  await show("A.docx");
  check("enregistrement impossible : l'onglet le montre", await page.isVisible(".doc-tab.unsaved"));
  await show("B.docx");
  check("enregistrement impossible : le texte est toujours là", (await text()) === "Texte B précieux");
  await show("A.docx");
  await page.evaluate(() => window.__emit("before-close"));
  await wait(400);
  let d = await disk();
  check("quitter : le texte pas enregistré devient une version", d.closed && d.versions.some((v) => v.path === "/d/B.docx" && JSON.stringify(v.tabs).includes("précieux")));
  await s.set({ readOnly: [] });
  await show("B.docx");
  await wait(1900);
  check("le disque revient : le texte est enregistré", content((await disk()).files["/d/B.docx"]).includes("précieux"));

  // Modifié ailleurs pendant qu'on regarde un autre onglet.
  await show("A.docx");
  await s.set({ changed: ["/d/B.docx"] });
  await show("B.docx");
  check("modifié ailleurs : la question est posée en y revenant", await page.isVisible("#conflict-dialog"));
  await page.keyboard.press("Escape");
  await s.set({ changed: [] });
  await relaunch(s);

  // Un fichier disparu depuis la dernière fois.
  check("relancer après ces ennuis", (await names()).length === 2, (await names()).join());
  await show("B.docx");
  await page.evaluate(() => { delete window.__disk.files["/d/A.docx"]; window.__keep(); });
  await page.reload();
  await wait(900);
  await show("A.docx");
  d = await disk();
  check("onglet d'un fichier disparu : on le dit, et l'onglet s'en va", d.asked.some((m) => m.includes("/d/A.docx")) && (await names()).join() === "B.docx", (await names()).join());
  await s.context.close();
}

async function sideBySide() {
  const s = await start();
  const { page, disk, names, active, type, wait, text } = s;
  await s.openFiles("/d/B.docx", "/d/C.docx");
  await type(" en cours");
  await page.click("#doc-beside");
  await wait(100);
  check("à côté : le menu propose les autres documents", /A\.docx.*B\.docx.*Nouveau document/.test(await page.textContent(".menu.popup")) && !(await page.textContent(".menu.popup")).includes("C.docx"));
  await s.capture("menu-a-cote");
  await page.click('.menu.popup .menu-item:has(.label:text-is("B.docx"))');
  await wait(300);
  let d = await disk();
  check("à côté : le document passe dans l'autre fenêtre", d.beside.doc.path === "/d/B.docx" && (await names()).join() === "A.docx,C.docx" && (await active()) === "C.docx");
  check("à côté : il n'est jamais noté dans les deux", !d.beside.noted.some((x) => x.path === "/d/B.docx"));
  await s.openFiles("/d/B.docx");
  check("ouvert dans l'autre fenêtre : pas de deuxième copie", (await names()).join() === "A.docx,C.docx");
  await s.set({ saveAs: "/d/B.docx" });
  await page.keyboard.press("Control+Shift+S");
  await wait();
  check("Enregistrer sous un fichier de l'autre fenêtre : refusé", (await disk()).asked.some((m) => m.includes("déjà ouvert")));

  // Le document affiché, avec ce qu'on vient de taper.
  await type(" encore");
  await page.click('.doc-tab.active', { button: "right" });
  await wait(100);
  await page.click('.menu.popup .menu-item:has(.label:text-is("Mettre dans l\'autre fenêtre"))');
  await wait(400);
  d = await disk();
  check("déplacer le document affiché : enregistré avant", d.beside.doc.path === "/d/C.docx" && content(d.files["/d/C.docx"]).includes("encore") && (await active()) === "A.docx");

  // Un brouillon arrive de l'autre fenêtre.
  await page.evaluate(() => {
    window.__disk.drafts.zz = { tabs: [{ id: "a", title: "Un", document: { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "Venu d'à côté" }] }] } }], page: {} };
    window.__emit("adopt-document", { draft: "zz" });
  });
  await wait(400);
  check("un brouillon arrive de l'autre fenêtre", (await text()) === "Venu d'à côté" && (await names()).join() === "A.docx,Sans titre");
  await page.click("#doc-new");
  await wait();
  await page.evaluate(() => window.__emit("before-close"));
  await wait(300);
  d = await disk();
  check("fermer la fenêtre : les brouillons écrits sont confiés à l'autre", JSON.stringify(d.closed.docs) === '[{"draft":"zz"}]' && d.closed.vides.length === 1, JSON.stringify(d.closed));
  await s.context.close();
}

async function relaunch(s) {
  await s.page.evaluate(() => window.__keep());
  await s.page.reload();
  await s.wait(900);
}

await Promise.all([switching, sameFile, untitled, closing, trouble, sideBySide].map((test) => test()))
await browser.close();
await server.close();
console.log(failures ? `\n${failures} échec(s).` : "\nTout va bien.");
process.exit(failures ? 1 : 0);
