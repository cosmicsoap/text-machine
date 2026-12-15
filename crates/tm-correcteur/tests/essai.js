// Fait tourner le programme du correcteur (correcteur.js, assemblé par le
// test Rust) avec Node, comme le fait l'éditeur, sur une phrase à fautes.
// Utilisé par .github/workflows/correcteur.yml.
const fs = require("fs");
const vm = require("vm");
const code = fs.readFileSync(process.argv[2], "utf8");
const context = { console };
context.self = context; // comme dans un « worker »
vm.createContext(context);
vm.runInContext(
  code +
    `
;helpers.loadFile = (p) => GRAMMALECTE_FICHIERS[p] ?? null;
conj.init(helpers.loadFile("grammalecte/fr/conj_data.json"));
phonet.init(helpers.loadFile("grammalecte/fr/phonet_data.json"));
mfsp.init(helpers.loadFile("grammalecte/fr/mfsp_data.json"));
thesaurus.init(helpers.loadFile("grammalecte/fr/thesaurus1_data.json"), helpers.loadFile("grammalecte/fr/thesaurus2_data.json"));
gc_engine.load("JavaScript", "aHSL", "grammalecte/graphspell/_dictionaries");
const texte = "Les enfant mange des pomme. Il a manger une maisonn.";
const fautes = gc_engine.parse(texte, "FR", false, null, false).map((e) => e.sMessage);
const orthographe = gc_engine.getSpellChecker().parseParagraph(texte).map((e) => e.sValue);
console.log(JSON.stringify({ fautes, orthographe }, null, 1));
if (fautes.length < 2 || !orthographe.includes("maisonn")) throw new Error("le correcteur ne trouve pas les fautes");
`,
  context,
);
