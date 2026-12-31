# Architecture du code

Organisation du dépôt, flux de données entre l'éditeur et Rust, et
emplacement de chaque fonctionnalité.

**Sommaire**

1. [Vue d'ensemble](#1-vue-densemble)
2. [Langages](#2-langages)
3. [Arborescence](#3-arborescence)
4. [Points d'entrée](#4-points-dentrée)
5. [Enregistrement d'un document](#5-enregistrement-dun-document)
6. [Ouverture et export](#6-ouverture-et-export)
7. [Emplacement de chaque fonctionnalité](#7-emplacement-de-chaque-fonctionnalité)
8. [Développement et tests](#8-développement-et-tests)
9. [Lexique](#9-lexique)

---

## 1. Vue d'ensemble

Typing Machine est une application de bureau en deux parties :

```
┌───────────────────────── Fenêtre Tauri ─────────────────────────┐
│                                                                 │
│  ÉDITEUR (app/src)                 CŒUR (crates/, src-tauri)    │
│  TypeScript, page web              Rust                         │
│                                                                 │
│  • menus, pages, onglets           • lecture et écriture des    │
│  • saisie (TipTap)                   fichiers                   │
│  • mise en forme, commentaires,    • comptage des mots          │
│    suggestions, pagination         • export PDF et EPUB         │
│                                    • session, versions          │
│                                                                 │
│        ──── invoke("save_document", …) ────▶                    │
│        ◀────────────── réponse ─────────────                    │
└─────────────────────────────────────────────────────────────────┘
```

- **Éditeur** : page HTML, CSS et TypeScript, affichée par le moteur web du
  système (WebKit sur Mac, WebView2 sur Windows, WebKitGTK sur Linux).
- **Cœur** : crates Rust indépendants de l'interface, et application Tauri
  (`app/src-tauri`) qui les expose sous forme de commandes.
- **Communication** : `invoke("commande", { paramètres })`. Le document
  circule au format JSON de TipTap.

## 2. Langages

| Langage | Emplacement | Rôle |
|---|---|---|
| **Rust** | `crates/`, `app/src-tauri/src/` | Fichiers, comptage, exports |
| **TypeScript** | `app/src/` | Interface et édition |
| **HTML / CSS** | `app/index.html`, `app/src/styles.css` | Structure et styles de la fenêtre |

Configuration : `Cargo.toml` (Rust), `package.json` (JavaScript),
`tauri.conf.json` (Tauri), `.github/workflows/` (GitHub Actions).

## 3. Arborescence

```
text-machine/
├── README.md                 Présentation, installation
├── LIRE-LE-CODE.md           Ce document
├── CHANGELOG.md              Nouveautés (onglet « Nouveautés » du guide intégré)
├── Cargo.toml                Workspace Rust
├── docs/
│   ├── guide.md              Guide intégré (Aide > Guide de Typing Machine)
│   └── apercu.png            Capture d'écran du README
│
├── crates/                   CŒUR RUST, indépendant de l'interface
│   ├── tm-model/             Modèle de document (blocs, onglets, styles, format de page)
│   ├── tm-ops/               Opérations et historique (non utilisé par l'éditeur)
│   ├── tm-io-native/         Format interne .tmd (brouillons)
│   ├── tm-io-docx/           Lecture et écriture Word (.docx)
│   ├── tm-io-odt/            Lecture et écriture LibreOffice (.odt)
│   ├── tm-io-markdown/       Lecture et écriture Markdown (.md) et texte brut (.txt)
│   ├── tm-export-pdf/        Export PDF : traduction en Typst
│   ├── tm-export-epub/       Export EPUB
│   ├── tm-dictee/            Dictée vocale : installation du module, transcription
│   └── tm-correcteur/        Correcteur Grammalecte : installation, assemblage du script
│
├── app/                      APPLICATION
│   ├── index.html            Structure de la fenêtre
│   ├── package.json          Dépendances JavaScript
│   ├── vite.config.ts        Configuration de Vite
│   ├── src/                  ÉDITEUR (TypeScript)
│   │   ├── main.ts           Point d'entrée : crée l'éditeur et relie les modules
│   │   ├── schema.ts         Contenu autorisé (extensions TipTap)
│   │   ├── extensions/       Extensions propres au projet : pagination, notes, suggestions, commentaires…
│   │   ├── documents.ts      Onglets des documents ouverts
│   │   ├── tabs.ts           Onglets internes au document
│   │   ├── plan.ts           Plan : fiches des onglets, compteurs, numéros
│   │   ├── goals.ts          Objectifs et sessions d'écriture
│   │   ├── stats.ts          Statistiques d'écriture
│   │   ├── wiki.ts           Dossier wiki : liste des pages Markdown, ⌘P
│   │   ├── grammar.ts        Correcteur Grammalecte : soulignements, bulle, installation
│   │   ├── find-all.ts       Rechercher et remplacer dans tous les onglets
│   │   ├── clipboard.ts      Couper, copier, coller depuis le menu Édition
│   │   ├── shortcuts.ts      Aide > Raccourcis clavier
│   │   ├── places.ts         Position mémorisée dans chaque document
│   │   ├── backups.ts        Fenêtre des sauvegardes de sécurité (Fichier > Sauvegardes…)
│   │   ├── uninstall.ts      Fenêtre « Préparer la désinstallation » (Aide)
│   │   ├── menus.ts          Barre de menus
│   │   ├── stylesheet.ts     Feuille de styles (Texte normal, Titre 1 à 5, Citation, Code, Sous-titre…)
│   │   ├── fonts.ts          Polices
│   │   ├── comments.ts       Commentaires dans la marge
│   │   ├── compare.ts        Comparaison de versions
│   │   ├── …                 (voir la partie 7)
│   │   └── styles.css        Styles de l'interface
│   └── src-tauri/            APPLICATION TAURI (Rust)
│       ├── tauri.conf.json   Configuration de Tauri
│       ├── installeur.nsh    Installateur Windows : retire la version installée sous l'ancien nom
│       ├── capabilities/     Autorisations accordées à la page web
│       └── src/
│           ├── main.rs       Point d'entrée
│           ├── lib.rs        Commandes appelées par l'éditeur
│           ├── formats.rs    Choix du format selon l'extension
│           ├── wiki.rs       Dossier wiki : liste, recherche, création de pages
│           ├── session.rs    Fichiers récents, documents ouverts, brouillons
│           ├── fenetres.rs   Gestion de plusieurs fenêtres
│           ├── versions.rs   Versions enregistrées (Fichier > Versions)
│           ├── presse_papiers.rs Lecture du presse-papiers
│           ├── empreinte.rs  Détection des modifications externes
│           ├── dossiers.rs   Dossiers dans Documents (sauvegardes, modèles)
│           ├── sauvegardes.rs Sauvegardes de sécurité
│           ├── nettoyage.rs  Suppression des données de l'application
│           ├── fonts.rs      Polices du système et polices importées
│           ├── pdf.rs        Export PDF (avec Typst, ou « tel qu'à l'écran » sur Mac/Windows)
│           ├── dictee.rs     Dictée vocale : micro et commandes
│           ├── correcteur.rs Correcteur Grammalecte : commandes
│           └── guide.rs      Guide intégré
│
└── .github/workflows/        GITHUB ACTIONS
    ├── tests.yml             Tests de chaque pull request
    ├── dictee.yml            Test complet de la dictée
    ├── correcteur.yml        Test complet du correcteur
    └── applications.yml      Fabrication et publication (.dmg, .exe, .AppImage)
```

`target/`, `app/node_modules/` et `app/dist/` sont générés et exclus du dépôt.

### Ancien nom

L'application s'appelait « Text Machine » jusqu'au 29 décembre 2026. Restent
volontairement sous ce nom :

- l'identifiant `fr.textmachine.app` : il désigne le dossier des réglages,
  brouillons et modules. Le changer les ferait perdre ;
- l'adresse du dépôt, lue par les mises à jour des versions installées ;
- en lecture seulement, le format `.tmd` (`"format": "text-machine"`) et les
  repères Markdown (`<!-- text-machine:… -->`). L'écriture utilise
  `typing-machine` ;
- les dossiers `Documents/Text Machine/…` déjà créés (`dossiers.rs`).

## 4. Points d'entrée

1. **[crates/tm-model/src/lib.rs](crates/tm-model/src/lib.rs)** : modèle de
   document. Un `Document` contient des `Block`, dont les blocs de texte
   contiennent des `Inline` portant des `Mark`. Exemple en JSON :
   [fixtures/tiptap-starterkit.json](crates/tm-model/tests/fixtures/tiptap-starterkit.json).
2. **[app/src-tauri/src/lib.rs](app/src-tauri/src/lib.rs)** : commandes Tauri
   et démarrage (`run()`, appelé par [main.rs](app/src-tauri/src/main.rs)).
3. **[app/src-tauri/src/formats.rs](app/src-tauri/src/formats.rs)** : `read`
   et `write` délèguent au crate correspondant à l'extension.
4. **[app/index.html](app/index.html)** : structure de la fenêtre. Les
   éléments sont reliés au code par leur `id`.
5. **[app/src/main.ts](app/src/main.ts)** : création de l'éditeur et liaison
   des modules. Le plan du fichier est dans son en-tête.
6. **[app/src/schema.ts](app/src/schema.ts)** : extensions TipTap définissant
   le contenu d'un document.
7. **[app/src/extensions/](app/src/extensions/)** : extensions propres au
   projet. [focus-paragraph.ts](app/src/extensions/focus-paragraph.ts) est la
   plus simple, [pagination.ts](app/src/extensions/pagination.ts) la plus
   complexe.
8. **[app/src/tabs.ts](app/src/tabs.ts)** : un seul éditeur pour tous les
   onglets ; `show` échange leur état.

## 5. Enregistrement d'un document

De la frappe au fichier, pour un document `Roman.docx` :

1. **Transaction.** ProseMirror, le moteur de TipTap, convertit la frappe en
   transaction, calcule le nouveau document et met à jour l'affichage.
2. **Extensions.** Les plugins traitent la transaction : mode suggestion
   ([suggestions.ts](app/src/extensions/suggestions.ts)), pagination
   ([pagination.ts](app/src/extensions/pagination.ts)). Pendant la frappe,
   `computeLayout` ne recalcule que les pages modifiées et visibles
   (`resume`) ; le reste l'est à la première pause.
3. **`markDirty()`.** Appelé par `onUpdate` dans [main.ts](app/src/main.ts),
   il lance un délai de 1,5 seconde, réinitialisé à chaque modification.
4. **`autosave()`.** À la fin du délai, appelle `writeFile(chemin)`, ou
   enregistre un brouillon si le document n'a pas de nom.
5. **`fileData()`.** Réunit les onglets (`tabs.toData()`), le format de page
   et la feuille de styles :

   ```json
   {
     "tabs": [{ "title": "Onglet 1", "document": { "type": "doc", "content": [ … ] } }],
     "page": { "size": "A4", "margins": { … }, … },
     "styles": { "normal": { … }, … }
   }
   ```

6. **`invoke("save_document", { path, file })`.** Tauri appelle
   `save_document` dans [lib.rs](app/src-tauri/src/lib.rs) ; serde convertit
   le JSON en `NativeFile` ([tm-io-native](crates/tm-io-native/src/lib.rs)).
7. **`formats::write`.** Choisit le crate selon l'extension, ici
   `tm_io_docx::export`. Les formats sans onglets reçoivent un document unique
   (`flattened()`), où chaque onglet commence par un titre « TM Onglet ».
8. **Écriture du format.** [tm-io-docx](crates/tm-io-docx/src/lib.rs) produit
   le fichier avec `docx-rs`, complété par `notes.rs` et `comments.rs`.
   [tm-io-odt](crates/tm-io-odt/src/lib.rs) écrit son XML directement et le lit
   avec `roxmltree` ([import.rs](crates/tm-io-odt/src/import.rs)).
9. **Écriture sur le disque.** Fichier temporaire (`Roman.docx.tm-tmp`), puis
   renommage : l'ancien fichier reste intact en cas d'interruption.
10. **Réponse.** `save_document` met à jour les fichiers récents
    (`session.rs`) et `writeFile` affiche « Enregistré ».

## 6. Ouverture et export

### Ouverture

1. `openFile()` ([main.ts](app/src/main.ts)) affiche la fenêtre de choix du
   système, puis `openPath(chemin)` appelle `invoke("open_document", { path })`.
2. `formats::read` appelle le lecteur du format
   ([import.rs](crates/tm-io-docx/src/import.rs) pour Word), qui construit un
   `Document`.
3. `NativeFile::from_flat` le découpe en onglets aux titres « TM Onglet »
   (`split_tabs` dans tm-model).
4. `loadFile()` charge les onglets (`tabs.load`), les styles (`setStyles`) et
   le format de page (`setPageSetup`).

### Export PDF

1. `exportPdf()` ([main.ts](app/src/main.ts)) appelle
   `invoke("export_pdf_typst", { path, file })`.
2. `pdf::export_typst` ([pdf.rs](app/src-tauri/src/pdf.rs)) appelle
   [tm-export-pdf](crates/tm-export-pdf/src/lib.rs).
3. [source.rs](crates/tm-export-pdf/src/source.rs) traduit le document en
   source Typst, avec les mêmes valeurs que `styles.css`.
4. Typst compose les pages et écrit le PDF.

Polices : système, dossier des polices importées, puis Lexend et Libertinus
Serif, fournies dans `crates/tm-export-pdf/polices/`. Lexend est aussi dans
`app/public/polices/`, pour l'éditeur.

`cargo run -p tm-export-pdf --example demo -- crates/tm-export-pdf/tests/fixtures/demo.json essai.pdf`
produit un PDF de test et sa source Typst (`essai.typ`).

## 7. Emplacement de chaque fonctionnalité

| Fonctionnalité | Éditeur (TypeScript) | Cœur (Rust) |
|---|---|---|
| Saisie et mise en forme de base | `schema.ts` (TipTap), `main.ts` (barre d'outils, `refreshToolbar`) | `tm-model` |
| Pages, marges, sauts de page | `extensions/pagination.ts`, `main.ts` (« Pages… ») | `PageSetup` dans `tm-model` |
| En-têtes et pieds de page | `headers.ts` | `tm-io-docx` |
| Onglets | `tabs.ts`, `main.ts` (« Panneau de gauche ») | `Tab`, `flatten_tabs`, `split_tabs` dans `tm-model` |
| Onglets Post-it (grille de notes courtes) | `extensions/postits.ts` (blocs `postitBoard` et `postit`, limite de 200 signes, glisser-déposer), `tabs.ts` (`add({ postits: true })`), `main.ts` (`addPostitTab`, `boardActive`) | `tm-model/src/postits.rs` (couleurs, regroupement à la lecture) ; style Word « TM Post-it » dans `tm-io-docx`, commentaire `<!-- typing-machine:post-it -->` dans `tm-io-markdown`, grille dans `tm-export-pdf` |
| Styles de paragraphe et de caractère | `stylesheet.ts`, `extensions/custom-styles.ts`, `main.ts` (« Feuille de styles ») | `StyleSheet` dans `tm-model`, styles Word dans `tm-io-docx` |
| Polices | `fonts.ts` | `src-tauri/src/fonts.rs` |
| Interligne, retraits | `extensions/paragraph-format.ts` | `BlockStyle` dans `tm-model` |
| Effacer la mise en forme | `extensions/clear-format.ts` | — |
| Notes de bas de page | `extensions/footnote.ts`, `notes.ts` | `tm-io-docx/src/notes.rs` |
| Table des matières | `extensions/toc.ts` | `headings_by_tab` dans `tm-model` |
| Liens (bulle, ⌘ + clic, vers un titre ou un autre document, Retour, étiquettes) | `links.ts`, `extensions/link.ts`, `main.ts` (fenêtre « Lien ») | `tm-model/src/links.rs` (titre visé, signets Word, couleur des étiquettes), `open_link` dans `lib.rs` |
| Commentaires | `extensions/comments.ts`, `comments.ts` | `tm-io-docx/src/comments.rs` |
| Notes de travail (jamais exportées) | `extensions/annotations.ts`, `main.ts` (« Notes de travail ») | `tm-model/src/annotations.rs` (retrait des notes), marque `Annotation` |
| Renommer, montrer dans le Finder | `main.ts` (`renameDocument`) | `src-tauri/src/renommer.rs` |
| Fenêtre Réglages | `settings.ts` (affichage), `main.ts` (« Réglages » : la liste) | |
| Modèles de documents | `templates.ts` | `src-tauri/src/modeles.rs` |
| Taille d'un nouveau tableau | `table-size.ts` | |
| Signaler un problème | `report.ts` | `src-tauri/src/infos.rs` (nom du système) |
| Caractères spéciaux | `special-chars.ts` | |
| Guillemets et tirets automatiques | `extensions/typography.ts`, `main.ts` (menu Outils) | |
| Mode suggestion | `extensions/suggestions.ts`, `main.ts` (« Mode suggestion ») | marques `Insertion`/`Deletion` |
| Versions et comparaison | `compare.ts`, `diff.ts`, `extensions/diff-highlight.ts`, `main.ts` (« Historique des versions » : panneau de droite, ⌥⌘S) | `src-tauri/src/versions.rs` |
| Fichier modifié ailleurs | `main.ts` (`askConflict`) | `src-tauri/src/empreinte.rs` |
| Sauvegardes de sécurité | `backups.ts`, `main.ts` (`writeFile`) | `src-tauri/src/sauvegardes.rs` |
| Préparer la désinstallation | `uninstall.ts` | `src-tauri/src/nettoyage.rs` |
| Rechercher / remplacer | `extensions/search.ts` (onglet affiché), `find-all.ts` (case « Tous les onglets » : liste des résultats, aperçu, remplacement onglet par onglet avec `tabs.updateHidden`) | — |
| Nombre de mots | `main.ts` (« Nombre de mots ») | `TextStats` dans `tm-model` |
| Plan (description, objectif, numéros) | `plan.ts` (`PlanView`), `tabs.ts` (`edit`) | champs de `Tab` ; `tm-model/src/plan.rs` (JSON), écrit par `write_plan` de `tm-io-docx`, `tm-io-odt` et `tm-io-markdown` |
| Objectifs d'écriture, sessions | `goals.ts` (objectif du jour, historique des sessions), `main.ts` (« Objectifs d'écriture »), `tabs.ts` (`goal`, `setGoal`) | champ `goal` de `Tab` dans `tm-model` |
| Statistiques d'écriture | `stats.ts` (calculs et fenêtre), `goals.ts` (`wordsByDay`, `timeByDay`) | — |
| Dossier wiki (pages Markdown, ⌘P, nouvelle page, `[[`, créer une page depuis un lien cassé) | `wiki.ts`, `extensions/wiki-link.ts` (`[[`), `links.ts` (`createPage`, Retour / Suivant), `main.ts` (« Dossier wiki ») | `src-tauri/src/wiki.rs` (`list_pages`, `create_page`, `create_page_at`, `search`, `decode` : UTF-8 ou Windows-1252) |
| Plein écran, sans distraction | `focus.ts`, `extensions/focus-paragraph.ts` | — |
| Mode sombre (thème) | `theme.ts`, fin de `styles.css` | — |
| Langue de l'interface (Affichage > Langue) | `i18n.ts` (`t("…")`, `tp(n, …)` pour les pluriels, `tMessage` pour les messages du cœur Rust, `translateStatic` pour `index.html`), `locales/*.json` (une traduction par phrase française), `tests/i18n.mjs` (vérifie qu'aucune phrase ne manque) | `traduire_menu` dans `src-tauri/src/lib.rs` (menu du Mac) |
| Sons de machine à écrire | `sounds.ts`, fichiers dans `public/sons/` (licence dans `LISEZMOI.md`) | — |
| Dictée vocale (module optionnel) | `dictation.ts` (réglages, bandeau, écriture du texte) | `tm-dictee` (`installation.rs` : téléchargement ; `moteur.rs` : transcription ; `commandes.rs` : « à la ligne », « virgule »… ; `filtre.rs` : filtre les transcriptions parasites ; `ffi.rs` : liaison avec sherpa-onnx), `src-tauri/src/dictee.rs` (micro) |
| Correcteur Grammalecte (module optionnel) | `grammar.ts` (worker, soulignements, bulle, fenêtre) | `tm-correcteur` (téléchargement de l'extension Firefox, assemblage du script), `src-tauri/src/correcteur.rs` |
| Menus | `menus.ts` (affichage), `main.ts` (contenu des menus) | — |
| Barre d'outils trop large | `toolbar-overflow.ts` | — |
| Mac / Windows (raccourcis) | `platform.ts` | — |
| Documents ouverts (onglets du haut, côte à côte) | `documents.ts`, `main.ts` (« Documents ouverts ») | `src-tauri/src/session.rs`, `fenetres.rs` |
| Enregistrement, brouillon, récents | `main.ts` (« Fichiers ») | `src-tauri/src/session.rs`, `formats.rs` |
| Markdown | — | `tm-io-markdown` (`import_with_source` / `export_with_source` : les blocs inchangés gardent leur texte d'origine, conservé dans `SOURCES` dans `src-tauri/src/formats.rs`) |
| Export PDF | `main.ts` (`exportPdf`, et `writeScreenPdf` pour « tel qu'à l'écran ») | `tm-export-pdf` (`source.rs` : document → Typst), `src-tauri/src/pdf.rs` |
| Export EPUB (livre numérique) | `main.ts` (`exportEpub` : titre, auteur) | `tm-export-epub` (découpage en chapitres, XHTML, `nav.xhtml`, `toc.ncx`, `content.opf`), commande `export_epub` dans `src-tauri/src/lib.rs` ; `cargo test -p tm-export-epub --test exemple` avec `TM_EPUB_SORTIE=essai.epub` écrit un livre de test à valider avec EPUBCheck |
| Guide intégré | `main.ts` (« Guide intégré ») | `src-tauri/src/guide.rs`, `docs/guide.md`, `CHANGELOG.md` |
| Mises à jour automatiques | `updates.ts` | `tauri.conf.json`, `app/scripts/config-fabrication.mjs`, `.github/workflows/applications.yml` |
| Site et signature (fixés à la fabrication) | `site.ts` | `app/scripts/config-fabrication.mjs`, `.github/envoyer-au-site.sh` |
| Fichier ouvert depuis le système | `main.ts` (`openRequestedFiles`) | `lib.rs` (« Fichiers ouverts depuis le système ») |

## 8. Développement et tests

Prérequis : [Rust](https://rustup.rs) et [Node.js](https://nodejs.org).

```sh
cargo test --workspace --exclude typing-machine   # tests Rust
cd app
npm install
npm run tauri dev                               # application en mode développement
```

En mode développement, les fichiers `.ts` et `.css` sont rechargés à chaud ;
une modification d'un fichier `.rs` relance l'application. L'éditeur est
accessible dans la console par la variable `editor`.

Tests de l'éditeur (dossier `app`) :

| Commande | Vérifie |
|---|---|
| `npm run test:pages` | Mode page |
| `npm run test:documents` | Documents ouverts en parallèle |
| `npm run test:fichiers` | Fichiers et menus |
| `npm run test:typographie` | Typographie automatique, mise en page |
| `npm run test:i18n` | Traductions dans `app/src/locales/*.json` |

Les tests Rust sont dans les blocs `#[cfg(test)]` et dans les dossiers
`crates/*/tests/`.

## 9. Lexique

- **Bloc** : élément occupant ses propres lignes (paragraphe, titre, liste,
  tableau, image).
- **Commande Tauri** : fonction Rust appelée par l'éditeur avec `invoke`.
- **Crate** : bibliothèque ou programme Rust.
- **Décoration** : élément affiché par ProseMirror sans faire partie du
  document (surlignage de recherche, espace entre deux pages).
- **Extension TipTap** : ajout à l'éditeur (type de bloc, marque, raccourci,
  comportement).
- **Inline** : contenu d'une ligne de texte (texte, retour à la ligne, appel de
  note).
- **Marque** : mise en forme ou annotation portée par du texte (gras, lien,
  commentaire, suggestion).
- **ProseMirror** : moteur d'édition de TipTap. Il conserve le document, la
  sélection et l'historique dans un état (`EditorState`), modifié par des
  transactions.
- **Schéma** : contenu autorisé dans un document et règles d'imbrication.
- **serde** : bibliothèque Rust de conversion JSON.
- **Tauri** : framework d'applications de bureau combinant une page web et un
  programme Rust.
- **TipTap** : bibliothèque d'édition de texte, basée sur ProseMirror.
- **Transaction** : modification de l'état de l'éditeur.
- **Typst** : système de mise en pages, utilisé comme bibliothèque Rust pour
  produire les PDF.
- **Vite** : outil d'assemblage de la page web.
- **WebView** : moteur web du système, qui affiche la page dans la fenêtre.
