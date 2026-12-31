//! Lecture et écriture Markdown et texte brut.
//!
//! - Éléments pris en charge : titres, paragraphes, gras, italique, barré,
//!   code, liens, listes (à puces, numérotées, cases à cocher), citations,
//!   blocs de code, tableaux (format GitHub), images, lignes horizontales.
//!   Lecture avec `pulldown-cmark`.
//! - Perdus à l'export : couleurs, polices, alignement, souligné…
//! - Notes de bas de page : `[^1]`.
//! - Suggestions (CriticMarkup) : `{++ajout++}` et `{--suppression--}`.
//! - Table des matières : liste de liens entre deux commentaires `<!--
//!   typing-machine:sommaire -->`, recalculée à l'ouverture.
//! - Front matter YAML : bloc de code de langage `front-matter`, réécrit à sa
//!   place.
//!
//! `import_with_source` conserve le texte d'origine de chaque bloc et
//! `export_with_source` réécrit à l'identique les blocs non modifiés (puces,
//! alignement des tableaux, callouts `> [!note]`, espaces…).

use std::cell::RefCell;
use std::collections::HashMap;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use tm_model::{
    Block, BlockStyle, CellAttrs, ChangeAttrs, CodeBlockAttrs, Document, FootnoteAttrs,
    HeadingAttrs, ImageAttrs, Inline, LinkAttrs, Mark, OrderedListAttrs, TabTitleAttrs,
    TaskItemAttrs,
};

const TOC_START: &str = "<!-- typing-machine:sommaire -->";
/// Langage du bloc de code contenant le front matter YAML.
pub const FRONT_MATTER: &str = "front-matter";
const TOC_END: &str = "<!-- /typing-machine:sommaire -->";
/// Titre d'un lien affiché en étiquette : `[texte](cible "étiquette #aecbfa")`.
const CHIP_TITLE: &str = "étiquette ";

thread_local! {
    /// Pendant un export : texte des notes, dans l'ordre des appels.
    static NOTES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Pendant un export : titres de chaque onglet (tables des matières).
    static HEADINGS: RefCell<Vec<Vec<(u8, String)>>> = const { RefCell::new(Vec::new()) };
    /// Pendant un export : puce des listes (`-`, `*` ou `+`, selon le fichier
    /// d'origine).
    static BULLET: RefCell<char> = const { RefCell::new('-') };
}

// --- Texte d'origine -----------------------------------------------------------

/// Source d'un fichier Markdown ouvert, pour réécrire à l'identique les blocs
/// inchangés (voir `export_with_source`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Source {
    /// Fragments du fichier, dans l'ordre : un par bloc de premier niveau.
    chunks: Vec<Chunk>,
    /// Fins de ligne Windows (`\r\n`) dans le fichier d'origine.
    crlf: bool,
    /// Puce la plus utilisée dans le fichier (`-`, `*` ou `+`).
    bullet: Option<char>,
}

#[derive(Debug, Clone, PartialEq)]
struct Chunk {
    /// Clé du bloc lu dans ce fragment (`None` : fragment non réutilisable,
    /// comme une note ou un marqueur d'onglet).
    key: Option<String>,
    /// Texte d'origine du fragment.
    text: String,
    /// Séparation avec le fragment suivant (lignes vides, définitions de
    /// liens…).
    gap_after: String,
}

/// Clé de comparaison d'un bloc, identique pour deux blocs identiques.
fn block_key(block: &Block) -> String {
    format!("{block:?}")
}

/// Sépare le front matter (`---` … `---` en début de fichier) du reste. Renvoie
/// son contenu YAML et la position de début du Markdown.
fn split_front_matter(text: &str) -> Option<(String, usize)> {
    let rest = text.strip_prefix("---\n")?;
    let mut pos = 4;
    let mut yaml = String::new();
    for line in rest.split_inclusive('\n') {
        pos += line.len();
        let bare = line.trim_end_matches('\n').trim_end();
        if bare == "---" || bare == "..." {
            return Some((yaml.trim_end_matches('\n').to_string(), pos));
        }
        yaml.push_str(line);
    }
    None
}

/// Puce la plus utilisée dans le texte.
fn main_bullet(text: &str) -> Option<char> {
    let mut counts = [0usize; 3];
    let mut in_code = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
        }
        if in_code {
            continue;
        }
        for (i, c) in ['-', '*', '+'].into_iter().enumerate() {
            let mut chars = t.chars();
            if chars.next() == Some(c) && chars.next() == Some(' ') && !t.starts_with("- - -") && !t.starts_with("* * *") {
                counts[i] += 1;
            }
        }
    }
    let (i, n) = counts.iter().enumerate().max_by_key(|(_, n)| **n)?;
    (*n > 0).then(|| ['-', '*', '+'][i])
}

// --- Export ------------------------------------------------------------------

/// Convertit un document en Markdown.
pub fn export(doc: &Document) -> String {
    export_with_source(doc, &Source::default())
}

/// Convertit un document en Markdown, en reprenant le texte d'origine des blocs
/// inchangés (voir `Source`).
pub fn export_with_source(doc: &Document, source: &Source) -> String {
    NOTES.with(|n| n.borrow_mut().clear());
    HEADINGS.with(|h| *h.borrow_mut() = tm_model::headings_by_tab(&doc.content));
    BULLET.with(|b| *b.borrow_mut() = source.bullet.unwrap_or('-'));
    let chunks = &source.chunks;
    let mut used = vec![false; chunks.len()];
    let mut out = String::new();
    // Fragment d'origine du dernier bloc écrit, s'il a été repris à
    // l'identique.
    let mut previous: Option<usize> = None;
    let mut section = 0;
    for (index, block) in doc.content.iter().enumerate() {
        if matches!(block, Block::TabTitle { .. }) {
            section += 1;
        }
        // Bloc correspondant dans le fichier d'origine ; priorité à celui qui
        // suit le précédent, pour distinguer des paragraphes identiques.
        let key = block_key(block);
        let fits = |j: usize| !used[j] && chunks[j].key.as_deref() == Some(key.as_str());
        let found = previous
            .map(|p| p + 1)
            .filter(|&j| j < chunks.len() && fits(j))
            .or_else(|| (0..chunks.len()).find(|&j| fits(j)));
        let md = match (found, block) {
            (Some(j), _) => {
                used[j] = true;
                Some(chunks[j].text.clone())
            }
            (None, Block::TableOfContents) => Some(toc_markdown(section)),
            (None, Block::CodeBlock { attrs, content })
                if index == 0 && attrs.language.as_deref() == Some(FRONT_MATTER) =>
            {
                Some(format!("---\n{}\n---", code_text(content)))
            }
            (None, other) => block_to_markdown(other),
        };
        let Some(md) = md else {
            continue;
        };
        if !out.is_empty() {
            match (previous, found) {
                (Some(p), Some(j)) if j == p + 1 => out.push_str(&chunks[p].gap_after),
                (Some(p), _) if !chunks[p].gap_after.trim().is_empty() => {
                    // Conserve les définitions de liens qui suivaient ce bloc.
                    out.push_str("\n\n");
                    out.push_str(chunks[p].gap_after.trim());
                    out.push_str("\n\n");
                }
                _ => out.push_str("\n\n"),
            }
        }
        out.push_str(&md);
        previous = found;
    }
    let notes = NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()));
    match previous {
        // Conserve la fin du fichier d'origine.
        Some(p) if notes.is_empty() && p + 1 == chunks.len() && !chunks[p].gap_after.is_empty() => {
            out.push_str(&chunks[p].gap_after)
        }
        Some(p) if !chunks[p].gap_after.trim().is_empty() => {
            out.push_str("\n\n");
            out.push_str(chunks[p].gap_after.trim());
        }
        _ => {}
    }
    for (i, note) in notes.iter().enumerate() {
        out.push_str(if i == 0 { "\n\n" } else { "\n" });
        let body = note.lines().map(escape).collect::<Vec<_>>().join("\n    ");
        out.push_str(&format!("[^{}]: {body}", i + 1));
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if source.crlf {
        out = out.replace('\n', "\r\n");
    }
    out
}

