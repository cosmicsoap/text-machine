// Faux Tauri pour lancer l'éditeur dans un simple navigateur pendant les
// tests : il répond aux appels que l'éditeur fait au démarrage, et ouvre un
// long document de listes (comme l'onglet « Nouveautés » du guide).
(() => {
  const p = (text) => ({ type: "text", text });
  const para = (text) => ({ type: "paragraph", content: [p(text)] });
  const content = [];
  // `window.__TM_JOURS` : un document plus long (test des longs documents).
  for (let d = 0; d < (window.__TM_JOURS ?? 30); d++) {
    content.push({ type: "heading", attrs: { level: 2 }, content: [p(`${d + 1} décembre 2026`)] });
    const items = [];
    for (let k = 0; k < 4; k++) {
      const phrase = "Un texte assez long qui fait plusieurs lignes pour remplir la feuille et tester la coupure. ";
      items.push({ type: "listItem", content: [para(`Point ${k} : ${phrase.repeat(2 + ((d + k) % 3))}`)] });
    }
    content.push({ type: "bulletList", content: items });
    if (d % 4 === 0) content.push(para("Un paragraphe seul entre deux listes. ".repeat(6 + (d % 5))));
  }
  const file = { tabs: [{ id: "t1", title: "Long document", document: { type: "doc", content } }], page: {} };
  let cb = 0;
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => ++cb,
    unregisterCallback() {},
    convertFileSrc: (s) => s,
    async invoke(cmd, args) {
      switch (cmd) {
        case "plugin:app|version": return "0.0.0";
        case "load_session": return { recent: ["/tmp/long.docx"], lastFile: "/tmp/long.docx", defaultStyles: null };
        case "open_document": return structuredClone(file);
        case "take_opened_files": case "list_system_fonts": case "list_imported_fonts": case "list_versions": return [];
        case "paths_exist": return (args?.paths ?? []).map(() => true);
        case "text_stats": return { words: 0, characters: 0, charactersNoSpaces: 0 };
        case "correcteur_etat": case "dictee_etat": return { installe: false };
        default: return null;
      }
    },
  };
  localStorage.setItem("tm.guideVersion", "0.0.0");
})();
