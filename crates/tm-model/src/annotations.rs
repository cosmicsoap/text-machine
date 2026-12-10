//! Notes de travail (comme les « annotations » de Scrivener) : du texte que
//! l'on garde pour soi dans le document (« vérifier cette date », une idée
//! de scène…). Il porte la marque [`Mark::Annotation`].
//!
//! Règle : une note n'est **jamais** dans ce qui sort du document, sauf si
//! on le demande. Les exports, le PDF et l'impression appellent
//! [`Document::without_annotations`] ; avec l'option « inclure les notes »,
//! ils appellent [`Document::annotations_as_text`], qui en fait du texte
//! ordinaire. L'enregistrement du fichier, lui, garde les notes.

use crate::{Block, Document, Inline, Mark};

/// Ce morceau de texte est-il une note de travail ?
pub fn is_note(marks: &[Mark]) -> bool {
    marks.iter().any(|m| matches!(m, Mark::Annotation))
}

impl Document {
    /// Le document contient-il au moins une note de travail ?
    pub fn has_annotations(&self) -> bool {
        fn any(blocks: &[Block]) -> bool {
            blocks.iter().any(|b| match inlines(b) {
                Some(content) => content
                    .iter()
                    .any(|i| matches!(i, Inline::Text { marks, .. } if is_note(marks))),
                None => children(b).is_some_and(|c| any(c)),
            })
        }
        any(&self.content)
    }

    /// Le document sans ses notes de travail. Un paragraphe qui n'était
    /// fait que de notes disparaît entièrement (pas de ligne vide).
    pub fn without_annotations(&self) -> Document {
        let mut doc = self.clone();
        doc.content = strip_blocks(doc.content);
        doc
    }

    /// Le document où les notes de travail deviennent du texte ordinaire.
    pub fn annotations_as_text(&self) -> Document {
        let mut doc = self.clone();
        unmark_blocks(&mut doc.content);
        doc
    }
}

fn inlines(block: &Block) -> Option<&Vec<Inline>> {
    match block {
        Block::Paragraph { content, .. }
        | Block::Heading { content, .. }
        | Block::CodeBlock { content, .. } => Some(content),
        _ => None,
    }
}

fn children(block: &Block) -> Option<&Vec<Block>> {
    match block {
        Block::Blockquote { content }
        | Block::BulletList { content }
        | Block::OrderedList { content, .. }
        | Block::ListItem { content }
        | Block::TaskList { content }
        | Block::TaskItem { content, .. }
        | Block::Table { content }
        | Block::TableRow { content }
        | Block::TableCell { content, .. }
        | Block::TableHeader { content, .. } => Some(content),
        _ => None,
    }
}

/// Retire les notes d'une suite de blocs ; renvoie les blocs qui restent.
fn strip_blocks(blocks: Vec<Block>) -> Vec<Block> {
    blocks.into_iter().filter_map(strip_block).collect()
}

/// Un bloc sans ses notes, ou `None` s'il ne reste rien.
fn strip_block(block: Block) -> Option<Block> {
    match block {
        Block::Paragraph { attrs, content } => {
            strip_inlines(content).map(|content| Block::Paragraph { attrs, content })
        }
        Block::Heading { attrs, content } => {
            strip_inlines(content).map(|content| Block::Heading { attrs, content })
        }
        Block::CodeBlock { attrs, content } => {
            strip_inlines(content).map(|content| Block::CodeBlock { attrs, content })
        }
        // Une citation, une liste ou un élément de liste vides disparaissent.
        Block::Blockquote { content } => {
            non_empty(strip_blocks(content)).map(|content| Block::Blockquote { content })
        }
        Block::BulletList { content } => {
            non_empty(strip_blocks(content)).map(|content| Block::BulletList { content })
        }
        Block::OrderedList { attrs, content } => {
            non_empty(strip_blocks(content)).map(|content| Block::OrderedList { attrs, content })
        }
        Block::TaskList { content } => {
            non_empty(strip_blocks(content)).map(|content| Block::TaskList { content })
        }
        Block::ListItem { content } => {
            non_empty(strip_blocks(content)).map(|content| Block::ListItem { content })
        }
        Block::TaskItem { attrs, content } => {
            non_empty(strip_blocks(content)).map(|content| Block::TaskItem { attrs, content })
        }
        // Un tableau garde sa forme : une case vidée reçoit un paragraphe vide.
        Block::Table { content } => Some(Block::Table {
            content: content.into_iter().filter_map(strip_block).collect(),
        }),
        Block::TableRow { content } => Some(Block::TableRow {
            content: content.into_iter().filter_map(strip_block).collect(),
        }),
        Block::TableCell { attrs, content } => Some(Block::TableCell {
            attrs,
            content: cell(strip_blocks(content)),
        }),
        Block::TableHeader { attrs, content } => Some(Block::TableHeader {
            attrs,
            content: cell(strip_blocks(content)),
        }),
        other => Some(other),
    }
}

fn non_empty(blocks: Vec<Block>) -> Option<Vec<Block>> {
    (!blocks.is_empty()).then_some(blocks)
}

fn cell(blocks: Vec<Block>) -> Vec<Block> {
    if blocks.is_empty() {
        vec![Block::Paragraph {
            attrs: Default::default(),
            content: Vec::new(),
        }]
    } else {
        blocks
    }
}