/// Texte d'un bloc de code.
fn code_text(content: &[Inline]) -> String {
    content
        .iter()
        .map(|i| match i {
            Inline::Text { text, .. } => text.as_str(),
            Inline::HardBreak => "\n",
            Inline::Footnote { .. } => "",
        })
        .collect()
}

/// Ancre d'un titre au format GitHub : minuscules, espaces remplacées par des
/// tirets.
pub fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

fn toc_markdown(section: usize) -> String {
    let headings = HEADINGS.with(|h| h.borrow().get(section).cloned().unwrap_or_default());
    let min = headings.iter().map(|(l, _)| *l).min().unwrap_or(1);
    let lines: Vec<String> = headings
        .iter()
        .map(|(level, text)| {
            format!(
                "{}- [{}](#{})",
                "  ".repeat((level - min) as usize),
                escape(text),
                slug(text)
            )
        })
        .collect();
    if lines.is_empty() {
        format!("{TOC_START}\n\n{TOC_END}")
    } else {
        format!("{TOC_START}\n\n{}\n\n{TOC_END}", lines.join("\n"))
    }
}

/// Convertit un document en texte brut (un paragraphe par ligne).
pub fn export_plain_text(doc: &Document) -> String {
    doc.plain_text()
}

fn blocks_to_markdown(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(block_to_markdown)
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn block_to_markdown(block: &Block) -> Option<String> {
    Some(match block {
        Block::Paragraph { content, .. } => {
            let text = inlines_to_markdown(content);
            if text.trim().is_empty() {
                return None;
            }
            escape_line_start(&text)
        }
        Block::Heading { attrs, content } => {
            format!(
                "{} {}",
                "#".repeat(attrs.level.clamp(1, 6) as usize),
                inlines_to_markdown(content)
            )
        }
        Block::Blockquote { content } => prefix_lines(&blocks_to_markdown(content), "> ", "> "),
        Block::BulletList { content } => {
            let bullet = BULLET.with(|b| *b.borrow());
            list_items(content, move |_| format!("{bullet} "))
        }
        Block::OrderedList { attrs, content } => {
            list_items(content, |i| format!("{}. ", attrs.start as usize + i))
        }
        Block::TaskList { content } => list_items(content, |_| String::new()),
        Block::ListItem { content } => item_body(content),
        Block::TaskItem { attrs, content } => {
            let mark = if attrs.checked { "[x] " } else { "[ ] " };
            format!("{mark}{}", item_body(content))
        }
        Block::CodeBlock { attrs, content } => {
            let code = code_text(content);
            let fence = if code.contains("```") { "~~~" } else { "```" };
            // Front matter déplacé hors du début du fichier : bloc YAML
            // ordinaire.
            let language = match attrs.language.as_deref() {
                Some(FRONT_MATTER) => "yaml",
                other => other.unwrap_or(""),
            };
            format!("{fence}{language}\n{code}\n{fence}")
        }
        Block::HorizontalRule => "---".into(),
        Block::PageBreak => return None,
        // Titre d'onglet, précédé d'un commentaire permettant de le restaurer.
        Block::TabTitle { attrs } => format!(
            "{}\n{} {}",
            tab_marker(attrs.level),
            "#".repeat(attrs.level.clamp(1, 3) as usize),
            escape(&attrs.title)
        ),
        Block::Image { attrs } => format!(
            "![{}]({})",
            escape(attrs.alt.as_deref().unwrap_or("")),
            attrs.src
        ),
        Block::Table { content } => table_to_markdown(content),
        Block::TableRow { .. } | Block::TableCell { .. } | Block::TableHeader { .. } => {
            return None
        }
        Block::TableOfContents => toc_markdown(0),
        // Post-it, précédé d'un commentaire contenant sa couleur.
        Block::PostitBoard { content } => blocks_to_markdown(content),
        Block::Postit { attrs, content } => {
            let text = tm_model::postits::postit_text(content);
            let body = text
                .split('\n')
                .map(|line| escape_line_start(&escape(line)))
                .collect::<Vec<_>>()
                .join("\\\n");
            let marker = format!("<!-- typing-machine:post-it couleur={} -->", attrs.color);
            if body.trim().is_empty() {
                marker
            } else {
                format!("{marker}\n{body}")
            }
        }
    })
}

/// Retire le préfixe d'un commentaire de l'application, sous son nom actuel ou
/// l'ancien (`text-machine:`).
fn strip_marker<'a>(inner: &'a str, name: &str) -> Option<&'a str> {
    let rest = inner
        .strip_prefix("typing-machine:")
        .or_else(|| inner.strip_prefix("text-machine:"))?;
    Some(rest.strip_prefix(name)?.trim())
}

/// Compare un commentaire à `marker`, sous le nom actuel ou l'ancien.
fn is_marker(html: &str, marker: &str) -> bool {
    let html = html.trim();
    html == marker || html == marker.replace("typing-machine:", "text-machine:")
}

/// Lit la couleur d'un commentaire `<!-- typing-machine:post-it couleur=… -->`.
fn parse_postit_marker(html: &str) -> Option<String> {
    let inner = html
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?
        .trim();
    let rest = strip_marker(inner, "post-it")?;
    let color = rest.strip_prefix("couleur=").unwrap_or("jaune").trim();
    Some(if color.is_empty() {
        "jaune".into()
    } else {
        color.to_string()
    })
}

/// Commentaire précédant un titre d'onglet.
fn tab_marker(level: u8) -> String {
    format!("<!-- typing-machine:onglet niveau={level} -->")
}

const PLAN_START: &str = "\n<!-- typing-machine:plan ";

/// Ajoute le plan du document (voir `tm_model::plan`) à la fin du texte, dans un
/// commentaire.
pub fn write_plan(markdown: &str, json: &str) -> String {
    // « -- » est interdit dans un commentaire HTML.
    format!("{markdown}{PLAN_START}{} -->\n", json.replace("--", "-\\u002d"))
}

/// Sépare le texte de son plan.
pub fn split_plan(markdown: &str) -> (&str, Option<&str>) {
    let Some(at) = markdown.rfind(PLAN_START) else {
        return (markdown, None);
    };
    match markdown[at + PLAN_START.len()..].trim_end().strip_suffix("-->") {
        // Un commentaire suivi de texte n'est pas le plan.
        Some(json) if !json.contains("-->") => (markdown[..at].trim_end_matches('\r'), Some(json.trim())),
        _ => (markdown, None),
    }
}

