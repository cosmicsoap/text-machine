# Consignes pour Claude

- L'utilisateur écrit en français, débutant : messages, commits, PR et textes de l'interface en français simple.
- **À chaque changement visible**, ajouter une ligne à `CHANGELOG.md` sous la date du jour (format « ## 23 novembre 2026 », le plus récent en haut). Ce fichier devient l'onglet « Nouveautés » du guide intégré, qui s'ouvre après chaque mise à jour.
- Tout texte visible de l'interface s'écrit en français dans `t("…")` (ou `tp(n, "…", "…")` pour un pluriel, voir `app/src/i18n.ts`) et se traduit dans chaque fichier `app/src/locales/*.json` ; `npm run test:i18n` (dossier `app`) liste ce qui manque.
- Une nouvelle fonctionnalité se décrit aussi dans `docs/guide.md` (guide intégré, Aide > Guide de Text Machine), dans le sous-onglet qui convient. Les onglets y sont marqués `<!-- text-machine:onglet niveau=N -->` suivi d'un titre.
