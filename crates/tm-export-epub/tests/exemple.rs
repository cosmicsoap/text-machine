//! Un livre d'essai avec un peu de tout (onglets, titres, listes, tableau,
//! notes, image, post-it…). Avec `TM_EPUB_SORTIE=chemin.epub`, il est écrit
//! sur le disque, pour le vérifier avec EPUBCheck (l'outil officiel).

use tm_export_epub::{export, identifiant, maintenant, Livre};
use tm_model::{Document, StyleSheet, Tab};

const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

fn doc(json: serde_json::Value) -> Document {
    serde_json::from_value(json).unwrap()
}

#[test]
fn livre_d_essai() {
    let mut premier = Tab::new(
        "Première partie",
        doc(serde_json::json!({"type": "doc", "content": [
            {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Chapitre un"}]},
            {"type": "paragraph", "attrs": {"textAlign": "justify"}, "content": [
                {"type": "text", "text": "Il était une fois "},
                {"type": "text", "text": "une île", "marks": [{"type": "italic"}]},
                {"type": "text", "text": ", voir "},
                {"type": "text", "text": "le chapitre deux", "marks": [{"type": "link", "attrs": {"href": "#Chapitre deux"}}]},
                {"type": "footnote", "attrs": {"id": "a", "content": "Une note."}},
                {"type": "text", "text": " et "},
                {"type": "text", "text": "une étiquette", "marks": [{"type": "link", "attrs": {"href": "https://exemple.org", "chip": "#1a73e8"}}]},
                {"type": "text", "text": "."}
            ]},
            {"type": "paragraph"},
            {"type": "bulletList", "content": [
                {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "un"}]}]},
                {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "deux"}]},
                    {"type": "orderedList", "attrs": {"start": 3}, "content": [
                        {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "trois"}]}]}]}]}
            ]},
            {"type": "taskList", "content": [
                {"type": "taskItem", "attrs": {"checked": true}, "content": [{"type": "paragraph", "content": [{"type": "text", "text": "fait"}]}]}
            ]},
            {"type": "image", "attrs": {"src": PNG, "alt": "Un point", "width": 300.0}},
            {"type": "table", "content": [
                {"type": "tableRow", "content": [
                    {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1}, "content": [{"type": "paragraph", "content": [{"type": "text", "text": "A"}]}]},
                    {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1}, "content": [{"type": "paragraph", "content": [{"type": "text", "text": "B"}]}]}]},
                {"type": "tableRow", "content": [
                    {"type": "tableCell", "attrs": {"colspan": 2, "rowspan": 1}, "content": [{"type": "paragraph", "content": [{"type": "text", "text": "AB"}]}]}]}
            ]},
            {"type": "pageBreak"},
            {"type": "blockquote", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Citation"}]}]},
            {"type": "codeBlock", "attrs": {"language": null}, "content": [{"type": "text", "text": "x < 1 && y"}]},
            {"type": "horizontalRule"},
            {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Chapitre deux"}]},
            {"type": "heading", "attrs": {"level": 3}, "content": [{"type": "text", "text": "Une scène"}]},
            {"type": "paragraph", "content": [{"type": "text", "text": "Fin."}]}
        ]})),
    );
    premier.children.push(Tab::new(
        "Notes",
        doc(serde_json::json!({"type": "doc", "content": [
            {"type": "postitBoard", "content": [
                {"type": "postit", "attrs": {"color": "rose"}, "content": [{"type": "text", "text": "Idée"}]}]}
        ]})),
    ));
    let tabs = vec![
        premier,
        Tab::new(
            "Deuxième partie",
            Document::new(vec![tm_model::Block::paragraph("Suite")]),
        ),
    ];
    let id = identifiant("essai");
    let date = maintenant();
    let livre = Livre {
        titre: "Livre d'essai",
        auteur: "Camille",
        langue: "fr",
        identifiant: &id,
        date: &date,
    };
    let epub = export(&tabs, &StyleSheet::default(), &livre).unwrap();
    if let Ok(chemin) = std::env::var("TM_EPUB_SORTIE") {
        std::fs::write(chemin, &epub).unwrap();
    }
}
