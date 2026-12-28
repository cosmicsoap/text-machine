//! Post-it : notes courtes de même format, disposées en grille dans un onglet
//! dédié.
//!
//! Un bloc [`Block::PostitBoard`](crate::Block::PostitBoard) contient des
//! [`Block::Postit`](crate::Block::Postit), limités à du texte simple, des
//! retours à la ligne et [`MAX_POSTIT_CHARS`] signes.
//!
//! Chaque format a sa représentation (paragraphes surlignés dans Word,
//! commentaires dans Markdown, grille dans le PDF) ; [`group_postits`]
//! reconstitue le tableau à la lecture.

use serde::{Deserialize, Serialize};

use crate::{Block, Inline};

/// Longueur maximale d'un post-it, espaces comprises (identique à celle de
/// `app/src/extensions/postits.ts`).
pub const MAX_POSTIT_CHARS: usize = 200;

/// Couleurs disponibles (nom, valeur) ; la première est celle par défaut. Mêmes
/// noms que dans l'éditeur.
pub const POSTIT_COLORS: [(&str, &str); 7] = [
    ("jaune", "#fff475"),
    ("orange", "#fbbc04"),
    ("rose", "#fdcfe8"),
    ("vert", "#ccff90"),
    ("bleu", "#aecbfa"),
    ("violet", "#d7aefb"),
    ("gris", "#e8eaed"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostitAttrs {
    /// Nom de la couleur (`jaune`, `rose`…, voir [`POSTIT_COLORS`]).
    #[serde(default = "default_color")]
    pub color: String,
}

impl Default for PostitAttrs {
    fn default() -> Self {
        Self {
            color: default_color(),
        }
    }
}

fn default_color() -> String {
    POSTIT_COLORS[0].0.to_string()
}

/// Couleur d'un post-it en `#rrggbb` (jaune si le nom est inconnu).
pub fn postit_hex(color: &str) -> &'static str {
    POSTIT_COLORS
        .iter()
        .find(|(name, _)| *name == color)
        .map(|(_, hex)| *hex)
        .unwrap_or(POSTIT_COLORS[0].1)
}

/// Nom de la couleur la plus proche de `#rrggbb`, pour la lecture d'un fichier
/// Word.
pub fn nearest_postit_color(hex: &str) -> String {
    let rgb = |h: &str| -> Option<(i32, i32, i32)> {
        let h = h.trim().trim_start_matches('#');
        if h.len() != 6 {
            return None;
        }
        let n = |i: usize| i32::from_str_radix(&h[i..i + 2], 16).ok();
        Some((n(0)?, n(2)?, n(4)?))
    };
    let Some((r, g, b)) = rgb(hex) else {
        return default_color();
    };
    POSTIT_COLORS
        .iter()
        .min_by_key(|(_, h)| {
            let (r2, g2, b2) = rgb(h).unwrap_or_default();
            (r - r2).pow(2) + (g - g2).pow(2) + (b - b2).pow(2)
        })
        .map(|(name, _)| name.to_string())
        .unwrap_or_else(default_color)
}

/// Texte d'un post-it (retours à la ligne en `
/// `).
pub fn postit_text(content: &[Inline]) -> String {
    let mut out = String::new();
    for inline in content {
        match inline {
            Inline::Text { text, .. } => out.push_str(text),
            Inline::HardBreak => out.push('\n'),
            Inline::Footnote { .. } => {}
        }
    }
    out
}

/// Contenu d'un post-it à partir de son texte : `
/// ` devient un retour à la ligne, et le texte est tronqué à
/// [`MAX_POSTIT_CHARS`] signes.
pub fn postit_content(text: &str) -> Vec<Inline> {
    let text: String = text.chars().take(MAX_POSTIT_CHARS).collect();
    let mut out = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push(Inline::HardBreak);
        }
        if !line.is_empty() {
            out.push(Inline::Text {
                text: line.to_string(),
                marks: Vec::new(),
            });
        }
    }
    out
}

/// Réunit les post-it consécutifs en un tableau, à la lecture d'un fichier Word
/// ou Markdown.
pub fn group_postits(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    for block in blocks {
        if matches!(block, Block::Postit { .. }) {
            if let Some(Block::PostitBoard { content }) = out.last_mut() {
                content.push(block);
                continue;
            }
            out.push(Block::PostitBoard {
                content: vec![block],
            });
        } else {
            out.push(block);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn postit(text: &str) -> Block {
        Block::Postit {
            attrs: PostitAttrs::default(),
            content: postit_content(text),
        }
    }

    #[test]
    fn regroupe_les_postits_voisins() {
        let blocks = vec![
            Block::paragraph("avant"),
            postit("un"),
            postit("deux"),
            Block::paragraph("après"),
            postit("trois"),
        ];
        let out = group_postits(blocks);
        assert_eq!(out.len(), 4);
        assert!(matches!(&out[1], Block::PostitBoard { content } if content.len() == 2));
        assert!(matches!(&out[3], Block::PostitBoard { content } if content.len() == 1));
    }

    #[test]
    fn texte_et_retours_a_la_ligne() {
        let content = postit_content("ligne 1\nligne 2");
        assert_eq!(content.len(), 3);
        assert_eq!(postit_text(&content), "ligne 1\nligne 2");
        let long = "a".repeat(500);
        assert_eq!(postit_text(&postit_content(&long)).len(), MAX_POSTIT_CHARS);
    }

    #[test]
    fn couleur_la_plus_proche() {
        assert_eq!(nearest_postit_color("#AECBFA"), "bleu");
        assert_eq!(nearest_postit_color("FFF470"), "jaune");
        assert_eq!(nearest_postit_color("n'importe quoi"), "jaune");
        assert_eq!(postit_hex("inconnue"), "#fff475");
    }

    #[test]
    fn json_comme_tiptap() {
        let json = r#"{"type":"doc","content":[{"type":"postitBoard","content":[
            {"type":"postit","attrs":{"color":"rose"},"content":[{"type":"text","text":"Idée"}]},
            {"type":"postit"}]}]}"#;
        let doc = crate::Document::from_json(json).unwrap();
        let Block::PostitBoard { content } = &doc.content[0] else {
            panic!("pas de tableau")
        };
        assert!(matches!(&content[0], Block::Postit { attrs, .. } if attrs.color == "rose"));
        assert!(matches!(&content[1], Block::Postit { attrs, .. } if attrs.color == "jaune"));
        assert_eq!(doc.plain_text(), "Idée\n\n");
        let back = crate::Document::from_json(&doc.to_json().unwrap()).unwrap();
        assert_eq!(back, doc);
    }
}
