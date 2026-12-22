# Text Machine

Un traitement de texte **local**, inspiré de Google Docs, qui fonctionne
entièrement hors ligne. Vos documents restent sur votre ordinateur.

![Aperçu de l'éditeur](docs/apercu.png)

**Envie de lire le code ?** Commencez par [LIRE-LE-CODE.md](LIRE-LE-CODE.md) :
le plan des dossiers, une visite guidée en 8 étapes, le voyage d'une
touche jusqu'au fichier enregistré, et un lexique des mots techniques.

**Guide intégré :** le menu **Aide > Guide de Text Machine** ouvre un
document qui présente toutes les fonctionnalités (un sous-onglet par
thème), et **Aide > Nouveautés** la liste des changements, version par
version (tirée de [CHANGELOG.md](CHANGELOG.md)). Le guide s'ouvre tout seul
au premier lancement et après chaque mise à jour. Rien n'y est enregistré :
il a son propre onglet, et « Fermer le guide » ramène au document en cours.

## Ce que fait Text Machine

Le détail de chaque fonctionnalité est dans le guide intégré (**Aide >
Guide de Text Machine**). En bref :

- **Écrire et mettre en forme** comme dans Google Docs : police (Lexend
  Light par défaut, fournie avec l'application), taille, couleurs,
  surlignage, alignement, interligne, retraits, listes et cases à cocher,
  tableaux (ligne d'en-tête répétée sur chaque page), images, liens.
  Effacer la mise en forme (⌘\). Rechercher et remplacer (⌘F), dans
  l'onglet ou dans **tous les onglets**.
- **Pages comme sur papier** (A4 ou Lettre US, marges, sauts de page,
  numéros de page) ou **sans pagination**, zoom, plein écran et mode sans
  distraction, **mode sombre**, sons de machine à écrire (en option).
- **Plusieurs documents ouverts**, un onglet chacun en haut de la fenêtre, ou
  deux documents côte à côte.
- **Onglets et sous-onglets** dans un document (trois niveaux), chacun avec son plan,
  réorganisables par glisser-déposer, et **onglets Post-it** (une grille de
  notes courtes en couleur).
- **Styles** : Texte normal, Titre, Sous-titre, Titre 1 à 5, Citation,
  Code, Légende, Note en retrait, tous modifiables, et vos propres styles
  de paragraphe et de caractère. Vos polices : importées (.ttf, .otf…)
  ou celles de l'ordinateur, avec leurs graisses.
- **Liens** vers un site, un onglet, un titre ou un autre document, avec
  une bulle d'aperçu et un bouton Retour.
- **Relecture** : mode suggestion (ajouts en vert, retraits barrés en
  rouge, à accepter ou refuser), niveaux de révision en couleurs,
  commentaires dans la marge, **notes de travail** (jamais exportées),
  correcteur **Grammalecte** (grammaire française, module gratuit à
  installer).
- **Notes de bas de page**, table des matières, en-têtes et pieds de page.
- **Versions** : on fige une version (⌥⌘S), l'**historique des versions**
  (⌥⇧⌘H) les liste, et la comparaison côte à côte (ou l'un au-dessus de
  l'autre) montre ce qui a changé, entre le texte en cours et une version
  ou entre deux versions.
- **Écrire plus** : objectifs de mots (par onglet ou par jour),
  statistiques d'écriture (série de jours, temps passé, graphiques),
  **dictée vocale** (module gratuit à installer, fonctionne sans internet).
- **Dossier wiki** : un dossier de pages Markdown reliées par des liens
  `[[…]]`, avec recherche rapide (⌘P).
- **Fichiers** : enregistrement automatique, ouverture et enregistrement
  directs en **Word (.docx)**, **LibreOffice (.odt)** et **Markdown (.md)** ;
  export **PDF** (mis en pages par Text Machine, le même sur Mac, Windows et
  Linux) et **EPUB** (livre numérique). Les onglets, styles, notes,
  commentaires et suggestions sont gardés dans les fichiers Word et
  LibreOffice.
- **Sécurité** : une **sauvegarde de sécurité** par jour dans
  Documents/Text Machine/Sauvegardes (avec une copie de l'original avant le
  premier enregistrement), et **Aide > Préparer la désinstallation…** pour
  tout effacer proprement (sauf vos documents).
- **Mises à jour automatiques**, et un onglet **Nouveautés** qui liste les
  changements après chaque mise à jour.

## Comment c'est construit

L'application a deux moitiés :

- **Le cœur, en Rust** (dossier `crates/`). Il connaît la structure d'un
  document, sait le modifier, l'enregistrer et l'ouvrir. Il ne dépend
  d'aucune interface : on pourra plus tard remplacer l'interface web par
  une interface 100 % native sans le réécrire.
- **L'interface** (dossier `app/`). Une fenêtre [Tauri](https://tauri.app)
  qui affiche un éditeur web [TipTap](https://tiptap.dev). TipTap gère la
  saisie au clavier ; il envoie le document au cœur Rust pour l'enregistrer,
  l'ouvrir ou compter les mots.

```
text-machine/
├── Cargo.toml            Liste des modules Rust (le « workspace »)
├── crates/
│   ├── tm-model/         Le modèle de document (paragraphes, titres, listes, gras…)
│   ├── tm-ops/           Les modifications du document et annuler / rétablir
│   ├── tm-io-native/     Format interne .tmd (brouillon, anciens fichiers)
│   ├── tm-io-markdown/   Import et export Markdown / texte brut
│   ├── tm-io-docx/       Lecture et écriture Word (.docx)
│   ├── tm-io-odt/        Lecture et écriture LibreOffice (.odt)
│   ├── tm-export-pdf/    Export PDF (avec Typst)
│   ├── tm-export-epub/   Export EPUB (livre numérique)
│   ├── tm-dictee/        Dictée vocale (module à installer)
│   └── tm-correcteur/    Correcteur Grammalecte (module à installer)
└── app/
    ├── index.html        La fenêtre : barre d'outils, page, barre d'état
    ├── src/              Le code de l'éditeur web (TypeScript)
    └── src-tauri/        La coquille Tauri qui relie l'éditeur au cœur Rust
```

Pour une visite guidée du code, fichier par fichier, voir
[LIRE-LE-CODE.md](LIRE-LE-CODE.md).

## Installer l'application sur Mac (sans rien installer d'autre)

1. Téléchargez **[Text-Machine-mac.dmg](https://github.com/cosmicsoap/text-machine/releases/latest/download/Text-Machine-mac.dmg)**
   (toujours la dernière version, fabriquée automatiquement par GitHub).
   Elle marche sur les Mac Apple (M1, M2…) et Intel, macOS 11 ou plus récent.
2. Ouvrez le fichier `.dmg` et glissez **Text Machine** dans le dossier
   **Applications**.
3. **La première fois**, macOS bloque l'application, parce qu'elle n'est pas
   signée par Apple (il faut un compte développeur payant). Pour l'autoriser :
   - Double-cliquez sur Text Machine. Un message dit qu'Apple ne peut pas
     vérifier l'application : cliquez sur **Terminé** (ou **OK**).
   - Ouvrez **Réglages Système** > **Confidentialité et sécurité**,
     descendez tout en bas : à côté de « Text Machine a été bloquée »,
     cliquez sur **Ouvrir quand même**, puis confirmez avec votre mot de passe.
   - Sur macOS 14 ou plus ancien, plus simple : **clic droit** sur
     l'application > **Ouvrir** > **Ouvrir**.

   Ensuite, elle s'ouvre normalement, comme n'importe quelle application.

Si macOS dit que l'application « est endommagée », ouvrez le Terminal et
collez cette commande, puis relancez-la :

```sh
xattr -dr com.apple.quarantine "/Applications/Text Machine.app"
```

## Installer l'application sur Windows

1. Téléchargez **[Text-Machine-windows.exe](https://github.com/cosmicsoap/text-machine/releases/latest/download/Text-Machine-windows.exe)**
   (Windows 10 ou 11, toujours la dernière version).
2. Double-cliquez sur le fichier téléchargé.
3. **La première fois**, Windows affiche un écran bleu « Windows a protégé
   votre ordinateur » (SmartScreen), parce que l'application n'est pas signée
   (il faut un certificat payant). Cliquez sur **Informations
   complémentaires**, puis sur **Exécuter quand même**.
4. L'installation se fait sans mot de passe administrateur. Text Machine
   apparaît ensuite dans le menu Démarrer.

Text Machine sait ouvrir les fichiers **.docx**, **.odt** et **.md** d'un double-clic.
Pour qu'il soit l'application par défaut : clic droit sur un fichier >
**Ouvrir avec** > **Choisir une autre application** > **Text Machine** >
**Toujours** (sur Mac : clic droit > **Lire les informations** > « Ouvrir
avec » > Text Machine > **Tout modifier…**).

Sur Windows, les raccourcis utilisent **Ctrl** à la place de **⌘**
(Ctrl+S pour enregistrer, Ctrl+B pour le gras…).

## Installer l'application sur Linux

1. Téléchargez **[Text-Machine-linux.AppImage](https://github.com/cosmicsoap/text-machine/releases/latest/download/Text-Machine-linux.AppImage)**
   (toujours la dernière version). Elle marche sur les Linux récents
   (Ubuntu 22.04 ou plus récent, Debian 12, Fedora…) avec un processeur
   Intel ou AMD 64 bits.
2. Rendez le fichier exécutable : clic droit > **Propriétés** >
   **Permissions** > cochez « Autoriser l'exécution du fichier comme un
   programme ». Ou, dans un terminal :

   ```sh
   chmod +x Text-Machine-linux.AppImage
   ```

3. Double-cliquez dessus (ou lancez `./Text-Machine-linux.AppImage`).
   Rien d'autre à installer : tout est dans ce fichier. Rangez-le où vous
   voulez, par exemple dans un dossier `~/Applications`.

Si rien ne se passe sur Ubuntu 22.04 ou plus ancien, il manque souvent
FUSE : `sudo apt install libfuse2` (sur Ubuntu 24.04 : `libfuse2t64`).

Sur Linux, les raccourcis utilisent **Ctrl** comme sur Windows. L'export
PDF (Fichier > Exporter > PDF) marche comme sur Mac et Windows.

## Mises à jour

Une fois Text Machine installé, plus besoin de retélécharger le `.dmg`, le
`.exe` ou l'`.AppImage` : au lancement, l'application regarde s'il existe une version plus
récente et propose de l'installer (« Installer » ou « Plus tard »). Le
document est enregistré, la mise à jour est téléchargée, puis l'application
redémarre toute seule. On peut aussi vérifier à la main : menu **Aide >
Rechercher des mises à jour…**.

Chaque mise à jour est signée avec la clé de Text Machine (secret
`TAURI_SIGNING_PRIVATE_KEY` du dépôt, dans Settings > Secrets and variables
> Actions) : l'application refuse toute mise à jour qui ne vient pas de là.
Sans ce secret, les applications sont fabriquées comme avant, mais sans
mise à jour automatique.

## Lancer l'application sur Mac (pour développer)

### 1. Installer les outils (une seule fois)

Ouvrez l'application **Terminal** et collez ces commandes une par une :

```sh
# Outils de développement d'Apple
xcode-select --install

# Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Node.js (il faut Homebrew : https://brew.sh)
brew install node
```

Fermez puis rouvrez le Terminal après l'installation de Rust.

### 2. Récupérer le projet

```sh
git clone https://github.com/cosmicsoap/text-machine.git
cd text-machine/app
npm install
```

### 3. Démarrer

Depuis le dossier `text-machine/app` :

```sh
npm run tauri dev
```

La première fois, la compilation prend quelques minutes. La fenêtre
s'ouvre ensuite toute seule. Les modifications du code web s'affichent
immédiatement ; celles du code Rust relancent l'application.

### Créer l'application installable

```sh
npm run tauri build
```

Le fichier `.app` (et un `.dmg`) se trouve ensuite dans
`target/release/bundle/macos/`.

## Lancer les tests

Depuis le dossier `text-machine` :

```sh
cargo test --workspace
```

## Questions encore ouvertes

- Les documents sont enregistrés en Word (.docx), LibreOffice (.odt) ou
  Markdown ; le format interne `.tmd` ne sert plus qu'au brouillon (et aux
  anciens fichiers).
- Nom définitif de l'application.
- Licence.
