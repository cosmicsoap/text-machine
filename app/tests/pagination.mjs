// Test du mode page : aucune ligne de texte ne doit se trouver à cheval sur
// deux pages (ni dans la marge du bas, ni dans l'espace gris entre deux
// feuilles), même après avoir fait défiler loin dans le document et tapé du
// texte (le bug de décembre 2026 sous Windows). Pendant la frappe, les pages
// sont refaites en deux temps (l'écran tout de suite, le reste à la pause) :
// le résultat doit être le même qu'un calcul complet.
//
// Lancer : npm run test:pages (dans le dossier app).

import { createServer } from "vite";
import { chromium } from "playwright";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const server = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), server: { port: 1430 }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
let failures = 0;

// Lignes de texte qui sortent de la zone d'écriture de leur feuille
// (exécuté dans la page).
function checkPage() {
  const margin = (25.4 * 96) / 25.4; // marges par défaut : 25,4 mm
  const sheets = [...document.querySelectorAll("#sheets .sheet")].map((s) => s.getBoundingClientRect());
  const bad = [];
  const walker = document.createTreeWalker(document.querySelector(".ProseMirror"), NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (!n.textContent.trim()) continue;
    const range = document.createRange();
    range.selectNodeContents(n);
    for (const r of range.getClientRects()) {
      if (r.height === 0) continue;
      const ok = sheets.some((s) => r.top >= s.top + margin - 2 && r.bottom <= s.bottom - margin + 2);
      if (!ok) bad.push(n.textContent.slice(0, 40));
    }
  }
  return { pages: sheets.length, bad };
}

