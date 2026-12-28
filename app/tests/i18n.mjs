// Test des traductions : chaque phrase de l'interface est traduite dans chaque
// src/locales/*.json, avec les mêmes {0}, {1}…
//
// Sources des phrases :
// - le code : appels t("…"), tp(n, "…", "…") et tIn(langue, "…") ;
// - index.html : textes et attributs, lus comme par translateStatic.
//
// npm run test:i18n (dossier app)
// npm run test:i18n -- --list : affiche toutes les phrases

import { createServer } from "vite";
import { chromium } from "playwright";
import { fileURLToPath } from "node:url";
import { readFileSync, readdirSync } from "node:fs";
import ts from "typescript";

const root = fileURLToPath(new URL("..", import.meta.url));

// --- Phrases du code ---
const keys = new Map(); // phrase → emplacements
const plurals = new Set();
function scan(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = `${dir}/${entry.name}`;
    if (entry.isDirectory()) scan(path);
    else if (path.endsWith(".ts")) {
      const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true);
      const text = (n) => (n && (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) ? n.text : null);
      const visit = (n) => {
        if (ts.isCallExpression(n) && ts.isIdentifier(n.expression)) {
          const name = n.expression.text;
          const where = `${path.slice(root.length)}:${source.getLineAndCharacterOfPosition(n.getStart()).line + 1}`;
          if (name === "t" && text(n.arguments[0]) !== null) keys.set(text(n.arguments[0]), where);
          if (name === "tIn" && text(n.arguments[1]) !== null) keys.set(text(n.arguments[1]), where);
          if (name === "tp" && text(n.arguments[1]) !== null && text(n.arguments[2]) !== null) {
            const key = `${text(n.arguments[1])}|${text(n.arguments[2])}`;
            keys.set(key, where);
            plurals.add(key);
          }
        }
        ts.forEachChild(n, visit);
      };
      visit(source);
    }
  }
}
scan(`${root}src`);

// --- Phrases de index.html, lues dans un navigateur ---
const server = await createServer({ root, server: { port: 1431 }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
try {
  const page = await browser.newPage();
  await page.goto("http://localhost:1431/src/i18n.ts").catch(() => {});
  const html = readFileSync(`${root}index.html`, "utf8");
  const found = await page.evaluate(async (html) => {
    const { walkStatic } = await import("/src/i18n.ts");
    const doc = new DOMParser().parseFromString(html, "text/html");
    const out = [];
    walkStatic(doc.body, (text) => out.push(text));
    return out;
  }, html);
  for (const k of found) if (!keys.has(k)) keys.set(k, "index.html");
} finally {
  await browser.close();
  await server.close();
}

if (process.argv.includes("--list")) {
  console.log(JSON.stringify([...keys.keys()], null, 1));
  process.exit(0);
}

// --- Vérification de chaque langue ---
const placeholders = (s) => [...s.matchAll(/\{\d+\}/g)].map((m) => m[0]).sort().join(",");
let failures = 0;
for (const file of readdirSync(`${root}src/locales`).filter((f) => f.endsWith(".json"))) {
  const dict = JSON.parse(readFileSync(`${root}src/locales/${file}`, "utf8"));
  const missing = [];
  const wrong = [];
  for (const [key, where] of keys) {
    const entry = dict[key];
    if (entry === undefined || entry === "") {
      missing.push(`${key}   (${where})`);
      continue;
    }
    const forms = typeof entry === "string" ? [entry] : Object.values(entry);
    const expected = plurals.has(key) ? placeholders(key.split("|")[1]) : placeholders(key);
    for (const form of forms) if (placeholders(form) !== expected) wrong.push(`${key} → ${form}`);
    if (plurals.has(key) && typeof entry === "string") wrong.push(`${key} → il faut un objet { one, other… }`);
  }
  const unused = Object.keys(dict).filter((k) => !keys.has(k));
  if (missing.length || wrong.length) failures++;
  console.log(`${file} : ${keys.size - missing.length}/${keys.size} phrases traduites`);
  for (const m of missing.slice(0, 30)) console.log(`  manque : ${m}`);
  if (missing.length > 30) console.log(`  … et ${missing.length - 30} autres`);
  for (const w of wrong) console.log(`  {0} différents : ${w}`);
  // Les messages de Rust n'apparaissent pas dans le code de l'éditeur : simple
  // information.
  if (unused.length) console.log(`  (${unused.length} phrases sans usage dans l'éditeur, messages du cœur Rust compris)`);
}
if (failures) {
  console.log(`\n${failures} fichier(s) de langue incomplet(s).`);
  process.exit(1);
}
console.log("\nToutes les langues sont complètes.");
