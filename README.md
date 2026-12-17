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
« Fermer le guide » ramène au document en cours.

> **État :** MVP en construction. On peut écrire, mettre en forme
> (police, taille, couleurs, surlignage, liens, alignement, interligne,
> retraits, titres, listes et cases à cocher), insérer des tableaux et des
> images (depuis un fichier ou en les collant), enregistrer et rouvrir un
> document. Les pages s'affichent comme sur papier (A4 ou Lettre US,
> marges, sauts de page, numéros de page). Plan du document,
> rechercher/remplacer (⌘F) et correcteur orthographique du Mac.
> Enregistrement automatique, fichiers récents, et l'application rouvre
> le dernier document au lancement. Les documents s'ouvrent et
> s'enregistrent directement en **Word (.docx)**, **LibreOffice (.odt)** ou en
> **Markdown (.md)**.
> Export PDF mis en pages par Text Machine lui-même (avec Typst), le même
> sur Mac, Windows et Linux ; impression à part.
>
> **Nouveau :** interface inspirée de Google Docs (menus Fichier, Édition,
> Affichage, Insertion, Format, Outils ; barre d'outils ; panneau de
> gauche). **Onglets et sous-onglets** (trois niveaux), chacun avec son
> contenu et son plan. **Styles de paragraphe modifiables** (Texte normal,
> Titre, Titre 1 à 3 : police, taille, gras, couleur, interligne,
> espacements), « mettre à jour selon la sélection » et styles par défaut.
> Affichage **en pages ou sans pagination**, zoom, **nombre de mots et de
> signes** (avec ou sans espaces, pour la sélection, l'onglet ou tout le
> document), majuscules/minuscules, date du jour.
>
> **Polices :** la liste montre « Mes polices » : celles importées (fichiers
> .ttf, .otf, .ttc ou un dossier entier, gardés par Text Machine) et celles
> de l'ordinateur marquées d'une étoile. Les autres polices du Mac
> s'affichent sur demande ou par la recherche. Chaque famille donne accès à
> ses graisses et italiques (Light, Medium, SemiBold…), polices variables
> comprises. Le PDF contient les polices utilisées. Un fichier Word cite le
> nom de la police (« Lexend Light ») : sur un autre ordinateur, il faut
> qu'elle y soit installée.
>
> **Styles personnalisés :** en plus des styles intégrés, on peut créer,
> renommer et supprimer ses propres styles de paragraphe (« Dialogue »…) et
> de caractère (« Terme étranger »…). Un style règle police, graisse,
> taille, couleur, surlignage, italique, souligné, barré, petites capitales,
> exposant/indice, casse et espacement des lettres ; un style de paragraphe
> règle aussi alignement, interligne, espacements et retraits. Ils
> deviennent de vrais styles Word (sauf petites capitales et casse
> minuscule/initiales, que Word ne garde pas dans ce format).
>
> Les onglets sont gardés dans les fichiers Word (chaque onglet commence
> par un titre de style « TM Onglet ») et Markdown (un commentaire invisible
> avant le titre de l'onglet) : ils sont retrouvés à la réouverture. Les
> styles sont écrits dans les styles Word ; le Markdown ne les garde pas.
>
> **Relecture et correction :**
> - **Notes de bas de page** (Insertion > Note de bas de page, ⌥⌘F) : le
>   numéro dans le texte, la note en bas de sa page, modifiable sur place
>   (à la fin du document sans pagination). Vraies notes Word ; `[^1]` en
>   Markdown.
> - **En-tête et pied de page** (Insertion, ou Fichier > Mise en page) :
>   le même texte en haut et en bas de chaque page, à écrire directement
>   dans la marge ; le numéro de page vient sous le pied de page. Option
>   « Rien sur la première page » pour une page de titre. Vrais en-têtes et
>   pieds de page dans Word, et dans le PDF.
> - **Table des matières** (Insertion) : les Titres 1 à 3 de l'onglet,
>   avec leurs numéros de page, mise à jour toute seule ; un clic y amène.
>   Dans Word, c'est un vrai sommaire (clic droit > Mettre à jour).
> - **Mode suggestion** (menu en haut à droite de la barre d'outils, ou
>   ⌥⇧⌘X) : le texte ajouté est souligné en vert, le texte retiré reste
>   barré en rouge. Chaque suggestion s'accepte ou se refuse dans une bulle,
>   ou toutes d'un coup (Outils > Suggestions). Dans Word, ce sont des
>   « modifications suivies » ; en Markdown, `{++ajout++}` et `{--retrait--}`.
>   Seul le texte est suivi (pas la mise en forme).
> - **Versions et comparaison côte à côte** (Fichier > Versions, ou
>   Outils > Comparer avec l'original) : on fige une version du document,
>   puis on corrige ; la version figée s'affiche à gauche, le texte en cours à
>   droite, et les différences sont surlignées pendant la frappe (rouge :
>   retiré, vert : ajouté). On peut aussi comparer avec un autre fichier, et
>   restaurer une version. Chaque côté affiche ses mots et signes (avec
>   l'écart), et ↑ ↓ mènent d'une différence à l'autre.
>   Deux affichages : « Corrections sur l'original » (par défaut : le texte
>   en cours reste propre à droite, et toutes les corrections, retraits
>   barrés et ajouts en couleur, s'affichent sur l'original à gauche) ou
>   « Surlignage des deux côtés ». Les suggestions déjà présentes dans
>   l'original comptent comme acceptées : il s'affiche sans couleur tant
>   que rien n'a changé. Un nouveau document repart sans versions.
>   Le bouton « Couleurs… » permet d'afficher les corrections sans couleur
>   (retraits barrés, ajouts soulignés) ou de choisir leurs couleurs. Un
>   retour à la ligne ajouté apparaît sur l'original sous la forme ¶, suivi
>   d'un vrai passage à la ligne.
> - **Niveaux de révision** (Outils > Suggestions, comme Scrivener) : cinq
>   couleurs, pour distinguer les passes de correction ; on accepte ou
>   refuse un niveau entier. Dans Word, le niveau est ajouté au nom de
>   l'auteur (« Moi · révision 2 »).
> - **Réorganiser les onglets** par glisser-déposer dans le panneau de
>   gauche (en haut d'une ligne : avant ; en bas : après ; au milieu : comme
>   sous-onglet). L'ordre du document exporté suit. Les versions sont gardées par Text Machine (pas
>   dans le fichier Word), et suivent le document s'il est renommé avec
>   « Enregistrer sous ».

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
│   └── tm-io-odt/        Lecture et écriture LibreOffice (.odt)
└── app/
    ├── index.html        La fenêtre : barre d'outils, page, barre d'état
    ├── src/              Le code de l'éditeur web (TypeScript)
    └── src-tauri/        La coquille Tauri qui relie l'éditeur au cœur Rust
```

Le plan complet (fonctionnalités prévues, architecture, étapes) est dans le
document « Text Machine : fonctionnalités et structure du projet ».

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

Text Machine sait ouvrir les fichiers **.docx** et **.md** d'un double-clic.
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

- Les documents sont enregistrés en Word (.docx) ou Markdown ; le format
  interne `.tmd` ne sert plus qu'au brouillon (et aux anciens fichiers).
- Nom définitif de l'application.
- Licence.