try {
  const page = await browser.newPage({ viewport: { width: 1100, height: 830 } });
  page.on("pageerror", (e) => console.log("Erreur de la page :", e.message));
  await page.addInitScript({ path: `${here}tauri-mock.js` });
  await page.goto("http://localhost:1430/");
  await page.waitForSelector(".ProseMirror .page-spacer", { state: "attached", timeout: 20000 });
  await page.waitForTimeout(1500);

  const check = () => page.evaluate(checkPage);

  const desk = await page.$("#desk");
  const total = await desk.evaluate((d) => d.scrollHeight - d.clientHeight);
  for (const ratio of [0, 0.3, 0.6, 0.95]) {
    await desk.evaluate((d, y) => (d.scrollTop = y), Math.round(total * ratio));
    await page.waitForTimeout(200);
    // Taper puis effacer une lettre, au milieu de l'écran : les pages sont
    // recalculées alors qu'on a défilé.
    await page.mouse.click(620, 450);
    await page.keyboard.type("x");
    await page.keyboard.press("Backspace");
    await page.waitForTimeout(500);
    const { pages, bad } = await check();
    const where = `défilé à ${Math.round(ratio * 100)} %`;
    if (pages < 5) {
      failures++;
      console.log(`ÉCHEC (${where}) : seulement ${pages} page(s), le document devrait en faire bien plus.`);
    } else if (bad.length) {
      failures++;
      console.log(`ÉCHEC (${where}) : ${bad.length} ligne(s) à cheval sur deux pages, par exemple « ${bad[0]}… »`);
    } else {
      console.log(`OK (${where}) : ${pages} pages, aucune ligne à cheval.`);
    }
  }

  // Pendant la frappe, seules les pages autour du texte modifié et celles à
  // l'écran sont refaites tout de suite ; le reste attend une pause. Juste
  // après la frappe, ce qui est à l'écran doit déjà être juste, et après la
  // pause, les pages doivent être exactement celles d'un calcul complet.
  const spacers = () =>
    page.evaluate(() => {
      const root = document.querySelector(".ProseMirror");
      return [...root.querySelectorAll(".page-spacer")].map((el) => {
        const range = document.createRange();
        range.setStart(root, 0);
        range.setEndBefore(el);
        const height = el.style.marginBottom || el.style.height || el.firstElementChild?.style.height || "";
        return `${range.toString().length}:${el.tagName}:${height.replace(/ \+ var\(--page-gap\)\)$/, "")}`;
      });
    });
  const visible = () =>
    page.evaluate(() => {
      const margin = (25.4 * 96) / 25.4;
      const sheets = [...document.querySelectorAll("#sheets .sheet")].map((s) => s.getBoundingClientRect());
      const bad = [];
      const walker = document.createTreeWalker(document.querySelector(".ProseMirror"), NodeFilter.SHOW_TEXT);
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        if (!n.textContent.trim()) continue;
        const range = document.createRange();
        range.selectNodeContents(n);
        for (const r of range.getClientRects()) {
          if (r.height === 0 || r.bottom < 0 || r.top > innerHeight) continue;
          const ok = sheets.some((s) => r.top >= s.top + margin - 2 && r.bottom <= s.bottom - margin + 2);
          if (!ok) bad.push(n.textContent.slice(0, 40));
        }
      }
      return bad;
    });
  // Après une pause dans la frappe : mêmes coupures qu'un calcul complet
  // (lancé ici comme après un changement de zoom), et rien à cheval.
  async function compareWithFull(when) {
    await page.waitForTimeout(1200);
    const deferred = await spacers();
    const { bad } = await check();
    await page.evaluate(() => document.querySelector("#zoom").dispatchEvent(new Event("change")));
    await page.waitForTimeout(800);
    const full = await spacers();
    // Même endroit, même sorte, et même hauteur à moins d'un pixel près
    // (les mesures du texte varient de quelques dixièmes de pixel selon sa
    // position exacte à l'écran).
    const differs = (a, b) => {
      const [pa, ta, ha] = a.split(":");
      const [pb, tb, hb] = b.split(":");
      return pa !== pb || ta !== tb || Math.abs(parseFloat(ha.slice(5)) - parseFloat(hb.slice(5))) > 1;
    };
    if (deferred.length !== full.length || deferred.some((s, i) => differs(s, full[i]))) {
      failures++;
      const i = deferred.findIndex((s, k) => !full[k] || differs(s, full[k]));
      console.log(`ÉCHEC (${when}) : les pages diffèrent d'un calcul complet (coupure ${i + 1} : ${deferred[i]} au lieu de ${full[i]}).`);
    } else if (bad.length) {
      failures++;
      console.log(`ÉCHEC (${when}) : ${bad.length} ligne(s) à cheval, par exemple « ${bad[0]}… »`);
    } else {
      console.log(`OK (${when}, après la pause) : mêmes ${full.length} coupures qu'un calcul complet, rien à cheval.`);
    }
    await page.mouse.click(620, 400);
  }

  await desk.evaluate((d, y) => (d.scrollTop = y), Math.round(total * 0.3));
  await page.waitForTimeout(300);
  await page.mouse.click(620, 400);
  // Une lettre : seules quelques pages sont remesurées, pas tout le document.
  const letter = await page.evaluate(async () => {
    let n = 0;
    const original = Element.prototype.getBoundingClientRect;
    Element.prototype.getBoundingClientRect = function () {
      n++;
      return original.call(this);
    };
    document.execCommand("insertText", false, "x");
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    Element.prototype.getBoundingClientRect = original;
    return n;
  });
  const blockCount = await page.evaluate(() => document.querySelectorAll(".ProseMirror li, .ProseMirror p, .ProseMirror h2").length);
  if (letter > blockCount / 2) {
    failures++;
    console.log(`ÉCHEC : une lettre tapée a remesuré ${letter} éléments (${blockCount} blocs), tout le document est recalculé.`);
  } else {
    console.log(`OK : une lettre tapée ne remesure que ${letter} éléments (sur ${blockCount} blocs).`);
  }
  await compareWithFull("après une lettre");
  // Un long passage (plusieurs lignes) : tout le bas du document bouge.
  await page.keyboard.type(" Une phrase ajoutée pour pousser les lignes suivantes. ".repeat(4), { delay: 0 });
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const now = await visible();
  if (now.length) {
    failures++;
    console.log(`ÉCHEC (juste après la frappe) : ${now.length} ligne(s) à l'écran à cheval sur deux pages, par exemple « ${now[0]}… »`);
  } else {
    console.log("OK (juste après la frappe) : rien à cheval à l'écran.");
  }
  await compareWithFull("après un long passage");

  // Déplacer seulement le curseur ne doit pas remesurer tout le document
  // (c'est ce qui rendait les flèches lentes sur un long texte).
  await page.mouse.click(620, 450);
  await page.waitForTimeout(500);
  const measures = await page.evaluate(async () => {
    let n = 0;
    const original = Element.prototype.getBoundingClientRect;
    Element.prototype.getBoundingClientRect = function () {
      n++;
      return original.call(this);
    };
    const view = document.querySelector(".ProseMirror");
    for (let i = 0; i < 10; i++) {
      view.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    }
    Element.prototype.getBoundingClientRect = original;
    return n;
  });
  const blocks = await page.evaluate(() => document.querySelector(".ProseMirror").childElementCount);
  if (measures > blocks) {
    failures++;
    console.log(`ÉCHEC : 10 flèches ont lancé ${measures} mesures, les pages sont recalculées pour rien.`);
  } else {
    console.log(`OK : déplacer le curseur ne recalcule pas les pages (${measures} mesures).`);
  }

  // Un long document (plus de 100 pages) : les feuilles et le texte ne
  // doivent pas se décaler peu à peu (arrondis répétés de page en page).
  const long = await browser.newPage({ viewport: { width: 1100, height: 830 } });
  await long.addInitScript("window.__TM_JOURS = 200");
  await long.addInitScript({ path: `${here}tauri-mock.js` });
  await long.goto("http://localhost:1430/");
  await long.waitForSelector(".ProseMirror .page-spacer", { state: "attached", timeout: 30000 });
  await long.waitForTimeout(2500);
  const { pages: longPages, bad: longBad } = await long.evaluate(checkPage);
  if (longPages < 100 || longBad.length) {
    failures++;
    console.log(`ÉCHEC (long document, ${longPages} pages) : ${longBad.length} ligne(s) à cheval, par exemple « ${longBad[0]}… »`);
  } else {
    console.log(`OK (long document) : ${longPages} pages, aucune ligne à cheval.`);
  }
} finally {
  await browser.close();
  await server.close();
}
process.exit(failures ? 1 : 0);