/// Lit un commentaire `<!-- typing-machine:onglet niveau=N -->`.
fn parse_tab_marker(html: &str) -> Option<u8> {
    let inner = html
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?
        .trim();
    let level = strip_marker(inner, "onglet")?;
    let level = level.strip_prefix("niveau=").unwrap_or("1");
    Some(
        level
            .trim()
            .parse::<u8>()
            .unwrap_or(1)
            .clamp(1, tm_model::MAX_TAB_LEVEL),
    )
}

/// Contenu d'un élément de liste : une sous-liste suit directement le texte
/// (liste compacte), les autres blocs sont séparés par une ligne vide.
fn item_body(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        let Some(md) = block_to_markdown(block) else {
            continue;
        };
        if !out.is_empty() {
            let is_list = matches!(
                block,
                Block::BulletList { .. } | Block::OrderedList { .. } | Block::TaskList { .. }
            );
            out.push_str(if is_list { "\n" } else { "\n\n" });
        }
        out.push_str(&md);
    }
    out
}

fn list_items(items: &[Block], marker: impl Fn(usize) -> String) -> String {
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let body = block_to_markdown(item).unwrap_or_default();
            let mut m = marker(i);
            if matches!(item, Block::TaskItem { .. }) {
                m = "- ".into();
            }
            let indent = " ".repeat(m.chars().count());
            prefix_lines(&body, &m, &indent)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn prefix_lines(text: &str, first: &str, rest: &str) -> String {
    text.lines()
        .enumerate()
        .map(|(i, line)| {
            let p = if i == 0 { first } else { rest };
            if line.is_empty() {
                p.trim_end().to_string()
            } else {
                format!("{p}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn table_to_markdown(rows: &[Block]) -> String {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .filter_map(|row| match row {
            Block::TableRow { content } => Some(
                content
                    .iter()
                    .map(|cell| match cell {
                        Block::TableCell { content, .. } | Block::TableHeader { content, .. } => {
                            content
                                .iter()
                                .filter_map(block_to_markdown)
                                .collect::<Vec<_>>()
                                .join("<br>")
                                // Un retour à la ligne forcé reste dans la cellule.
                                .replace("\\\n", "<br>")
                                .replace('\n', " ")
                                .replace('|', "\\|")
                        }
                        _ => String::new(),
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect();
    let cols = cells.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return String::new();
    }
    // Colonnes alignées, pour la lisibilité du texte source.
    let width = |s: &str| s.chars().count();
    let widths: Vec<usize> = (0..cols)
        .map(|c| {
            cells
                .iter()
                .filter_map(|r| r.get(c))
                .map(|s| width(s))
                .max()
                .unwrap_or(0)
                .max(3)
        })
        .collect();
    let line = |row: &[String]| {
        let parts: Vec<String> = (0..cols)
            .map(|c| {
                let text = row.get(c).map(String::as_str).unwrap_or("");
                format!("{text}{}", " ".repeat(widths[c] - width(text)))
            })
            .collect();
        format!("| {} |", parts.join(" | "))
    };
    // Alignement d'une colonne : celui du texte de la première ligne.
    let first_row: Vec<&Block> = rows
        .iter()
        .find_map(|r| match r {
            Block::TableRow { content } => Some(content.iter().collect()),
            _ => None,
        })
        .unwrap_or_default();
    let align_of = |c: usize| -> Option<&str> {
        match first_row.get(c)? {
            Block::TableCell { content, .. } | Block::TableHeader { content, .. } => {
                match content.first()? {
                    Block::Paragraph { attrs, .. } => attrs.text_align.as_deref(),
                    _ => None,
                }
            }
            _ => None,
        }
    };
    let rule: Vec<String> = widths
        .iter()
        .enumerate()
        .map(|(c, w)| match align_of(c) {
            Some("left") => format!(":{}", "-".repeat(w - 1)),
            Some("center") => format!(":{}:", "-".repeat(w - 2)),
            Some("right") => format!("{}:", "-".repeat(w - 1)),
            _ => "-".repeat(*w),
        })
        .collect();
    let mut out = vec![line(&cells[0]), format!("| {} |", rule.join(" | "))];
    out.extend(cells[1..].iter().map(|r| line(r)));
    out.join("\n")
}

fn inlines_to_markdown(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::HardBreak => out.push_str("\\\n"),
            Inline::Text { text, marks } => out.push_str(&text_to_markdown(text, marks)),
            Inline::Footnote { attrs } => {
                let n = NOTES.with(|n| {
                    let mut n = n.borrow_mut();
                    n.push(attrs.content.clone());
                    n.len()
                });
                out.push_str(&format!("[^{n}]"));
            }
        }
    }
    out
}

fn text_to_markdown(text: &str, marks: &[Mark]) -> String {
    let s = styled_markdown(text, marks);
    let s = if marks.iter().any(|m| matches!(m, Mark::Insertion { .. })) {
        format!("{{++{s}++}}")
    } else if marks.iter().any(|m| matches!(m, Mark::Deletion { .. })) {
        format!("{{--{s}--}}")
    } else {
        s
    };
    // Note de travail : commentaire CriticMarkup.
    if tm_model::annotations::is_note(marks) {
        format!("{{>>{s}<<}}")
    } else {
        s
    }
}

fn styled_markdown(text: &str, marks: &[Mark]) -> String {
    let has = |f: fn(&Mark) -> bool| marks.iter().any(f);
    if has(|m| matches!(m, Mark::Code)) {
        let ticks = if text.contains('`') { "``" } else { "`" };
        return format!("{ticks}{text}{ticks}");
    }
    // Les espaces en bordure restent hors des marqueurs (`** gras**` est
    // invalide).
    let core = text.trim();
    if core.is_empty() {
        return text.to_string();
    }
    let lead = &text[..text.len() - text.trim_start().len()];
    let trail = &text[text.trim_end().len()..];
    let mut s = escape(core);
    if has(|m| matches!(m, Mark::Superscript)) {
        s = format!("<sup>{s}</sup>");
    }
    if has(|m| matches!(m, Mark::Subscript)) {
        s = format!("<sub>{s}</sub>");
    }
    if has(|m| matches!(m, Mark::Strike)) {
        s = format!("~~{s}~~");
    }
    if has(|m| matches!(m, Mark::Italic)) {
        s = format!("*{s}*");
    }
    if has(|m| matches!(m, Mark::Bold)) {
        s = format!("**{s}**");
    }
    if let Some(Mark::Link { attrs }) = marks.iter().find(|m| matches!(m, Mark::Link { .. })) {
        let chip = tm_model::links::chip_color(attrs.chip.as_deref())
            .map(|c| format!(" \"{CHIP_TITLE}{c}\""))
            .unwrap_or_default();
        s = format!(
            "[{s}]({}{chip})",
            attrs.href.replace(' ', "%20").replace(')', "%29")
        );
    }
    format!("{lead}{s}{trail}")
}

fn escape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    // Fin d'un callout `[!note]`, conservé sans échappement.
    let mut callout_end = None;
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i + 1).copied();
        let needed = match c {
            '\\' | '*' | '`' | '~' => true,
            // `nom_de_fichier` : un _ entre deux lettres ne produit pas
            // d'italique.
            '_' => !(prev.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric)),
            // `<` n'ouvre une balise que devant une lettre, `/`, `!` ou `?`.
            '<' => next.is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')),
            '[' => match callout_at(&chars, i) {
                Some(end) => {
                    callout_end = Some(end);
                    false
                }
                None => true,
            },
            ']' => callout_end != Some(i),
            _ => false,
        };
        if needed {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Détecte `[!type]` (callout Obsidian ou GitHub) à la position `i` et renvoie
/// la position du `]`. `None` s'il est suivi de `(`, `[` ou `:` (lien).
fn callout_at(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i + 1) != Some(&'!') {
        return None;
    }
    let mut j = i + 2;
    while j < chars.len() && (chars[j].is_alphanumeric() || matches!(chars[j], '-' | '_')) {
        j += 1;
    }
    let closes = j > i + 2 && chars.get(j) == Some(&']');
    let link_like = matches!(chars.get(j + 1), Some('(' | '[' | ':'));
    (closes && !link_like).then_some(j)
}

/// Échappe un début de ligne qui serait lu comme un titre, une liste ou une
/// citation.
fn escape_line_start(text: &str) -> String {
    let trimmed = text.trim_start();
    let starts_numbered = trimmed
        .split_once(['.', ')'])
        .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if trimmed.starts_with(['#', '>', '-', '+', '=']) || starts_numbered {
        format!("\\{trimmed}")
    } else {
        text.to_string()
    }
}

// --- Import ------------------------------------------------------------------

/// Lit un texte Markdown.
pub fn import(markdown: &str) -> Document {
    import_with_source(markdown).0
}

/// Lit un texte Markdown et conserve la source de chaque bloc (voir
/// `export_with_source`).
pub fn import_with_source(markdown: &str) -> (Document, Source) {
    let crlf = markdown.contains("\r\n");
    // Fins de ligne normalisées en \n : avec \r\n, le premier marqueur
    // d'onglet n'est pas reconnu.
    let markdown = &markdown.replace("\r\n", "\n");
    let mut b = Builder::default();
    let mut chunks: Vec<(Option<String>, std::ops::Range<usize>)> = Vec::new();

    let body_start = match split_front_matter(markdown) {
        Some((yaml, end)) => {
            let block = Block::CodeBlock {
                attrs: CodeBlockAttrs {
                    language: Some(FRONT_MATTER.into()),
                },
                content: if yaml.is_empty() { vec![] } else { vec![Inline::text(yaml)] },
            };
            chunks.push((Some(block_key(&block)), 0..end));
            b.top().push(block);
            end
        }
        None => 0,
    };

    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    // Fusionne les textes contigus : un marqueur comme `<<}` peut être scindé.
    let body = &markdown[body_start..];
    let events = Parser::new_ext(body, options).into_offset_iter();
    // Un fragment correspond aux événements entre l'ouverture et la fermeture
    // d'un bloc de premier niveau. Sa source est conservée s'il a produit
    // exactement un bloc.
    let mut depth = 0usize;
    let mut chunk: Option<(usize, usize, bool)> = None;
    for (event, range) in pulldown_cmark::utils::TextMergeWithOffset::new(events) {
        if depth == 0 && chunk.is_none() {
            let clean = b.tab.is_none() && b.postit.is_none() && !b.in_toc && b.note.is_none();
            chunk = Some((range.start, b.top_len(), clean));
        }
        match &event {
            Event::Start(tag) if is_block(tag) => depth += 1,
            Event::End(tag) if is_block_end(tag) => depth = depth.saturating_sub(1),
            _ => {}
        }
        b.event(event);
        if depth == 0 {
            if let Some((start, before, clean)) = chunk.take() {
                let after = b.top_len();
                let key = (clean && b.text.is_none() && after == before + 1)
                    .then(|| b.last_top().map(block_key))
                    .flatten();
                chunks.push((key, body_start + start..body_start + range.end));
            }
        }
    }
    let doc = b.finish();

    let mut source = Source {
        crlf,
        bullet: main_bullet(markdown),
        chunks: Vec::new(),
    };
    for (i, (key, range)) in chunks.iter().enumerate() {
        let text = markdown[range.clone()].trim_end_matches('\n').to_string();
        let end = range.start + text.len();
        let next = chunks.get(i + 1).map_or(markdown.len(), |(_, r)| r.start.max(end));
        source.chunks.push(Chunk {
            key: key.clone(),
            text,
            gap_after: markdown[end..next].to_string(),
        });
    }
    (doc, source)
}

/// Balises ouvrant un bloc.
fn is_block(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::FootnoteDefinition(_)
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::MetadataBlock(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
    )
}

fn is_block_end(tag: &TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::FootnoteDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::MetadataBlock(_)
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
    )
}

/// Lit du texte brut : un paragraphe par ligne.
pub fn import_plain_text(text: &str) -> Document {
    Document::new(
        text.lines()
            .map(|line| {
                if line.is_empty() {
                    Block::Paragraph {
                        attrs: BlockStyle::default(),
                        content: vec![],
                    }
                } else {
                    Block::paragraph(line)
                }
            })
            .collect(),
    )
}

/// Conteneurs ouverts (citation, liste, élément, tableau…).
enum Container {
    Root,
    Quote,
    List { start: Option<u64> },
    Item { checked: Option<bool> },
    Table,
    Row { header: bool },
    Cell { header: bool },
}

enum TextKind {
    Paragraph,
    Heading(u8),
    Code(Option<String>),
}

#[derive(Default)]
struct Builder {
    stack: Vec<(ContainerSlot, Vec<Block>)>,
    text: Option<(TextKind, Vec<Inline>)>,
    marks: Vec<Mark>,
    image: Option<(String, String)>,
    /// Niveau indiqué par un commentaire d'onglet, appliqué au titre suivant.
    tab: Option<u8>,
    /// Couleur indiquée par un commentaire de post-it, appliquée au paragraphe
    /// suivant.
    postit: Option<String>,
    /// Suggestion ouverte (`{++…++}` ou `{--…--}`).
    change: Option<Mark>,
    /// Dans une note de travail (`{>>…<<}`).
    annotation: bool,
    /// Définition de note en cours de lecture : nom et texte.
    note: Option<(String, String)>,
    /// Texte des notes, par nom (`[^nom]: texte`).
    notes: HashMap<String, String>,
    /// Dans la liste d'une table des matières (ignorée, car recalculée).
    in_toc: bool,
    /// Alignement de chaque colonne du tableau courant (`:---:`…).
    table_align: Vec<Option<String>>,
    /// Rang de la prochaine cellule de la ligne courante.
    cell_index: usize,
}

struct ContainerSlot(Container);

impl Builder {
    /// Premier paragraphe d'une citation commençant par `[!type]`.
    fn in_callout(&self) -> bool {
        let in_quote = matches!(self.stack.last(), Some((ContainerSlot(Container::Quote), blocks)) if blocks.is_empty());
        let starts = match &self.text {
            Some((TextKind::Paragraph, inlines)) => matches!(inlines.first(), Some(Inline::Text { text, .. }) if text.starts_with("[!")),
            _ => false,
        };
        in_quote && starts
    }

    /// Nombre de blocs de premier niveau lus.
    fn top_len(&self) -> usize {
        match self.stack.as_slice() {
            [(_, root)] => root.len(),
            [] => 0,
            // Conteneur encore ouvert : valeur sans signification.
            _ => usize::MAX / 2,
        }
    }

    /// Dernier bloc de premier niveau lu.
    fn last_top(&self) -> Option<&Block> {
        match self.stack.as_slice() {
            [(_, root)] => root.last(),
            _ => None,
        }
    }

    fn top(&mut self) -> &mut Vec<Block> {
        if self.stack.is_empty() {
            self.stack
                .push((ContainerSlot(Container::Root), Vec::new()));
        }
        &mut self.stack.last_mut().unwrap().1
    }

    fn open(&mut self, c: Container) {
        self.flush_text();
        self.top();
        self.stack.push((ContainerSlot(c), Vec::new()));
    }

    fn close(&mut self) {
        self.flush_text();
        let Some((ContainerSlot(c), content)) = self.stack.pop() else {
            return;
        };
        let block = match c {
            Container::Root => {
                self.stack.push((ContainerSlot(Container::Root), content));
                return;
            }
            Container::Quote => Block::Blockquote { content },
            Container::List { start } => {
                let tasks = content.iter().all(|b| matches!(b, Block::TaskItem { .. }))
                    && !content.is_empty();
                if tasks {
                    Block::TaskList { content }
                } else {
                    // Liste ordinaire : les cases éventuelles deviennent des
                    // éléments simples.
                    let content = content
                        .into_iter()
                        .map(|b| match b {
                            Block::TaskItem { content, .. } => Block::ListItem { content },
                            other => other,
                        })
                        .collect();
                    match start {
                        Some(n) => Block::OrderedList {
                            attrs: OrderedListAttrs { start: n as u32 },
                            content,
                        },
                        None => Block::BulletList { content },
                    }
                }
            }
            Container::Item { checked } => match checked {
                Some(checked) => Block::TaskItem {
                    attrs: TaskItemAttrs { checked },
                    content: non_empty(content),
                },
                None => Block::ListItem {
                    content: non_empty(content),
                },
            },
            Container::Table => Block::Table { content },
            Container::Row { .. } => Block::TableRow { content },
            Container::Cell { header } => {
                // « &nbsp; » seul (écrit par une ancienne version) : cellule
                // vide.
                let content: Vec<Block> = content
                    .into_iter()
                    .filter(|b| !matches!(b, Block::Paragraph { content, .. }
                        if content.iter().all(|i| matches!(i, Inline::Text { text, .. }
                            if text.trim_matches(|c: char| c == '\u{a0}' || c.is_whitespace()).is_empty()))))
                    .collect();
                let mut content = non_empty(content);
                // L'alignement de la colonne (`:---:`) est appliqué au texte.
                if let Some(Some(align)) = self.table_align.get(self.cell_index) {
                    for block in &mut content {
                        if let Block::Paragraph { attrs, .. } = block {
                            attrs.text_align.get_or_insert_with(|| align.clone());
                        }
                    }
                }
                self.cell_index += 1;
                if header {
                    Block::TableHeader {
                        attrs: CellAttrs::default(),
                        content,
                    }
                } else {
                    Block::TableCell {
                        attrs: CellAttrs::default(),
                        content,
                    }
                }
            }
        };
        self.top().push(block);
    }

    fn start_text(&mut self, kind: TextKind) {
        self.flush_text();
        if !matches!(kind, TextKind::Paragraph) {
            self.flush_empty_postit();
        }
        self.text = Some((kind, Vec::new()));
    }

    fn flush_text(&mut self) {
        let Some((kind, content)) = self.text.take() else {
            return;
        };
        let block = match kind {
            TextKind::Paragraph if self.postit.is_some() => Block::Postit {
                attrs: tm_model::PostitAttrs {
                    color: self.postit.take().unwrap_or_default(),
                },
                content: tm_model::postits::postit_content(
                    tm_model::postits::postit_text(&content).trim(),
                ),
            },
            TextKind::Paragraph => {
                if content.is_empty() {
                    return;
                }
                Block::Paragraph {
                    attrs: BlockStyle::default(),
                    content,
                }
            }
            TextKind::Heading(_) if self.tab.is_some() => Block::TabTitle {
                attrs: TabTitleAttrs {
                    level: self.tab.take().unwrap_or(1),
                    title: Document::new(vec![Block::Paragraph {
                        attrs: BlockStyle::default(),
                        content,
                    }])
                    .plain_text()
                    .trim()
                    .to_string(),
                },
            },
            TextKind::Heading(level) => Block::Heading {
                attrs: HeadingAttrs {
                    level,
                    style: BlockStyle::default(),
                },
                content,
            },
            TextKind::Code(language) => {
                // Le saut de ligne final appartient à la syntaxe, pas au code.
                let mut content = content;
                if let Some(Inline::Text { text, .. }) = content.last_mut() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                }
                Block::CodeBlock {
                    attrs: CodeBlockAttrs { language },
                    content: content
                        .into_iter()
                        .filter(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()))
                        .collect(),
                }
            }
        };
        self.top().push(block);
    }

    fn push_inline(&mut self, inline: Inline) {
        if self.text.is_none() {
            // Listes compactes : le texte est fourni sans paragraphe.
            self.text = Some((TextKind::Paragraph, Vec::new()));
        }
        let content = &mut self.text.as_mut().unwrap().1;
        // Fusionne avec le fragment précédent si la mise en forme est
        // identique.
        if let (
            Some(Inline::Text {
                text: prev,
                marks: pm,
            }),
            Inline::Text { text, marks },
        ) = (content.last_mut(), &inline)
        {
            if pm == marks {
                prev.push_str(text);
                return;
            }
        }
        content.push(inline);
    }

    fn push_text(&mut self, text: &str, extra: Option<Mark>) {
        if let Some((_, alt)) = &mut self.image {
            alt.push_str(text);
            return;
        }
        if let Some((_, note)) = &mut self.note {
            note.push_str(text);
            return;
        }
        if extra.is_some() {
            return self.push_marked(text, extra);
        }
        // Détecte les marqueurs de suggestion (`{++`, `++}`, `{--`, `--}`) et
        // de note de travail (`{>>`, `<<}`).
        let mut rest = text;
        loop {
            let found = ["{++", "++}", "{--", "--}", "{>>", "<<}"]
                .iter()
                .filter_map(|m| rest.find(m).map(|i| (i, *m)))
                .min_by_key(|(i, _)| *i);
            let Some((i, marker)) = found else {
                self.push_marked(rest, None);
                return;
            };
            self.push_marked(&rest[..i], None);
            let attrs = ChangeAttrs::default();
            match marker {
                "{>>" => self.annotation = true,
                "<<}" => self.annotation = false,
                "{++" => self.change = Some(Mark::Insertion { attrs }),
                "{--" => self.change = Some(Mark::Deletion { attrs }),
                _ => self.change = None,
            }
            rest = &rest[i + marker.len()..];
        }
    }

    fn push_marked(&mut self, text: &str, extra: Option<Mark>) {
        if text.is_empty() {
            return;
        }
        let mut marks = self.marks.clone();
        marks.extend(extra);
        marks.extend(self.change.clone());
        if self.annotation {
            marks.push(Mark::Annotation);
        }
        self.push_inline(Inline::Text {
            text: text.to_string(),
            marks,
        });
    }

    fn event(&mut self, event: Event) {
        if self.in_toc {
            if matches!(&event, Event::Html(h) if is_marker(h, TOC_END)) {
                self.in_toc = false;
            }
            return;
        }
        if self.note.is_some() {
            match event {
                Event::End(TagEnd::FootnoteDefinition) => {
                    let (name, text) = self.note.take().unwrap();
                    self.notes.insert(name, text.trim().to_string());
                }
                Event::End(TagEnd::Paragraph) => {
                    if let Some((_, text)) = &mut self.note {
                        text.push('\n');
                    }
                }
                Event::Text(t) | Event::Code(t) => self.push_text(&t, None),
                Event::SoftBreak => self.push_text(" ", None),
                Event::HardBreak => self.push_text("\n", None),
                _ => {}
            }
            return;
        }
        match event {
            Event::Start(Tag::FootnoteDefinition(name)) => {
                self.flush_text();
                self.note = Some((name.to_string(), String::new()));
            }
            Event::FootnoteReference(name) => self.push_inline(Inline::Footnote {
                attrs: FootnoteAttrs {
                    id: name.to_string(),
                    content: String::new(),
                },
            }),
            Event::Html(html) if is_marker(&html, TOC_START) => {
                self.flush_text();
                self.top().push(Block::TableOfContents);
                self.in_toc = true;
            }
            other => self.event_inner(other),
        }
    }

    fn event_inner(&mut self, event: Event) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => self.start_text(TextKind::Paragraph),
                Tag::Heading { level, .. } => {
                    self.start_text(TextKind::Heading(heading_level(level)))
                }
                Tag::CodeBlock(kind) => self.start_text(TextKind::Code(match kind {
                    CodeBlockKind::Fenced(lang) if !lang.is_empty() => Some(lang.to_string()),
                    _ => None,
                })),
                Tag::BlockQuote(_) => self.open(Container::Quote),
                Tag::List(start) => self.open(Container::List { start }),
                Tag::Item => self.open(Container::Item { checked: None }),
                Tag::Table(aligns) => {
                    self.table_align = aligns
                        .iter()
                        .map(|a| match a {
                            Alignment::Left => Some("left".to_string()),
                            Alignment::Center => Some("center".to_string()),
                            Alignment::Right => Some("right".to_string()),
                            Alignment::None => None,
                        })
                        .collect();
                    self.open(Container::Table)
                }
                Tag::TableHead => {
                    self.cell_index = 0;
                    self.open(Container::Row { header: true })
                }
                Tag::TableRow => {
                    self.cell_index = 0;
                    self.open(Container::Row { header: false })
                }
                Tag::TableCell => {
                    let header = matches!(
                        self.stack.last(),
                        Some((ContainerSlot(Container::Row { header: true }), _))
                    );
                    self.open(Container::Cell { header });
                }
                Tag::Emphasis => self.marks.push(Mark::Italic),
                Tag::Strong => self.marks.push(Mark::Bold),
                Tag::Strikethrough => self.marks.push(Mark::Strike),
                Tag::Link {
                    dest_url, title, ..
                } => self.marks.push(Mark::Link {
                    attrs: LinkAttrs {
                        href: dest_url.to_string(),
                        // Étiquette : couleur stockée dans le titre du lien.
                        chip: title
                            .strip_prefix(CHIP_TITLE)
                            .and_then(|c| tm_model::links::chip_color(Some(c))),
                    },
                }),
                Tag::Image { dest_url, .. } => {
                    self.image = Some((dest_url.to_string(), String::new()))
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock => self.flush_text(),
                TagEnd::BlockQuote(_)
                | TagEnd::List(_)
                | TagEnd::Item
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::TableCell => self.close(),
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                    self.marks.pop();
                }
                TagEnd::Image => {
                    if let Some((src, alt)) = self.image.take() {
                        // Les images sont des blocs et coupent le paragraphe.
                        let kind = self.text.as_ref().map(|(k, _)| match k {
                            TextKind::Heading(l) => TextKind::Heading(*l),
                            _ => TextKind::Paragraph,
                        });
                        self.flush_text();
                        self.top().push(Block::Image {
                            attrs: ImageAttrs {
                                src,
                                alt: (!alt.is_empty()).then_some(alt),
                                title: None,
                                width: None,
                                height: None,
                            },
                        });
                        if let Some(kind) = kind {
                            self.text = Some((kind, Vec::new()));
                        }
                    }
                }
                _ => {}
            },
            Event::Text(text) => self.push_text(&text, None),
            Event::Code(code) => self.push_text(&code, Some(Mark::Code)),
            Event::InlineHtml(html)
                if matches!(
                    html.trim().to_ascii_lowercase().as_str(),
                    "<br>" | "<br/>" | "<br />"
                ) =>
            {
                self.push_inline(Inline::HardBreak)
            }
            Event::Html(html) if parse_tab_marker(&html).is_some() => {
                self.flush_text();
                self.tab = parse_tab_marker(&html);
            }
            Event::Html(html) if parse_postit_marker(&html).is_some() => {
                self.flush_text();
                self.flush_empty_postit();
                self.postit = parse_postit_marker(&html);
            }
            Event::Html(html) | Event::InlineHtml(html) => self.push_text(&html, None),
            // Callout (`> [!note] Titre`) : le titre reste sur sa ligne.
            Event::SoftBreak if self.in_callout() => self.push_inline(Inline::HardBreak),
            Event::SoftBreak => self.push_text(" ", None),
            Event::HardBreak => self.push_inline(Inline::HardBreak),
            Event::Rule => {
                self.flush_text();
                self.top().push(Block::HorizontalRule);
            }
            Event::TaskListMarker(checked) => {
                if let Some((ContainerSlot(Container::Item { checked: c }), _)) =
                    self.stack.last_mut()
                {
                    *c = Some(checked);
                }
            }
            _ => {}
        }
    }

    /// Commentaire de post-it sans texte : post-it vide.
    fn flush_empty_postit(&mut self) {
        if let Some(color) = self.postit.take() {
            self.top().push(Block::Postit {
                attrs: tm_model::PostitAttrs { color },
                content: Vec::new(),
            });
        }
    }

    fn finish(mut self) -> Document {
        self.flush_text();
        self.flush_empty_postit();
        while self.stack.len() > 1 {
            self.close();
        }
        let mut content = self.stack.pop().map(|(_, c)| c).unwrap_or_default();
        // Les définitions de notes sont en fin de fichier : leur texte est
        // reporté dans les appels.
        let mut n = 0;
        for_each_inline_mut(&mut content, &mut |inline| {
            if let Inline::Footnote { attrs } = inline {
                n += 1;
                attrs.content = self.notes.get(&attrs.id).cloned().unwrap_or_default();
                attrs.id = format!("n{n}");
            }
        });
        Document::new(tm_model::postits::group_postits(content))
    }
}

