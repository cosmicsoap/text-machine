# Le compagnon et la surcouche jeu — fiche de conception

> Statut : **brouillon à valider**. Rien n'est encore construit.
> Date : 28 novembre 2026.

## 1. L'idée en une phrase

Écrire chaque jour fait gagner des points à un petit chat kawaii qui grandit,
se déguise, change l'habillage de l'application, et te fait découvrir peu à peu
l'histoire cachée derrière la « machine à texte ».

## 2. La règle d'or : l'outil et la surcouche

| L'outil (jamais touché) | La surcouche jeu (facultative) |
|---|---|
| Le logiciel, ses menus, ses fonctions | Le compagnon et ses accessoires |
| Le texte de tes documents | Les points, objectifs et séries |
| Les fichiers, l'impression, le PDF | Le skin de l'interface |
| | Les quêtes et l'histoire |

- Un seul interrupteur (**Affichage > Surcouche jeu**) active ou coupe toute la surcouche.
- Elle est **désactivée par défaut** : on la propose une fois, au premier lancement après la mise à jour.
- Le mode sans distraction et le plein écran cachent le compagnon.
- Rien de payant ne change l'outil. On ne vend jamais de points, de séries ni d'avance dans l'histoire.

## 3. Ce qui compte comme « écrire »

- Seuls les **mots tapés** comptent, tous documents confondus.
- Le copier-coller, l'import et la suppression ne rapportent rien.
- Les mots effacés dans la même minute ne comptent pas (pour éviter de taper puis effacer).
- Un « jour d'écriture » = au moins **50 mots tapés** dans la journée (heure locale).

## 4. Les deux compteurs

- **L'expérience (XP)** : ne baisse jamais. Elle fait grandir le compagnon et avancer l'histoire.
- **Les croquettes** : une monnaie gagnée en même temps que l'XP, à dépenser dans la boutique (accessoires gratuits à débloquer).

Chaque point gagné donne autant d'XP que de croquettes.

## 5. Les objectifs

### Objectifs prédéfinis (fournis par l'app)

| Taille | Exemples | Points |
|---|---|---|
| **Petit** (quotidien) | 200 mots aujourd'hui · 15 min d'écriture · ouvrir un document et écrire une phrase | 10 |
| **Moyen** (semaine / chapitre) | 5 jours d'écriture cette semaine · 2 000 mots dans la semaine · atteindre l'objectif de mots d'un onglet | 50 |
| **Gros** (projet) | 10 000 mots sur un document · terminer un manuscrit · 30 jours d'écriture | 200 |

Chaque jour, l'app propose 3 petits objectifs ; les moyens et gros restent ouverts jusqu'à ce qu'ils soient atteints.

### Objectifs personnels

- Tu peux en ajouter : un nom, un type (mots, jours, temps, onglet terminé), une cible, une taille (petit / moyen / gros) qui fixe les points.
- Un objectif peut viser **tous les documents**, **un document** ou **un onglet** (lien avec l'idée « objectif de mots par onglet »).

## 6. Les séries (jours d'affilée)

- Bonus quotidien : +2 points par jour consécutif, **plafonné à +20**.
- Paliers fêtés : 7, 30, 100 et 365 jours (animation + accessoire).
- **2 jours de repos par semaine** ne cassent pas la série.
- Si tu sautes plus longtemps : **aucune punition**. Le chat fait la sieste, tu ne perds ni points ni accessoires ; seule la série repart à zéro.

## 7. Le compagnon

### Étapes de croissance (selon l'XP)

| Étape | XP | Ce qui change |
|---|---|---|
| Chaton | 0 | petit, dort beaucoup |
| Jeune chat | 300 | joue avec le curseur |
| Chat adulte | 1 500 | s'installe sur la page |
| Chat sage | 5 000 | lunettes, lit par-dessus ton épaule |
| Chat légendaire | 15 000 | aura discrète, nouvelle réplique |

(Repères : 1 mois d'écriture régulière ≈ 600 à 900 XP.)

### Ce qu'il fait

- Il vit dans **un coin de la fenêtre**, petit (environ 64 px), animé : il ronronne quand tu écris, s'étire quand un objectif est atteint, dort quand tu ne tapes plus.
- On peut le **déplacer** (4 coins) ou le **masquer** d'un clic.
- Un clic sur lui ouvre le **panneau « Mon compagnon »** : points, objectifs du jour, série, garde-robe, boutique, histoire.
- Il ne bloque jamais l'écriture : pas de fenêtre surgissante, juste de petites bulles qui disparaissent seules.

### Garde-robe et boutique

- Accessoires (chapeaux, lunettes, écharpes), objets (coussin, plantes, tasse) et décor de son coin.
- Ceux de base s'achètent avec les croquettes.
- On peut **changer de compagnon** parmi ceux débloqués ; chacun garde ses accessoires.

## 8. Les skins

- Un skin change **l'interface seulement** : couleurs des barres et menus, police de l'interface, fond autour de la page, petits décors.
- Il ne change **jamais** le texte du document, ni les fichiers, ni l'impression.
- Chaque compagnon a son skin assorti (on peut les dissocier).
- Il s'appuie sur le système de thème existant (clair / sombre) : chaque skin existe en version claire et sombre.

## 9. L'histoire derrière la machine

- Une histoire à **embranchements**, façon « livre dont vous êtes le héros », sur le secret de la machine à texte.
- Elle est découpée en **fragments** (courts textes illustrés avec ton compagnon).
- Un fragment se débloque par l'XP : plus tu écris, plus tu découvres.
- À certains fragments, tu **choisis** une voie ; d'autres fragments s'ouvrent selon ce choix. On peut revenir en arrière pour explorer une autre branche.
- **Quêtes** facultatives : 2 à 4 objectifs qui débloquent un fragment spécial ou une récompense. Sans limite de temps, sans échec possible.
- L'histoire est la même pour tout le monde (écrite à l'avance), incluse dans l'app, lisible hors ligne.

## 10. Ce qui se vend (plus tard)

- **Gratuit** : le chat, ses 5 étapes, les accessoires de base, 2 skins, la première histoire.
- **Packs payants** : un nouveau compagnon + son skin assorti + ses accessoires, et parfois une nouvelle histoire.
- **Achat** : sur le site web ; tu reçois une **clé**, tu la colles dans l'app (**Aide > Activer un pack**), et le pack se débloque pour toujours, même sans internet.
- La clé est vérifiée dans l'app (signature numérique), sans compte ni connexion.
- Hors sujet pour l'instant : le site, le paiement, le prix des packs.

## 11. Où sont gardées les données

- **Sur ton ordinateur seulement**, dans les données de l'app (pas dans les documents).
- Un seul profil par utilisateur de l'ordinateur.
- Les documents ne contiennent rien de la surcouche : on peut les partager sans rien révéler.
- Bouton « Exporter / importer ma progression » pour changer d'ordinateur.

## 12. Étapes de construction proposées

1. Compteur de mots tapés + jours d'écriture + série (invisible, juste les chiffres).
2. Objectifs prédéfinis et personnels, points, panneau « Mon compagnon ».
3. Le chat animé dans le coin, ses étapes, l'interrupteur de surcouche.
4. Garde-robe, boutique en croquettes, skins gratuits.
5. L'histoire à embranchements et les quêtes.
6. Clés de packs (prêt pour la vente quand le site existera).

## 13. Questions encore ouvertes

- Le nom du chat de base (et peut-on le renommer ? — proposé : oui).
- Qui dessine le chat : dessins faits à la main, ou on commence avec des formes simples en attendant ?
- Les grandes lignes de l'histoire (le « secret » de la machine).
