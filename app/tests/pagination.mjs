// Test du mode page : aucune ligne de texte ne doit se trouver à cheval sur
// deux pages (ni dans la marge du bas, ni dans l'espace gris entre deux
// feuilles), même après avoir fait défiler loin dans le document et tapé du
// texte (le bug de décembre 2026 sous Windows).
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
try {
  const page = await browser.newPage({ viewport: { width: 1100, height: 830 } });
  page.on("pageerror", (e) => console.log("Erreur de la page :", e.message));
  await page.addInitScript({ path: `${here}tauri-mock.js` });
  await page.goto("http://localhost:1430/");
  await page.waitForSelector(".ProseMirror .page-spacer", { state: "attached", timeout: 20000 });
  await page.waitForTimeout(1500);

  // Lignes de texte qui sortent de la zone d'écriture de leur feuille.
  const check = () =>
    page.evaluate(() => {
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
    });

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
} finally {
  await browser.close();
  await server.close();
}
process.exit(failures ? 1 : 0);