fn for_each_inline_mut(blocks: &mut [Block], f: &mut dyn FnMut(&mut Inline)) {
    for block in blocks {
        match block {
            Block::Paragraph { content, .. }
            | Block::Heading { content, .. }
            | Block::CodeBlock { content, .. } => content.iter_mut().for_each(&mut *f),
            Block::Blockquote { content }
            | Block::BulletList { content }
            | Block::OrderedList { content, .. }
            | Block::ListItem { content }
            | Block::TaskList { content }
            | Block::TaskItem { content, .. }
            | Block::Table { content }
            | Block::TableRow { content }
            | Block::TableCell { content, .. }
            | Block::TableHeader { content, .. } => for_each_inline_mut(content, f),
            _ => {}
        }
    }
}

/// Garantit au moins un paragraphe dans un élément de liste ou une cellule.
fn non_empty(content: Vec<Block>) -> Vec<Block> {
    if content.is_empty() {
        vec![Block::Paragraph {
            attrs: BlockStyle::default(),
            content: vec![],
        }]
    } else {
        content
    }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        // Niveau maximal produit : 4 (« Titre 3 »).
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Titre

Un **gras**, un *italique*, du ~~barré~~, du `code` et [un lien](https://exemple.fr).

## Liste

- un
- deux
  - imbriqué

1. premier
2. second

- [ ] à faire
- [x] fait

> Une citation

```rust
let x = 1;
```

| Nom | Âge |
| --- | --- |
| Ada | 36  |

---

![logo](https://exemple.fr/logo.png)
";

    #[test]
    fn import_puis_export_garde_le_markdown() {
        let doc = import(SAMPLE);
        let md = export(&doc);
        assert_eq!(md, SAMPLE);
    }

    #[test]
    fn liens_internes_et_etiquettes() {
        let md = "Voir [Chapitre 2](#chapitre-2), [notes](../notes/mes%20notes.md) et [à faire](#a-faire \"étiquette #aecbfa\").\n";
        let doc = import(md);
        let links: Vec<&LinkAttrs> = match &doc.content[0] {
            Block::Paragraph { content, .. } => content
                .iter()
                .filter_map(|i| match i {
                    Inline::Text { marks, .. } => marks.iter().find_map(|m| match m {
                        Mark::Link { attrs } => Some(attrs),
                        _ => None,
                    }),
                    _ => None,
                })
                .collect(),
            other => panic!("{other:?}"),
        };
        assert_eq!(links[0].href, "#chapitre-2");
        assert_eq!(links[1].href, "../notes/mes%20notes.md");
        assert_eq!(links[2].chip.as_deref(), Some("#aecbfa"));
        assert_eq!(export(&doc), md);
    }

    #[test]
    fn tableau_de_l_editeur() {
        // JSON de l'éditeur : cellule vide, retour à la ligne forcé.
        let json = r#"{"type":"doc","content":[{"type":"table","content":[
            {"type":"tableRow","content":[
                {"type":"tableHeader","attrs":{"colspan":1,"rowspan":1,"colwidth":null},"content":[{"type":"paragraph","content":[{"type":"text","text":"Produit"}]}]},
                {"type":"tableHeader","attrs":{"colspan":1,"rowspan":1,"colwidth":[120]},"content":[{"type":"paragraph"}]}]},
            {"type":"tableRow","content":[
                {"type":"tableCell","attrs":{"colspan":1,"rowspan":1,"colwidth":null},"content":[{"type":"paragraph","content":[{"type":"text","text":"a"},{"type":"hardBreak"},{"type":"text","text":"b"}]}]},
                {"type":"tableCell","attrs":{"colspan":1,"rowspan":1,"colwidth":null},"content":[{"type":"paragraph","content":[{"type":"text","text":"12"}]}]}]}]}]}"#;
        let doc: Document = serde_json::from_str(json).unwrap();
        let md = export(&doc);
        assert_eq!(
            md,
            "| Produit |     |\n| ------- | --- |\n| a<br>b  | 12  |\n"
        );
        let back = import(&md);
        let Block::Table { content: rows } = &back.content[0] else {
            panic!("{back:?}")
        };
        assert_eq!(rows.len(), 2);
        // Le retour à la ligne est restauré, et non lu comme du texte « <br> ».
        assert_eq!(export(&back), md);
    }

    #[test]
    fn tableau_vide_reste_vide() {
        // Cellules vides, et « &nbsp; » d'une ancienne version.
        for md in [
            "|  |  |\n| --- | --- |\n|  |  |\n",
            "| &nbsp; | &nbsp; |\n| --- | --- |\n| &nbsp; | &nbsp; |\n",
        ] {
            let doc = import(md);
            assert_eq!(
                export(&doc),
                "|     |     |\n| --- | --- |\n|     |     |\n",
                "{md}"
            );
        }
    }

    #[test]
    fn import_reconnait_les_structures() {
        let doc = import(SAMPLE);
        assert!(matches!(&doc.content[0], Block::Heading { attrs, .. } if attrs.level == 1));
        assert!(doc
            .content
            .iter()
            .any(|b| matches!(b, Block::TaskList { .. })));
        assert!(doc.content.iter().any(|b| matches!(b, Block::Table { .. })));
        assert!(doc.content.iter().any(|b| matches!(b, Block::Image { .. })));
        assert!(doc
            .content
            .iter()
            .any(|b| matches!(b, Block::OrderedList { attrs, .. } if attrs.start == 1)));
    }

    #[test]
    fn echappe_les_caracteres_speciaux() {
        let doc = Document::new(vec![Block::paragraph("# pas un titre, 2*3 = 6")]);
        let md = export(&doc);
        assert_eq!(md, "\\# pas un titre, 2\\*3 = 6\n");
        assert_eq!(import(&md).plain_text(), "# pas un titre, 2*3 = 6\n");
    }

    #[test]
    fn texte_brut() {
        let doc = import_plain_text("ligne 1\n\nligne 3");
        assert_eq!(doc.content.len(), 3);
        assert_eq!(export_plain_text(&doc), "ligne 1\n\nligne 3\n");
    }

    #[test]
    fn onglets_aller_retour() {
        use tm_model::{flatten_tabs, split_tabs, Tab};
        let mut first = Tab::new("Chapitre 1", Document::new(vec![Block::paragraph("Début")]));
        first.children.push(Tab::new(
            "Scène",
            Document::new(vec![
                Block::heading(2, "Titre 1"),
                Block::paragraph("Suite"),
            ]),
        ));
        let tabs = vec![
            first,
            Tab::new("Annexe", Document::new(vec![Block::paragraph("Fin")])),
        ];
        let md = export(&flatten_tabs(&tabs));
        assert!(
            md.starts_with("<!-- typing-machine:onglet niveau=1 -->\n# Chapitre 1\n\nDébut"),
            "{md}"
        );
        assert!(
            md.contains("<!-- typing-machine:onglet niveau=2 -->\n## Scène\n\n## Titre 1"),
            "{md}"
        );
        assert_eq!(split_tabs(import(&md)), tabs);
    }

    #[test]
    fn notes_de_travail_aller_retour() {
        let doc = Document::new(vec![Block::Paragraph {
            attrs: BlockStyle::default(),
            content: vec![
                Inline::text("Il pleut. "),
                Inline::Text {
                    text: "vérifier la date".into(),
                    marks: vec![Mark::Annotation],
                },
                Inline::text(" Fin."),
            ],
        }]);
        let md = export(&doc);
        assert!(md.contains("Il pleut. {>>vérifier la date<<} Fin."), "{md}");
        assert_eq!(import(&md), doc);
    }

    #[test]
    fn notes_sommaire_et_suggestions() {
        let doc = Document::new(vec![
            Block::TableOfContents,
            Block::heading(2, "Première partie"),
            Block::Paragraph {
                attrs: BlockStyle::default(),
                content: vec![
                    Inline::text("Texte"),
                    Inline::Footnote {
                        attrs: FootnoteAttrs {
                            id: "a".into(),
                            content: "La note".into(),
                        },
                    },
                    Inline::text(" "),
                    Inline::Text {
                        text: "ajouté".into(),
                        marks: vec![Mark::Insertion {
                            attrs: ChangeAttrs::default(),
                        }],
                    },
                    Inline::Text {
                        text: " retiré".into(),
                        marks: vec![Mark::Deletion {
                            attrs: ChangeAttrs::default(),
                        }],
                    },
                ],
            },
            Block::heading(3, "Sous-partie"),
        ]);
        let md = export(&doc);
        assert!(md.contains("- [Première partie](#première-partie)"), "{md}");
        assert!(md.contains("  - [Sous-partie](#sous-partie)"), "{md}");
        assert!(md.contains("Texte[^1] {++ajouté++}{-- retiré--}"), "{md}");
        assert!(md.contains("[^1]: La note"), "{md}");
        let back = import(&md);
        assert_eq!(back.content[0], Block::TableOfContents);
        assert_eq!(back.content.len(), 4, "{:?}", back.content);
        let Block::Paragraph { content, .. } = &back.content[2] else {
            panic!("{:?}", back.content)
        };
        assert!(matches!(&content[1], Inline::Footnote { attrs } if attrs.content == "La note"));
        assert!(
            matches!(&content[3], Inline::Text { text, marks }
            if text == "ajouté" && matches!(marks[..], [Mark::Insertion { .. }])),
            "{content:?}"
        );
        assert!(
            matches!(&content[4], Inline::Text { text, marks }
            if text == " retiré" && matches!(marks[..], [Mark::Deletion { .. }])),
            "{content:?}"
        );
    }
}

