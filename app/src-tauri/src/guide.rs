//! Guide intégré (Aide > Guide de Typing Machine), construit à partir de
//! Markdown.
//!
//! - `docs/guide.md` : présentation et ses sous-onglets.
//! - `CHANGELOG.md` : onglet « Nouveautés ».
//! - Sous-onglet « Licences » : textes fournis par les crates.
//!
//! Ces fichiers sont inclus à la compilation : le guide n'est ni lu ni écrit
//! sur le disque.

use tm_io_native::NativeFile;
use tm_model::{PageSetup, StyleSheet};

const GUIDE: &str = include_str!("../../../docs/guide.md");
const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// Titre de l'onglet des nouveautés, ouvert après une mise à jour.
pub const NEWS_TAB: &str = "Nouveautés";

/// Guide complet en Markdown, pour la version `version`.
pub fn markdown(version: &str) -> String {
    // Le titre « # Nouveautés » du fichier est remplacé par celui de l'onglet.
    let changelog = CHANGELOG
        .trim_start()
        .strip_prefix("# ")
        .and_then(|rest| rest.split_once('\n'))
        .map_or(CHANGELOG, |(_, body)| body);
    format!(
        "{}\n\n{}\n\n<!-- typing-machine:onglet niveau=1 -->\n# {NEWS_TAB}\n\n\
         # Nouveautés de Typing Machine\n\nVous utilisez la version **{version}** de Typing Machine.\n\n{}",
        GUIDE.trim_end(),
        licences(),
        changelog.trim()
    )
}

/// Sous-onglet « Licences » : texte complet des licences des logiciels et
/// polices inclus, obligatoire pour les redistribuer.
fn licences() -> String {
    let mut md = String::from(
        "<!-- typing-machine:onglet niveau=2 -->\n## Licences\n\n\
         Typing Machine inclut ces logiciels et polices libres :\n\n",
    );
    // Typst et sa police, puis les modules téléchargés (dictée, correcteur).
    let toutes = tm_export_pdf::LICENCES.iter().chain(tm_dictee::LICENCES).chain(tm_correcteur::LICENCES);
    for (name, summary, _) in toutes.clone() {
        md.push_str(&format!("- **{name}** : {summary}\n"));
    }
    for (name, _, text) in toutes {
        md.push_str(&format!("\n## {name}\n\n~~~~\n{}\n~~~~\n", text.trim_end()));
    }
    md
}

pub fn document(version: &str) -> NativeFile {
    NativeFile::from_flat(
        tm_io_markdown::import(&markdown(version)),
        PageSetup::default(),
        StyleSheet::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_avec_sous_onglets_puis_nouveautes() {
        let file = document("1.2.3");
        let titles: Vec<&str> = file.tabs.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Présentation", NEWS_TAB]);
        let presentation = &file.tabs[0];
        assert!(presentation.children.len() >= 8, "{:?}", presentation.children.len());
        assert!(presentation.children.iter().any(|t| t.title == "Relecture"));
        assert!(presentation.children.iter().any(|t| t.title == "Licences"));
        let licences = serde_json::to_string(&presentation.children.iter().find(|t| t.title == "Licences").unwrap().document).unwrap();
        assert!(licences.contains("NVIDIA") && licences.contains("CC-BY-4.0"), "{licences}");
        let news = serde_json::to_string(&file.tabs[1].document).unwrap();
        assert!(news.contains("1.2.3"), "{news}");
        assert!(news.contains("novembre 2026"), "{news}");
    }

    /// Sous Windows, git peut extraire les fichiers avec des fins de ligne
    /// \r\n : le découpage doit être identique.
    #[test]
    fn fins_de_ligne_windows() {
        let md = markdown("1").replace('\n', "\r\n");
        let file = NativeFile::from_flat(
            tm_io_markdown::import(&md),
            PageSetup::default(),
            StyleSheet::default(),
        );
        let titles: Vec<&str> = file.tabs.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Présentation", NEWS_TAB]);
    }
}
