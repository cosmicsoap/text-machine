# Typing Machine

Un traitement de texte **local** qui fonctionne
entièrement hors ligne. Vos documents restent sur votre ordinateur.

![Aperçu de l'éditeur](docs/apercu.png)

- **Architecture du code** : [LIRE-LE-CODE.md](LIRE-LE-CODE.md).
- **Guide intégré** : **Aide > Guide de Typing Machine** présente les
  fonctionnalités ; **Aide > Nouveautés** liste les changements
  ([CHANGELOG.md](CHANGELOG.md)). Il s'ouvre au premier lancement et après
  chaque mise à jour.

## Fonctionnalités

- **Mise en forme** : police (Lexend Light par défaut, fournie avec
  l'application), taille, couleurs,
  surlignage, alignement, interligne, retraits, listes et cases à cocher,
  tableaux (ligne d'en-tête répétée sur chaque page), images, liens.
  Effacer la mise en forme (⌘\). Rechercher et remplacer (⌘F), dans
  l'onglet ou dans **tous les onglets**.
- **Mode page** (A4 ou Lettre US, marges, sauts de page,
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
- **Versions** : enregistrement d'une version (⌥⌘S), **historique des
  versions** (⌥⇧⌘H), comparaison côte à côte ou superposée entre le texte en
  cours et une version, ou entre deux versions.
- **Plan** à côté du texte : une fiche par onglet, avec description, objectif
  en mots ou en signes et compteur ; numéros automatiques.
- **Suivi de l'écriture** : objectifs de mots (par onglet ou par jour),
  statistiques d'écriture (série de jours, temps passé, graphiques),
  **dictée vocale** (module gratuit à installer, hors ligne).
- **Dossier wiki** : un dossier de pages Markdown reliées par des liens
  `[[…]]`, avec recherche rapide (⌘P).
- **Fichiers** : enregistrement automatique, ouverture et enregistrement
  directs en **Word (.docx)**, **LibreOffice (.odt)** et **Markdown (.md)** ;
  export **PDF** (rendu identique sur Mac, Windows et
  Linux) et **EPUB** (livre numérique). Les onglets, styles, notes,
  commentaires et suggestions sont gardés dans les fichiers Word et
  LibreOffice.
- **Sécurité** : une **sauvegarde de sécurité** par jour dans
  Documents/Typing Machine/Sauvegardes (avec une copie de l'original avant le
  premier enregistrement), et **Aide > Préparer la désinstallation…** pour
  supprimer les données de l'application (les documents sont conservés).
- **Mises à jour automatiques**, et un onglet **Nouveautés** qui liste les
  changements après chaque mise à jour.

## Architecture

- **Cœur Rust** (`crates/`) : modèle de document, lecture, écriture et exports,
  sans dépendance à l'interface.
- **Interface** (`app/`) : fenêtre [Tauri](https://tauri.app) et éditeur web
  [TipTap](https://tiptap.dev), qui appelle le cœur Rust pour les fichiers, le
  comptage des mots et les exports.

```
text-machine/
├── Cargo.toml            Workspace Rust
├── crates/
│   ├── tm-model/         Modèle de document
│   ├── tm-ops/           Opérations et historique (non utilisé par l'éditeur)
│   ├── tm-io-native/     Format interne .tmd (brouillons)
│   ├── tm-io-markdown/   Import et export Markdown / texte brut
│   ├── tm-io-docx/       Lecture et écriture Word (.docx)
│   ├── tm-io-odt/        Lecture et écriture LibreOffice (.odt)
│   ├── tm-export-pdf/    Export PDF (avec Typst)
│   ├── tm-export-epub/   Export EPUB (livre numérique)
│   ├── tm-dictee/        Dictée vocale (module optionnel)
│   └── tm-correcteur/    Correcteur Grammalecte (module optionnel)
└── app/
    ├── index.html        Structure de la fenêtre
    ├── src/              Éditeur (TypeScript)
    └── src-tauri/        Application Tauri (Rust)
```

Détails : [LIRE-LE-CODE.md](LIRE-LE-CODE.md).

## Installer l'application sur Mac

1. Téléchargez **[Typing-Machine-mac.dmg](https://github.com/cosmicsoap/text-machine/releases/latest/download/Typing-Machine-mac.dmg)**
   (dernière version ; Mac Apple Silicon ou Intel, macOS 11 ou plus récent).
2. Ouvrez le fichier `.dmg` et glissez **Typing Machine** dans le dossier
   **Applications**.
3. **La première fois**, macOS bloque l'application, parce qu'elle n'est pas
   signée par Apple (il faut un compte développeur payant). Pour l'autoriser :
   - Double-cliquez sur Typing Machine. Un message dit qu'Apple ne peut pas
     vérifier l'application : cliquez sur **Terminé** (ou **OK**).
   - Ouvrez **Réglages Système** > **Confidentialité et sécurité**,
     descendez tout en bas : à côté de « Typing Machine a été bloquée »,
     cliquez sur **Ouvrir quand même**, puis confirmez avec votre mot de passe.
   - Sur macOS 14 ou plus ancien : **clic droit** sur l'application >
     **Ouvrir** > **Ouvrir**.

Si macOS dit que l'application « est endommagée », ouvrez le Terminal et
collez cette commande, puis relancez-la :

```sh
xattr -dr com.apple.quarantine "/Applications/Typing Machine.app"
```

## Installer l'application sur Windows

1. Téléchargez **[Typing-Machine-windows.exe](https://github.com/cosmicsoap/text-machine/releases/latest/download/Typing-Machine-windows.exe)**
   (dernière version ; Windows 10 ou 11).
2. Double-cliquez sur le fichier téléchargé.
3. **La première fois**, Windows affiche un écran bleu « Windows a protégé
   votre ordinateur » (SmartScreen), parce que l'application n'est pas signée
   (il faut un certificat payant). Cliquez sur **Informations
   complémentaires**, puis sur **Exécuter quand même**.
4. L'installation se fait sans mot de passe administrateur. Typing Machine
   apparaît ensuite dans le menu Démarrer.

Typing Machine sait ouvrir les fichiers **.docx**, **.odt** et **.md** d'un double-clic.
Pour qu'il soit l'application par défaut : clic droit sur un fichier >
**Ouvrir avec** > **Choisir une autre application** > **Typing Machine** >
**Toujours** (sur Mac : clic droit > **Lire les informations** > « Ouvrir
avec » > Typing Machine > **Tout modifier…**).

Sur Windows, les raccourcis utilisent **Ctrl** à la place de **⌘**
(Ctrl+S pour enregistrer, Ctrl+B pour le gras…).

## Installer l'application sur Linux

1. Téléchargez **[Typing-Machine-linux.AppImage](https://github.com/cosmicsoap/text-machine/releases/latest/download/Typing-Machine-linux.AppImage)**
   (dernière version ; Ubuntu 22.04 ou plus récent, Debian 12, Fedora…,
   processeur Intel ou AMD 64 bits).
2. Rendez le fichier exécutable : clic droit > **Propriétés** >
   **Permissions** > cochez « Autoriser l'exécution du fichier comme un
   programme ». Ou, dans un terminal :

   ```sh
   chmod +x Typing-Machine-linux.AppImage
   ```

3. Double-cliquez dessus (ou lancez `./Typing-Machine-linux.AppImage`).
   L'application tient dans ce seul fichier, à placer dans le dossier de votre
   choix.

Si rien ne se passe sur Ubuntu 22.04 ou plus ancien, il manque souvent
FUSE : `sudo apt install libfuse2` (sur Ubuntu 24.04 : `libfuse2t64`).

Sur Linux, les raccourcis utilisent **Ctrl** comme sur Windows.

## Mises à jour

Au lancement, l'application vérifie si une version plus récente existe et
propose de l'installer (« Installer » ou « Plus tard »). Le document est
enregistré avant le redémarrage. Vérification manuelle : **Aide > Rechercher
des mises à jour…**.

Les mises à jour sont signées avec le secret `TAURI_SIGNING_PRIVATE_KEY` du
dépôt (Settings > Secrets and variables > Actions) ; l'application refuse toute
mise à jour dont la signature est invalide. Sans ce secret, les applications
sont fabriquées sans mise à jour automatique.

## Développement (Mac)

### 1. Installer les outils

Dans le Terminal :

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

La première compilation prend quelques minutes. Les modifications du code web
sont rechargées à chaud ; celles du code Rust relancent l'application.

### Créer l'application installable

```sh
npm run tauri build
```

Résultat : `.app` et `.dmg` dans `target/release/bundle/`.

## Lancer les tests

Depuis le dossier `text-machine` :

```sh
cargo test --workspace
```

## Questions ouvertes

- Nom définitif de l'application.
- Licence.