#[cfg(test)]
mod postit_tests {
    use super::*;
    use tm_model::postits::{postit_content, postit_text};
    use tm_model::PostitAttrs;

    #[test]
    fn lit_les_reperes_de_l_ancien_nom() {
        let md = "<!-- typing-machine:onglet niveau=1 -->\n# Un\n\n<!-- typing-machine:sommaire -->\n\n- vieux\n\n<!-- /typing-machine:sommaire -->\n\nTexte\n\n<!-- typing-machine:onglet niveau=2 -->\n## Deux\n\n<!-- typing-machine:post-it couleur=rose -->\nNote\n";
        let ancien = import(&md.replace("typing-machine:", "text-machine:"));
        assert_eq!(ancien, import(md));
        assert!(format!("{ancien:?}").contains("TableOfContents"));
        assert!(format!("{ancien:?}").contains("rose"));
    }

    #[test]
    fn post_it_aller_retour() {
        let postit = |color: &str, text: &str| Block::Postit {
            attrs: PostitAttrs {
                color: color.into(),
            },
            content: postit_content(text),
        };
        let doc = Document::new(vec![
            Block::paragraph("Avant"),
            Block::PostitBoard {
                content: vec![
                    postit("rose", "# Idée *pas* grasse\nligne 2"),
                    postit("bleu", ""),
                    postit("vert", "- trois"),
                ],
            },
            Block::paragraph("Après"),
        ]);
        let md = export(&doc);
        assert!(
            md.contains("<!-- typing-machine:post-it couleur=rose -->\n"),
            "{md}"
        );
        let back = import(&md);
        assert_eq!(back.content.len(), 3, "{md}\n{:#?}", back.content);
        let Block::PostitBoard { content } = &back.content[1] else {
            panic!("{:#?}", back.content)
        };
        let got: Vec<_> = content
            .iter()
            .map(|b| match b {
                Block::Postit { attrs, content } => (attrs.color.clone(), postit_text(content)),
                _ => panic!(),
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("rose".into(), "# Idée *pas* grasse\nligne 2".into()),
                ("bleu".into(), String::new()),
                ("vert".into(), "- trois".into())
            ]
        );
    }