/// Le texte d'un paragraphe sans ses notes. `None` si le paragraphe n'avait
/// que des notes (il disparaît). Les espaces doublés par le retrait d'une
/// note sont réduits à un seul.
fn strip_inlines(content: Vec<Inline>) -> Option<Vec<Inline>> {
    if !content
        .iter()
        .any(|i| matches!(i, Inline::Text { marks, .. } if is_note(marks)))
    {
        return Some(content);
    }
    let mut kept: Vec<Inline> = Vec::new();
    let mut after_note = false;
    for inline in content {
        match inline {
            Inline::Text { marks, .. } if is_note(&marks) => after_note = true,
            Inline::Text { mut text, marks } => {
                if after_note {
                    let before_ends_blank = match kept.last() {
                        None | Some(Inline::HardBreak) => true,
                        Some(Inline::Text { text, .. }) => text.ends_with(char::is_whitespace),
                        Some(Inline::Footnote { .. }) => false,
                    };
                    if before_ends_blank {
                        text = text.trim_start().to_string();
                    }
                }
                after_note = false;
                if !text.is_empty() {
                    kept.push(Inline::Text { text, marks });
                }
            }
            other => {
                after_note = false;
                kept.push(other);
            }
        }
    }
    // Pas d'espace laissé en fin de paragraphe par une note retirée.
    if let Some(Inline::Text { text, .. }) = kept.last_mut() {
        let trimmed = text.trim_end().len();
        text.truncate(trimmed);
        if text.is_empty() {
            kept.pop();
        }
    }
    let has_text = kept.iter().any(|i| match i {
        Inline::Text { text, .. } => !text.trim().is_empty(),
        Inline::Footnote { .. } => true,
        Inline::HardBreak => false,
    });
    has_text.then_some(kept)
}

fn unmark_blocks(blocks: &mut [Block]) {
    for block in blocks {
        match block {
            Block::Paragraph { content, .. }
            | Block::Heading { content, .. }
            | Block::CodeBlock { content, .. } => {
                for inline in content {
                    if let Inline::Text { marks, .. } = inline {
                        marks.retain(|m| !matches!(m, Mark::Annotation));
                    }
                }
            }
            Block::Blockquote { content }
            | Block::BulletList { content }
            | Block::OrderedList { content, .. }
            | Block::ListItem { content }
            | Block::TaskList { content }
            | Block::TaskItem { content, .. }
            | Block::Table { content }
            | Block::TableRow { content }
            | Block::TableCell { content, .. }
            | Block::TableHeader { content, .. } => unmark_blocks(content),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> Inline {
        Inline::Text {
            text: text.into(),
            marks: vec![Mark::Annotation],
        }
    }

    fn para(content: Vec<Inline>) -> Block {
        Block::Paragraph {
            attrs: Default::default(),
            content,
        }
    }

    #[test]
    fn le_json_de_tiptap_est_compris() {
        let doc = Document::from_json(
            r#"{"type":"doc","content":[{"type":"paragraph","content":[
                {"type":"text","text":"Il pleut. "},
                {"type":"text","text":"vérifier la météo","marks":[{"type":"annotation"}]}
            ]}]}"#,
        )
        .unwrap();
        assert!(doc.has_annotations());
        assert!(doc.to_json().unwrap().contains(r#"{"type":"annotation"}"#));
    }

    #[test]
    fn les_notes_disparaissent_sans_laisser_de_trou() {
        let doc = Document::new(vec![
            para(vec![
                Inline::text("Il pleut. "),
                note("vérifier"),
                Inline::text(" Elle sort."),
            ]),
            para(vec![note("Idée de scène : la gare.")]),
            para(vec![Inline::text("Fin.")]),
        ]);
        let out = doc.without_annotations();
        assert_eq!(out.plain_text(), "Il pleut. Elle sort.\nFin.\n");
        assert!(!out.has_annotations());
        // Le texte original n'est pas touché.
        assert!(doc.has_annotations());
    }

    #[test]
    fn le_nombre_de_mots_ignore_les_notes() {
        let doc = Document::new(vec![para(vec![
            Inline::text("Deux mots "),
            note("et trois autres"),
        ])]);
        assert_eq!(doc.word_count(), 2);
        assert_eq!(doc.annotations_as_text().word_count(), 5);
    }

    #[test]
    fn une_liste_de_notes_disparait_mais_un_tableau_garde_sa_forme() {
        let doc = Document::new(vec![
            Block::BulletList {
                content: vec![Block::ListItem {
                    content: vec![para(vec![note("à faire")])],
                }],
            },
            Block::Table {
                content: vec![Block::TableRow {
                    content: vec![Block::TableCell {
                        attrs: Default::default(),
                        content: vec![para(vec![note("case")])],
                    }],
                }],
            },
        ]);
        let out = doc.without_annotations();
        assert_eq!(out.content.len(), 1);
        let Block::Table { content } = &out.content[0] else {
            panic!("tableau attendu");
        };
        let Block::TableRow { content } = &content[0] else {
            panic!()
        };
        let Block::TableCell { content, .. } = &content[0] else {
            panic!()
        };
        assert_eq!(content.len(), 1);
    }
}