    const WIKI: &str = "---
type: lieu
alias: [Le Port]
---

# Le port

Un *petit* port, voir [la ville](../villes/ville.md) et nom_de_fichier.

> [!a-trancher] Faut-il des remparts ?
> Deux options.

* premier
* second

| Nom | Rôle | Âge |
|:----|:----:|----:|
| Ana | capitaine | 40 |

[ref]: https://exemple.fr
";

    #[test]
    fn wiki_reecrit_a_l_identique() {
        let (doc, source) = import_with_source(WIKI);
        assert_eq!(export_with_source(&doc, &source), WIKI);
        // Fins de ligne Windows conservées.
        let crlf = WIKI.replace('\n', "\r\n");
        let (doc, source) = import_with_source(&crlf);
        assert_eq!(export_with_source(&doc, &source), crlf);
    }

    #[test]
    fn wiki_seul_le_bloc_modifie_change() {
        let (mut doc, source) = import_with_source(WIKI);
        // Seul le paragraphe modifié est réécrit.
        doc.content[2] = Block::paragraph("Un port modifié.");
        let out = export_with_source(&doc, &source);
        assert_eq!(
            out,
            WIKI.replace(
                "Un *petit* port, voir [la ville](../villes/ville.md) et nom_de_fichier.",
                "Un port modifié."
            )
        );
        // Paragraphe ajouté à la fin : les définitions de liens sont
        // conservées.
        doc.content.push(Block::paragraph("Fin."));
        let out = export_with_source(&doc, &source);
        assert!(out.contains("[ref]: https://exemple.fr"));
        assert!(out.ends_with("Fin.\n"));
    }

    #[test]
    fn front_matter_modifiable() {
        let doc = import(WIKI);
        assert!(matches!(&doc.content[0], Block::CodeBlock { attrs, .. }
            if attrs.language.as_deref() == Some(FRONT_MATTER)));
        assert_eq!(Document::new(vec![doc.content[0].clone()]).plain_text().trim(), "type: lieu\nalias: [Le Port]");
        // Sans source, réécrit entre deux `---`.
        assert!(export(&doc).starts_with("---\ntype: lieu\nalias: [Le Port]\n---\n\n# Le port"));
        // Hors du début du fichier : bloc YAML ordinaire.
        let moved = Document::new(vec![Block::paragraph("a"), doc.content[0].clone()]);
        assert!(export(&moved).contains("```yaml\ntype: lieu"));
    }

    #[test]
    fn blocs_reecrits_sans_echappements_inutiles() {
        let (doc, _) = import_with_source(WIKI);
        let md = export(&doc);
        assert!(md.contains("nom_de_fichier"), "{md}");
        assert!(md.contains("> [!a-trancher] Faut-il des remparts ?\\\n> Deux options."), "{md}");
        assert!(md.contains("| :-- | :-------: | --: |"), "{md}");
        // Puces du fichier d'origine.
        let (doc, source) = import_with_source(WIKI);
        let mut doc = doc;
        if let Block::BulletList { content } = &mut doc.content[4] {
            content.push(content[0].clone());
        }
        assert!(export_with_source(&doc, &source).contains("* premier\n* second\n* premier"));
        // Les liens et l'italique sont toujours échappés.
        assert_eq!(escape("[a](b) *c* _d_ <b>"), "\\[a\\](b) \\*c\\* \\_d\\_ \\<b>");
    }
}
