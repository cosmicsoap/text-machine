//! Lecture et écriture Word (`.docx`) pour Text Machine.
//!
//! Gardé : styles de titre (reconnus par Word dans son plan), police,
//! taille, couleurs, surlignage, gras/italique/souligné/barré, exposant et
//! indice, liens, alignement, interligne, retraits, listes (à puces,
//! numérotées, cases à cocher), citations, code, tableaux, images, sauts de
//! page, format de page, marges et numéros de page.

mod comments;
mod import;
mod notes;
mod prepare;

pub use import::{import, open, Imported};

use docx_rs::{
    AbstractNumbering, AlignmentType, BookmarkStart, BreakType, Delete, Docx, Footer, Footnote,
    Header, Hyperlink, HyperlinkType, IndentLevel, Insert, Level, LevelJc, LevelText, LineSpacing,
    LineSpacingType, NumberFormat, Numbering, NumberingId, PageMargin, PageNum, PageNumType,
    PageOrientationType, Paragraph, ParagraphBorder, ParagraphBorderPosition, ParagraphBorders,
    ParagraphChild, Pic, Run, RunFonts, Shading, SpecialIndentType, Start, Style, StyleType, Table,
    TableCell, TableOfContents, TableOfContentsItem, TableRow, VertAlignType,
};
use tm_model::links;
use tm_model::{
    Block, BlockStyle, Document, Inline, Mark, PageSetup, ParagraphStyle, StyleKind, StyleSheet,
};

#[derive(Debug, thiserror::Error)]
pub enum DocxError {
    #[error("impossible d'écrire le fichier : {0}")]
    Io(#[from] std::io::Error),
    #[error("impossible de créer le document Word : {0}")]
    Docx(String),
    /// Fichier coupé ou mal formé (téléchargement interrompu, disque plein…).
    #[error("ce fichier Word est abîmé ({0}). Ouvrez plutôt une sauvegarde, ou faites-le réparer par Word.")]
    Abime(String),
}

/// Citations : couleur du texte et du trait à gauche.
const QUOTE_TEXT: &str = "5F6670";
const QUOTE_BORDER: &str = "D6D9DE";
/// Styles Word des paragraphes de citation et des blocs de code.
pub(crate) const QUOTE_STYLE: &str = "Quote";
pub(crate) const CODE_STYLE: &str = "TMCode";
/// Police si la feuille de styles n'en donne aucune.
const DEFAULT_FONT: &str = tm_model::DEFAULT_FONT;
/// Styles Word des titres d'onglet (« TMTab1 » = onglet, « TMTab2 » =
/// sous-onglet…). Ils permettent de retrouver les onglets à l'ouverture.
pub(crate) const TAB_STYLE_PREFIX: &str = "TMTab";
/// Styles Word des styles créés par l'utilisateur : « TMStyle<id> » pour un
/// style de paragraphe, « TMChar<id> » pour un style de caractère.
/// Style Word des post-it (un paragraphe par post-it, surligné de sa
/// couleur). Il permet de les retrouver à l'ouverture.
pub(crate) const POSTIT_STYLE: &str = "TMPostit";
pub(crate) const CUSTOM_PARA_PREFIX: &str = "TMStyle";
pub(crate) const CUSTOM_CHAR_PREFIX: &str = "TMChar";
/// 1 mm en vingtièmes de point (unité de Word pour les longueurs).
const TWIPS_PER_MM: f64 = 1440.0 / 25.4;
/// Un cran de retrait : 1,27 cm, comme dans l'éditeur.
const INDENT_STEP_TWIPS: i32 = 720;
/// 1 pixel d'écran (96 ppp) en EMU, l'unité des images dans Word.
const EMU_PER_PX: f64 = 9525.0;

/// Exporte le document en `.docx` (le contenu du fichier).
pub fn export(doc: &Document, page: &PageSetup, styles: &StyleSheet) -> Result<Vec<u8>, DocxError> {
    let mut w = Writer::new(page, styles);
    w.headings = tm_model::headings_by_tab(&doc.content);
    w.comments = comments::CommentWriter::new(doc);
    for (i, block) in doc.content.iter().enumerate() {
        w.first = i == 0;
        if matches!(block, Block::TabTitle { .. }) {
            w.section += 1;
        }
        w.block(block, &Ctx::default());
    }
    let has_notes = w.has_notes;
    let has_header_rows = w.has_header_rows;
    let resolved = w.comments.resolved_paragraphs();
    let mut out = std::io::Cursor::new(Vec::new());
    w.docx
        .build()
        .pack(&mut out)
        .map_err(|e| DocxError::Docx(e.to_string()))?;
    // docx-rs range les fichiers du paquet sans les compresser : on le
    // refait une fois, compressé (un fichier plusieurs fois plus léger),
    // en profitant de ce passage pour les dernières retouches.
    let mut parts = notes::read_parts(&out.into_inner())?;
    if has_notes {
        notes::add_note_numbers(&mut parts);
    }
    if !resolved.is_empty() {
        comments::mark_resolved(&mut parts, &resolved);
    }
    if has_header_rows {
        repeat_header_rows(&mut parts);
    }
    name_jpeg_images(&mut parts);
    notes::write_parts(&parts)
}

/// docx-rs nomme toutes les images « .png ». Une photo gardée en JPEG
/// prend son vrai nom (« .jpeg »), et le paquet déclare ce type d'image,
/// pour que Word et LibreOffice la reconnaissent.
fn name_jpeg_images(parts: &mut [(String, Vec<u8>)]) {
    let mut renamed = Vec::new();
    for (name, data) in parts.iter_mut() {
        if name.starts_with("word/media/") && name.ends_with(".png") && data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            let file = name["word/".len()..].to_string();
            *name = format!("{}.jpeg", name.trim_end_matches(".png"));
            renamed.push(file);
        }
    }
    if renamed.is_empty() {
        return;
    }
    for (name, data) in parts.iter_mut() {
        if name.starts_with("word/_rels/") && name.ends_with(".rels") {
            let mut text = String::from_utf8_lossy(data).into_owned();
            for file in &renamed {
                let jpeg = format!("{}.jpeg", file.trim_end_matches(".png"));
                text = text.replace(&format!("\"{file}\""), &format!("\"{jpeg}\""));
            }
            *data = text.into_bytes();
        } else if name == "[Content_Types].xml" {
            let text = String::from_utf8_lossy(data);
            if !text.contains("Extension=\"jpeg\"") {
                let text = text.replacen(
                    "<Default ",
                    "<Default Extension=\"jpeg\" ContentType=\"image/jpeg\" /><Default ",
                    1,
                );
                *data = text.into_bytes();
            }
        }
    }
}

/// Lignes d'en-tête de tableau : le repère `<w:cantSplit />` posé à
/// l'écriture devient « ne pas couper + répéter en haut de chaque page ».
fn repeat_header_rows(parts: &mut [(String, Vec<u8>)]) {
    if let Some((_, xml)) = parts.iter_mut().find(|(n, _)| n == "word/document.xml") {
        let text = String::from_utf8_lossy(xml)
            .replace("<w:cantSplit />", "<w:cantSplit /><w:tblHeader />")
            .replace("<w:cantSplit/>", "<w:cantSplit/><w:tblHeader/>");
        *xml = text.into_bytes();
    }
}

/// Exporte le document dans un fichier `.docx`.
pub fn save(
    path: impl AsRef<std::path::Path>,
    doc: &Document,
    page: &PageSetup,
    styles: &StyleSheet,
) -> Result<(), DocxError> {
    std::fs::write(path, export(doc, page, styles)?)?;
    Ok(())
}

/// Ce qui s'applique aux paragraphes selon l'endroit où ils sont.
#[derive(Clone, Default)]
struct Ctx {
    /// Liste en cours : numérotation et niveau d'imbrication.
    list: Option<(usize, usize)>,
    /// Préfixe d'une case à cocher (☐ ou ☑).
    task: Option<&'static str>,
    quote_level: i32,
    code: bool,
    /// Cellule d'en-tête de tableau : texte en gras.
    bold: bool,
    /// Paragraphe de titre ou de style personnalisé : le style Word donne
    /// déjà la mise en forme.
    heading: bool,
}

struct Writer {
    docx: Docx,
    next_numbering: usize,
    content_width_px: f64,
    /// Gras, italique et couleur du texte normal (Word ne les met pas dans
    /// les réglages par défaut : on les ajoute à chaque morceau de texte).
    normal: ParagraphStyle,
    /// Premier bloc du document (pas de saut de page avant un onglet).
    first: bool,
    sheet: StyleSheet,
    /// Titres de chaque onglet, pour les tables des matières.
    headings: Vec<Vec<(u8, String)>>,
    /// Onglet en cours (index dans `headings`).
    section: usize,
    has_notes: bool,
    /// Lignes d'en-tête de tableau à marquer « répéter » après coup.
    has_header_rows: bool,
    /// Commentaires dans la marge : début et fin de chaque plage.
    comments: comments::CommentWriter,
    /// Signets déjà posés (un seul par nom : le premier titre l'emporte).
    bookmarks: std::collections::HashSet<String>,
}

/// Espacement Word (vingtièmes de point) d'un style.
fn spacing(style: &ParagraphStyle) -> LineSpacing {
    LineSpacing::new()
        .line_rule(LineSpacingType::Auto)
        .line((style.line_height * 240.0).round() as i32)
        .before((style.space_before * 20.0).round() as u32)
        .after((style.space_after * 20.0).round() as u32)
}

/// Style Word de paragraphe à partir d'un style de la feuille.
fn word_style(id: &str, name: &str, style: &ParagraphStyle) -> Style {
    let s = Style::new(id, StyleType::Paragraph)
        .name(name)
        .based_on("Normal")
        .next("Normal")
        .q_format(true)
        .line_spacing(spacing(style));
    paragraph_props(run_props(s, style), style)
}

/// Style Word de caractère.
fn word_char_style(id: &str, name: &str, style: &ParagraphStyle) -> Style {
    let s = Style::new(id, StyleType::Character)
        .name(name)
        .q_format(true);
    run_props(s, style)
}

/// Nom Word d'une graisse : « Lexend Light », « Lexend SemiBold »… Word
/// désigne les graisses autres que normal et gras par ce nom de police.
pub(crate) const WEIGHT_NAMES: [(u16, &str); 7] = [
    (100, "Thin"),
    (200, "ExtraLight"),
    (300, "Light"),
    (500, "Medium"),
    (600, "SemiBold"),
    (800, "ExtraBold"),
    (900, "Black"),
];

/// La police Word et le gras d'une famille dans une graisse.
fn word_font(family: &str, weight: u16) -> (String, bool) {
    let rounded = ((weight as f64 / 100.0).round() as u16).clamp(1, 9) * 100;
    match WEIGHT_NAMES.iter().find(|(w, _)| *w == rounded) {
        Some((_, suffix)) => (format!("{family} {suffix}"), false),
        None => (family.to_string(), rounded == 700),
    }
}

/// Mise en forme des caractères d'un style Word.
fn run_props(mut s: Style, style: &ParagraphStyle) -> Style {
    s = s.size((style.font_size * 2.0).round() as usize);
    let weight = style.weight();
    let (font, bold) = match style.font_family.as_deref() {
        Some(family) => {
            let (font, bold) = word_font(family, weight);
            (Some(font), bold)
        }
        None => (None, weight >= 600),
    };
    if let Some(font) = font {
        s = s.fonts(fonts(&font));
    }
    if bold {
        s = s.bold();
    }
    if style.italic {
        s = s.italic();
    }
    if let Some(c) = hex(style.color.as_deref()) {
        s = s.color(c);
    }
    if style.underline {
        s = s.underline("single");
    }
    let mut rp = std::mem::take(&mut s.run_property);
    if style.strike {
        rp = rp.strike();
    }
    if let Some(c) = hex(style.highlight.as_deref()) {
        rp = rp.shading(Shading::new().fill(c));
    }
    if let Some(ls) = style.letter_spacing.filter(|v| *v != 0.0) {
        rp = rp.character_spacing((ls * 20.0).round() as i32);
    }
    if style.text_transform.as_deref() == Some("uppercase") {
        rp = rp.caps();
    }
    match style.vertical_align.as_deref() {
        Some("super") => rp = rp.vert_align(VertAlignType::SuperScript),
        Some("sub") => rp = rp.vert_align(VertAlignType::SubScript),
        _ => {}
    }
    s.run_property = rp;
    s
}

/// Alignement et retraits d'un style de paragraphe Word.
fn paragraph_props(mut s: Style, style: &ParagraphStyle) -> Style {
    if let Some(align) = style.text_align.as_deref() {
        s = s.align(alignment(align));
    }
    let tw = |cm: Option<f64>| cm.map(|v| (v * 10.0 * TWIPS_PER_MM).round() as i32);
    let (left, right) = (tw(style.indent_left), tw(style.indent_right));
    let special = tw(style.first_line_indent).filter(|v| *v != 0).map(|v| {
        if v > 0 {
            SpecialIndentType::FirstLine(v)
        } else {
            SpecialIndentType::Hanging(-v)
        }
    });
    if left.is_some() || right.is_some() || special.is_some() {
        s = s.indent(left, special, right, None);
    }
    s
}

fn alignment(align: &str) -> AlignmentType {
    match align {
        "center" => AlignmentType::Center,
        "right" => AlignmentType::Right,
        "justify" => AlignmentType::Both,
        _ => AlignmentType::Left,
    }
}

impl Writer {
    fn new(page: &PageSetup, sheet: &StyleSheet) -> Self {
        let (w_mm, h_mm) = page.dimensions_mm();
        let m = &page.margins;
        let twips = |mm: f64| (mm * TWIPS_PER_MM).round() as i32;
        let mut docx = Docx::new()
            .page_size(twips(w_mm) as u32, twips(h_mm) as u32)
            .page_margin(
                PageMargin::new()
                    .top(twips(m.top))
                    .bottom(twips(m.bottom))
                    .left(twips(m.left))
                    .right(twips(m.right))
                    .header(twips(m.top / 2.0))
                    .footer(twips(m.bottom / 2.0)),
            )
            // Police du texte normal, avec sa graisse (« Lexend Light »).
            .default_fonts(fonts(
                &word_font(
                    sheet.normal.font_family.as_deref().unwrap_or(DEFAULT_FONT),
                    sheet.normal.weight(),
                )
                .0,
            ))
            .default_size((sheet.normal.font_size * 2.0).round() as usize)
            .default_line_spacing(spacing(&sheet.normal));
        // Style « Normal » : alignement et retraits du texte normal.
        let normal = paragraph_props(Style::new("Normal", StyleType::Paragraph), &sheet.normal);
        match docx
            .styles
            .styles
            .iter_mut()
            .find(|s| s.style_id == "Normal")
        {
            Some(s) => s.paragraph_property = normal.paragraph_property,
            None => docx = docx.add_style(normal.name("Normal")),
        }
        if page.landscape {
            docx = docx.page_orient(PageOrientationType::Landscape);
        }
        // En-tête et pied de page : texte centré, une ligne par paragraphe,
        // le numéro de page en dernier.
        let lines = |text: &str| -> Vec<Paragraph> {
            text.lines()
                .map(|line| {
                    Paragraph::new()
                        .align(AlignmentType::Center)
                        .add_run(Run::new().add_text(line).size(20))
                })
                .collect()
        };
        if !page.header.trim().is_empty() {
            let mut header = Header::new();
            for p in lines(&page.header) {
                header = header.add_paragraph(p);
            }
            docx = docx.header(header);
        }
        if page.page_numbers || !page.footer.trim().is_empty() {
            let mut footer = Footer::new();
            if !page.footer.trim().is_empty() {
                for p in lines(&page.footer) {
                    footer = footer.add_paragraph(p);
                }
            }
            if page.page_numbers {
                footer = footer.add_paragraph(
                    Paragraph::new()
                        .align(AlignmentType::Center)
                        .add_page_num(PageNum::new()),
                );
            }
            docx = docx.footer(footer);
        }
        if page.first_page_number != 1 {
            docx = docx.page_num_type(PageNumType::new().start(page.first_page_number));
        }
        if page.different_first_page {
            docx = docx
                .first_header(Header::new())
                .first_footer(Footer::new())
                .title_pg();
        }
        // Styles de titre : ceux de la feuille de styles, avec un niveau de
        // plan pour que Word les montre dans son volet de navigation.
        for (level, id, name, outline) in [
            (1, "Title", "Title", 0),
            (2, "Heading1", "heading 1", 0),
            (3, "Heading2", "heading 2", 1),
            (4, "Heading3", "heading 3", 2),
            (5, "Heading4", "heading 4", 3),
            (6, "Heading5", "heading 5", 4),
        ] {
            let style = word_style(id, name, sheet.heading(level)).outline_lvl(outline);
            docx = docx.add_style(style);
        }
        // Citation et code : les paragraphes d'une citation, les blocs de code.
        docx = docx.add_style(word_style(QUOTE_STYLE, "Quote", &sheet.quote));
        docx = docx.add_style(word_style(CODE_STYLE, "TM Code", &sheet.code));
        // Styles créés par l'utilisateur.
        for custom in &sheet.custom {
            let style = match custom.kind {
                StyleKind::Paragraph => word_style(
                    &format!("{CUSTOM_PARA_PREFIX}{}", custom.id),
                    &custom.name,
                    &custom.style,
                ),
                StyleKind::Character => word_char_style(
                    &format!("{CUSTOM_CHAR_PREFIX}{}", custom.id),
                    &custom.name,
                    &custom.style,
                ),
            };
            docx = docx.add_style(style);
        }
        // Titres d'onglet : comme le « Titre », en plus gras.
        for level in 1..=tm_model::MAX_TAB_LEVEL {
            let base = sheet.heading(level);
            let style = ParagraphStyle {
                bold: true,
                space_before: 0.0,
                ..base.clone()
            };
            let name = match level {
                1 => "TM Onglet".to_string(),
                n => format!("TM Sous-onglet {}", n - 1),
            };
            let id = format!("{TAB_STYLE_PREFIX}{level}");
            docx = docx.add_style(word_style(&id, &name, &style).outline_lvl(level as usize - 1));
        }
        // Post-it : un petit texte encadré, un paragraphe par post-it.
        let postit = ParagraphStyle {
            font_size: (sheet.normal.font_size - 1.0).max(8.0),
            space_before: 0.0,
            space_after: 8.0,
            line_height: 1.2,
            ..sheet.normal.clone()
        };
        docx = docx.add_style(word_style(POSTIT_STYLE, "TM Post-it", &postit));
        Self {
            docx,
            // Le numéro 1 est déjà pris par la numérotation par défaut de docx-rs.
            next_numbering: 2,
            content_width_px: (w_mm - m.left - m.right) * 96.0 / 25.4,
            normal: sheet.normal.clone(),
            first: true,
            sheet: sheet.clone(),
            headings: Vec::new(),
            section: 0,
            has_notes: false,
            has_header_rows: false,
            comments: comments::CommentWriter::default(),
            bookmarks: Default::default(),
        }
    }

    fn block(&mut self, block: &Block, ctx: &Ctx) {
        match block {
            Block::Paragraph { attrs, content } => {
                let custom = attrs.custom_style.as_deref().filter(|id| {
                    self.sheet
                        .custom(id)
                        .is_some_and(|c| c.kind == StyleKind::Paragraph)
                });
                let p = match custom {
                    Some(id) => {
                        let inner = Ctx {
                            heading: true,
                            ..ctx.clone()
                        };
                        self.paragraph(attrs, content, &inner)
                            .style(&format!("{CUSTOM_PARA_PREFIX}{id}"))
                    }
                    // Dans une citation : le style Word « Quote ».
                    None if ctx.quote_level > 0 => {
                        let inner = Ctx {
                            heading: true,
                            ..ctx.clone()
                        };
                        self.paragraph(attrs, content, &inner).style(QUOTE_STYLE)
                    }
                    None => self.paragraph(attrs, content, ctx),
                };
                self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
            }
            Block::Heading { attrs, content } => {
                let style = match attrs.level {
                    1 => "Title",
                    2 => "Heading1",
                    3 => "Heading2",
                    4 => "Heading3",
                    5 => "Heading4",
                    _ => "Heading5",
                };
                let inner = Ctx {
                    heading: true,
                    ..ctx.clone()
                };
                let p = self.paragraph(&attrs.style, content, &inner).style(style);
                let p = self.bookmark(p, &plain_text(content));
                self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
            }
            Block::TabTitle { attrs } => {
                // Chaque onglet commence sur une nouvelle page.
                let style = format!(
                    "{TAB_STYLE_PREFIX}{}",
                    attrs.level.clamp(1, tm_model::MAX_TAB_LEVEL)
                );
                let p = Paragraph::new()
                    .style(&style)
                    .page_break_before(!self.first)
                    .add_run(Run::new().add_text(&attrs.title));
                let p = self.bookmark(p, &attrs.title);
                self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
            }
            Block::Blockquote { content } => {
                let inner = Ctx {
                    quote_level: ctx.quote_level + 1,
                    ..ctx.clone()
                };
                for b in content {
                    self.block(b, &inner);
                }
            }
            Block::BulletList { content } => self.list(content, ctx, false, 1),
            Block::OrderedList { attrs, content } => {
                self.list(content, ctx, true, attrs.start as usize)
            }
            Block::TaskList { content } => {
                for item in content {
                    if let Block::TaskItem { attrs, content } = item {
                        let inner = Ctx {
                            task: Some(if attrs.checked { "☑ " } else { "☐ " }),
                            ..ctx.clone()
                        };
                        self.item(content, &inner, ctx);
                    }
                }
            }
            Block::ListItem { content } | Block::TaskItem { content, .. } => {
                for b in content {
                    self.block(b, ctx);
                }
            }
            Block::CodeBlock { content, .. } => {
                let inner = Ctx {
                    code: true,
                    ..ctx.clone()
                };
                let p = self
                    .paragraph(&BlockStyle::default(), content, &inner)
                    .style(CODE_STYLE);
                self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
            }
            Block::HorizontalRule => {
                let p = Paragraph::new()
                    .align(AlignmentType::Center)
                    .add_run(Run::new().add_text("⁂").color("9AA0A6"));
                self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
            }
            Block::PageBreak => {
                let p = Paragraph::new().add_run(Run::new().add_break(BreakType::Page));
                self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
            }
            Block::Image { attrs } => {
                if let Some(run) = self.image_run(&attrs.src, attrs.width, attrs.height) {
                    let p = Paragraph::new().add_run(run);
                    self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
                }
            }
            Block::Table { content } => {
                let table = self.table(content);
                self.docx = std::mem::take(&mut self.docx).add_table(table);
            }
            Block::TableRow { .. } | Block::TableCell { .. } | Block::TableHeader { .. } => {}
            Block::PostitBoard { content } => {
                for b in content {
                    self.block(b, ctx);
                }
            }
            Block::Postit { attrs, content } => {
                // Le texte, surligné de la couleur du post-it (« ¶ » vide :
                // une espace insécable, pour garder la couleur visible).
                let fill = tm_model::postits::postit_hex(&attrs.color)
                    .trim_start_matches('#')
                    .to_uppercase();
                let text = tm_model::postits::postit_text(content);
                let text = if text.is_empty() {
                    "\u{a0}".to_string()
                } else {
                    text
                };
                let mut p = Paragraph::new().style(POSTIT_STYLE);
                for (i, line) in text.split('\n').enumerate() {
                    let mut run = Run::new();
                    if i > 0 {
                        run = run.add_break(BreakType::TextWrapping);
                    }
                    let run = run.add_text(line).shading(Shading::new().fill(&fill));
                    p = p.add_run(run);
                }
                self.docx = std::mem::take(&mut self.docx).add_paragraph(p);
            }
            Block::TableOfContents => {
                // Un vrai sommaire Word (champ TOC) : Word le met à jour avec
                // les numéros de page (clic droit > Mettre à jour le champ).
                let mut toc = TableOfContents::new()
                    .heading_styles_range(1, 3)
                    .alias("Table des matières");
                for (level, text) in self.headings.get(self.section).into_iter().flatten() {
                    toc = toc.add_item(
                        TableOfContentsItem::new()
                            .text(text)
                            .level(*level as usize - 1),
                    );
                }
                self.docx = std::mem::take(&mut self.docx).add_table_of_contents(toc);
            }
        }
    }

    /// Une liste : chaque liste numérotée a sa propre numérotation (pour
    /// recommencer à son numéro de départ).
    fn list(&mut self, items: &[Block], ctx: &Ctx, ordered: bool, start: usize) {
        let id = self.next_numbering;
        self.next_numbering += 1;
        let mut numbering = AbstractNumbering::new(id);
        for level in 0..9 {
            let (format, text) = if ordered {
                let format = ["decimal", "lowerLetter", "lowerRoman"][level % 3];
                (format, format!("%{}.", level + 1))
            } else {
                ("bullet", ["•", "◦", "▪"][level % 3].to_string())
            };
            let indent = 720 * (level as i32 + 1);
            numbering = numbering.add_level(
                Level::new(
                    level,
                    Start::new(if level == 0 { start } else { 1 }),
                    NumberFormat::new(format),
                    LevelText::new(text),
                    LevelJc::new("left"),
                )
                .indent(
                    Some(indent),
                    Some(SpecialIndentType::Hanging(360)),
                    None,
                    None,
                ),
            );
        }
        self.docx = std::mem::take(&mut self.docx)
            .add_abstract_numbering(numbering)
            .add_numbering(Numbering::new(id, id));

        let depth = ctx.list.map(|(_, d)| d + 1).unwrap_or(0);
        let inner = Ctx {
            list: Some((id, depth)),
            task: None,
            ..ctx.clone()
        };
        for item in items {
            if let Block::ListItem { content } = item {
                self.item(content, &inner, ctx);
            }
        }
    }

    /// Un élément de liste : le premier paragraphe porte la puce (ou la
    /// case), les suivants sont simplement en retrait.
    fn item(&mut self, content: &[Block], first_ctx: &Ctx, outer: &Ctx) {
        for (i, b) in content.iter().enumerate() {
            if i == 0 {
                self.block(b, first_ctx);
            } else {
                let rest = Ctx {
                    list: first_ctx.list.or(outer.list),
                    task: None,
                    ..first_ctx.clone()
                };
                self.block(b, &rest);
            }
        }
    }

    /// Pose sur un titre (ou un titre d'onglet) le signet que visent les
    /// liens `#…` (voir `tm_model::links`).
    fn bookmark(&mut self, p: Paragraph, title: &str) -> Paragraph {
        let name = links::bookmark_name(title);
        if name.len() <= links::BOOKMARK_PREFIX.len() || !self.bookmarks.insert(name.clone()) {
            return p;
        }
        // Les numéros des commentaires et des signets sont indépendants.
        let id = 9000 + self.bookmarks.len();
        let mut p = p;
        p.children.insert(
            0,
            ParagraphChild::BookmarkStart(BookmarkStart::new(id, name)),
        );
        p.add_bookmark_end(id)
    }

    fn paragraph(&mut self, style: &BlockStyle, content: &[Inline], ctx: &Ctx) -> Paragraph {
        let mut p = Paragraph::new();
        if let Some((id, level)) = ctx.list {
            if ctx.task.is_none() {
                p = p.numbering(NumberingId::new(id), IndentLevel::new(level));
            }
        }
        if let Some(align) = style.text_align.as_deref() {
            p = p.align(alignment(align));
        }
        let indent = style.indent.unwrap_or(0) as i32 * INDENT_STEP_TWIPS
            + ctx.quote_level * INDENT_STEP_TWIPS
            + if ctx.task.is_some() {
                ctx.list.map(|(_, d)| d as i32 + 1).unwrap_or(0) * INDENT_STEP_TWIPS
            } else {
                0
            };
        if indent > 0 && ctx.list.is_none() || ctx.task.is_some() && indent > 0 {
            p = p.indent(Some(indent), None, None, None);
        }
        if let Some(lh) = style
            .line_height
            .as_deref()
            .and_then(|v| v.parse::<f64>().ok())
        {
            p = p.line_spacing(
                LineSpacing::new()
                    .line_rule(LineSpacingType::Auto)
                    .line((lh * 240.0).round() as i32),
            );
        }
        if let Some(prefix) = ctx.task {
            p = p.add_run(Run::new().add_text(prefix));
        }
        for inline in content {
            p = match inline {
                Inline::HardBreak => p.add_run(Run::new().add_break(BreakType::TextWrapping)),
                Inline::Footnote { attrs } => {
                    self.has_notes = true;
                    p.add_run(footnote_run(&attrs.content))
                }
                Inline::Text { text, marks } => {
                    p = self.comments.start(p, marks);
                    let run = self.run(text, marks, ctx);
                    let p = self.write_text(p, run, marks);
                    self.comments.end(p, marks)
                }
            };
        }
        if ctx.quote_level > 0 {
            // Citation : un trait gris à gauche, comme à l'écran.
            p.property = p.property.set_borders(
                ParagraphBorders::with_empty().set(
                    ParagraphBorder::new(ParagraphBorderPosition::Left)
                        .size(18)
                        .space(8)
                        .color(QUOTE_BORDER),
                ),
            );
        }
        p
    }

    /// Un morceau de texte : suggestion, lien, ou texte simple.
    fn write_text(&self, p: Paragraph, run: Run, marks: &[Mark]) -> Paragraph {
        let change = marks.iter().find_map(|m| match m {
            Mark::Insertion { attrs } => Some((true, attrs)),
            Mark::Deletion { attrs } => Some((false, attrs)),
            _ => None,
        });
        if let Some((inserted, change)) = change {
            let author = change.word_author();
            let date = if change.date.is_empty() {
                "2026-01-01T00:00:00Z"
            } else {
                &change.date
            };
            return if inserted {
                p.add_insert(Insert::new(run).author(&author).date(date))
            } else {
                p.add_delete(Delete::new().author(&author).date(date).add_run(run))
            };
        }
        match marks.iter().find_map(|m| match m {
            Mark::Link { attrs } => Some(attrs.href.clone()),
            _ => None,
        }) {
            // Lien vers un titre ou un onglet : vers son signet Word.
            Some(href) if href.starts_with('#') => match links::bookmark_of_href(&href) {
                Some(name) => {
                    p.add_hyperlink(Hyperlink::new(name, HyperlinkType::Anchor).add_run(run))
                }
                None => p.add_run(run),
            },
            Some(href) => {
                p.add_hyperlink(Hyperlink::new(href, HyperlinkType::External).add_run(run))
            }
            None => p.add_run(run),
        }
    }

    fn run(&self, text: &str, marks: &[Mark], ctx: &Ctx) -> Run {
        // Les retours à la ligne d'un bloc de code deviennent des sauts de ligne.
        let mut run = Run::new();
        let deleted = marks.iter().any(|m| matches!(m, Mark::Deletion { .. }));
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                run = run.add_break(BreakType::TextWrapping);
            }
            run = if deleted {
                run.add_delete_text(line)
            } else {
                run.add_text(line)
            };
        }
        if ctx.bold {
            run = run.bold();
        }
        let char_style = marks.iter().find_map(|m| match m {
            Mark::CharStyle { attrs } if self.sheet.custom(&attrs.id).is_some() => {
                Some(attrs.id.as_str())
            }
            _ => None,
        });
        if let Some(id) = char_style {
            run = run.style(&format!("{CUSTOM_CHAR_PREFIX}{id}"));
        }
        if !ctx.heading && !ctx.code && char_style.is_none() {
            if self.normal.bold {
                run = run.bold();
            }
            if self.normal.italic {
                run = run.italic();
            }
            if let Some(c) = hex(self.normal.color.as_deref()) {
                run = run.color(c);
            }
        }
        if ctx.quote_level > 0 && !ctx.heading && char_style.is_none() {
            run = run.color(QUOTE_TEXT);
        }
        for mark in marks {
            run = match mark {
                Mark::Bold => run.bold(),
                Mark::Italic => run.italic(),
                Mark::Underline => run.underline("single"),
                Mark::Strike => run.strike(),
                Mark::Code => run.fonts(fonts("Courier New")),
                Mark::Link { attrs } => match links::chip_color(attrs.chip.as_deref()) {
                    // Étiquette : fond coloré, sans soulignement.
                    Some(bg) => run
                        .color(links::chip_ink(&bg).trim_start_matches('#'))
                        .shading(Shading::new().fill(bg.trim_start_matches('#').to_uppercase())),
                    None => run.color("1155CC").underline("single"),
                },
                Mark::CharStyle { .. }
                | Mark::Insertion { .. }
                | Mark::Deletion { .. }
                | Mark::Comment { .. } => run,
                // Note de travail : du « texte masqué » de Word, qui ne
                // s'affiche ni ne s'imprime par défaut, et redevient une
                // note à l'ouverture dans Text Machine.
                Mark::Annotation => run.vanish(),
                Mark::Superscript => {
                    run.run_property = run.run_property.vert_align(VertAlignType::SuperScript);
                    run
                }
                Mark::Subscript => {
                    run.run_property = run.run_property.vert_align(VertAlignType::SubScript);
                    run
                }
                Mark::Highlight { attrs } => run.shading(
                    Shading::new()
                        .fill(hex(attrs.color.as_deref()).unwrap_or_else(|| "FFF3A3".into())),
                ),
                Mark::TextStyle { attrs } => {
                    let weight = attrs
                        .font_weight
                        .as_deref()
                        .and_then(|w| w.trim().parse::<u16>().ok());
                    let family = attrs
                        .font_family
                        .as_deref()
                        .map(|f| f.trim_matches(['"', '\'']).to_string());
                    match (family, weight) {
                        (Some(family), None) => run = run.fonts(fonts(&family)),
                        (family, Some(weight)) => {
                            // Sans police choisie : celle du style du texte.
                            let family = family
                                .or_else(|| self.sheet.font_of(&self.normal).map(str::to_string));
                            if let Some(family) = family {
                                let (font, bold) = word_font(&family, weight);
                                run = run.fonts(fonts(&font));
                                if bold {
                                    run = run.bold();
                                }
                            }
                        }
                        (None, None) => {}
                    }
                    if let Some(size) = attrs.font_size.as_deref().and_then(points) {
                        run = run.size((size * 2.0).round() as usize);
                    }
                    if let Some(color) = hex(attrs.color.as_deref()) {
                        run = run.color(color);
                    }
                    if let Some(bg) = hex(attrs.background_color.as_deref()) {
                        run = run.shading(Shading::new().fill(bg));
                    }
                    run
                }
            };
        }
        run
    }

    fn table(&mut self, rows: &[Block]) -> Table {
        let cell_attrs = |cell: &Block| match cell {
            Block::TableCell { attrs, .. } | Block::TableHeader { attrs, .. } => attrs.clone(),
            _ => tm_model::CellAttrs::default(),
        };
        let rows: Vec<&Vec<Block>> = rows
            .iter()
            .filter_map(|row| match row {
                Block::TableRow { content } => Some(content),
                _ => None,
            })
            .collect();
        // Nombre de colonnes de la grille : la plus large des lignes, en
        // comptant les cases fusionnées.
        let cols = rows
            .first()
            .map(|r| r.iter().map(|c| cell_attrs(c).colspan.max(1) as usize).sum::<usize>())
            .unwrap_or(1)
            .max(1);
        // Largeurs réglées à la souris (première ligne), sinon parts égales.
        let total_twips = (self.content_width_px * 15.0) as usize;
        let mut grid = vec![total_twips / cols; cols];
        if let Some(first) = rows.first() {
            let widths: Vec<Option<u32>> = first
                .iter()
                .flat_map(|c| {
                    let a = cell_attrs(c);
                    (0..a.colspan.max(1) as usize)
                        .map(move |i| a.colwidth.as_ref().and_then(|w| w.get(i).copied()).filter(|w| *w > 0))
                })
                .collect();
            if widths.len() == cols && widths.iter().all(Option::is_some) {
                grid = widths.iter().map(|w| w.unwrap() as usize * 15).collect();
            }
        }

        // Cases fusionnées verticalement : Word veut une case « suite » à la
        // même place dans chaque ligne couverte.
        let mut covered: Vec<Vec<Option<usize>>> = vec![vec![None; cols]; rows.len()];
        let mut out = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let mut cells = Vec::new();
            let mut col = 0;
            let mut iter = row.iter().peekable();
            let header_row = !row.is_empty() && row.iter().all(|c| matches!(c, Block::TableHeader { .. }));
            loop {
                // D'abord les cases couvertes par une fusion d'au-dessus.
                while col < cols {
                    let Some(span) = covered[r][col] else { break };
                    let mut tc = TableCell::new()
                        .vertical_merge(docx_rs::VMergeType::Continue)
                        .width(grid[col..(col + span).min(cols)].iter().sum(), docx_rs::WidthType::Dxa)
                        .add_paragraph(Paragraph::new());
                    if span > 1 {
                        tc = tc.grid_span(span);
                    }
                    cells.push(tc);
                    col += span;
                }
                let Some(cell) = iter.next() else { break };
                let a = cell_attrs(cell);
                let span = (a.colspan.max(1) as usize).min(cols.saturating_sub(col).max(1));
                let mut tc = self.cell(cell).width(
                    grid[col.min(cols - 1)..(col + span).min(cols)].iter().sum(),
                    docx_rs::WidthType::Dxa,
                );
                if span > 1 {
                    tc = tc.grid_span(span);
                }
                if a.rowspan > 1 {
                    tc = tc.vertical_merge(docx_rs::VMergeType::Restart);
                    for below in covered.iter_mut().skip(r + 1).take(a.rowspan as usize - 1) {
                        if col < cols {
                            below[col] = Some(span);
                        }
                    }
                }
                cells.push(tc);
                col += span;
            }
            let mut tr = TableRow::new(cells);
            if header_row {
                // Repère remplacé par « répéter en haut de chaque page »
                // (`<w:tblHeader/>`, que docx-rs ne sait pas écrire).
                tr = tr.cant_split();
                self.has_header_rows = true;
            }
            out.push(tr);
        }
        Table::new(out).set_grid(grid)
    }

    fn cell(&mut self, cell: &Block) -> TableCell {
        let (content, header) = match cell {
            Block::TableCell { content, .. } => (content, false),
            Block::TableHeader { content, .. } => (content, true),
            _ => return TableCell::new().add_paragraph(Paragraph::new()),
        };
        let mut tc = TableCell::new();
        if header {
            tc = tc.shading(Shading::new().fill("F1F3F4"));
        }
        let mut any = false;
        for b in content {
            let p = match b {
                Block::Paragraph { attrs, content }
                | Block::Heading {
                    attrs: tm_model::HeadingAttrs { style: attrs, .. },
                    content,
                } => {
                    let ctx = Ctx {
                        bold: header,
                        ..Ctx::default()
                    };
                    self.paragraph(attrs, content, &ctx)
                }
                Block::Image { attrs } => {
                    match self.image_run(&attrs.src, attrs.width, attrs.height) {
                        Some(run) => Paragraph::new().add_run(run),
                        None => continue,
                    }
                }
                other => Paragraph::new().add_run(
                    Run::new().add_text(Document::new(vec![other.clone()]).plain_text().trim_end()),
                ),
            };
            tc = tc.add_paragraph(p);
            any = true;
        }
        if !any {
            tc = tc.add_paragraph(Paragraph::new());
        }
        tc
    }

    /// Une image `data:` (base64). Les autres adresses sont ignorées : pas
    /// de téléchargement, l'application fonctionne hors ligne.
    fn image_run(&self, src: &str, width: Option<f64>, height: Option<f64>) -> Option<Run> {
        let (_, bytes) = tm_model::images::decode_data_url(src)?;
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?;
        // PNG et JPEG (les photos) sont gardés tels quels : on ne lit que
        // leur taille. Les autres (GIF, WebP…) sont convertis en PNG, que
        // Word sait toujours afficher.
        let (image, (w, h)) = match reader.format() {
            Some(image::ImageFormat::Png | image::ImageFormat::Jpeg) => {
                let size = reader.into_dimensions().ok()?;
                (bytes, size)
            }
            _ => {
                let img = reader.decode().ok()?;
                let mut png = std::io::Cursor::new(Vec::new());
                img.write_to(&mut png, image::ImageFormat::Png).ok()?;
                (png.into_inner(), (img.width(), img.height()))
            }
        };
        let (w, h) = (w as f64, h as f64);
        // Taille affichée : celle réglée dans l'éditeur, sinon la taille
        // réelle, sans dépasser la largeur de la page.
        let mut dw = width.unwrap_or(w);
        let mut dh = height.unwrap_or(dw * h / w.max(1.0));
        if dw > self.content_width_px {
            dh *= self.content_width_px / dw;
            dw = self.content_width_px;
        }
        let pic = Pic::new_with_dimensions(image, w as u32, h as u32)
            .size((dw * EMU_PER_PX) as u32, (dh * EMU_PER_PX) as u32);
        Some(Run::new().add_image(pic))
    }
}

/// Appel de note : un numéro en exposant, et le texte de la note (une
/// ligne = un paragraphe), que Word place en bas de page.
fn footnote_run(content: &str) -> Run {
    let mut note = Footnote::new();
    for (i, line) in content.split('\n').enumerate() {
        let mut p = Paragraph::new();
        if i == 0 {
            // Remplacé par le numéro de la note (voir `notes`).
            let mut number = Run::new().add_text(notes::NUMBER_MARK);
            number.run_property = number.run_property.vert_align(VertAlignType::SuperScript);
            p = p.add_run(number).add_run(Run::new().add_text(" "));
        }
        note.add_content(p.add_run(Run::new().add_text(line).size(20)));
    }
    let mut run = Run::new().add_footnote_reference(note);
    run.run_property = run.run_property.vert_align(VertAlignType::SuperScript);
    run
}

fn fonts(name: &str) -> RunFonts {
    RunFonts::new()
        .ascii(name)
        .hi_ansi(name)
        .cs(name)
        .east_asia(name)
}

/// `#c0392b` → `C0392B` ; les couleurs CSS nommées ou `rgb()` sont ignorées.
fn hex(color: Option<&str>) -> Option<String> {
    let c = color?.trim().strip_prefix('#')?;
    let c = match c.len() {
        3 => c.chars().flat_map(|ch| [ch, ch]).collect(),
        6 => c.to_string(),
        _ => return None,
    };
    c.chars()
        .all(|ch| ch.is_ascii_hexdigit())
        .then(|| c.to_uppercase())
}

/// `"14pt"` → 14 ; `"16px"` → 12.
fn points(size: &str) -> Option<f64> {
    let size = size.trim();
    if let Some(v) = size.strip_suffix("pt") {
        v.trim().parse().ok()
    } else if let Some(v) = size.strip_suffix("px") {
        v.trim().parse::<f64>().ok().map(|px| px * 0.75)
    } else {
        size.parse().ok()
    }
}

/// Le texte d'un titre, sans mise en forme.
fn plain_text(content: &[Inline]) -> String {
    content
        .iter()
        .filter_map(|i| match i {
            Inline::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use std::io::Read;

    pub(crate) fn document_xml(bytes: &[u8]) -> String {
        let mut zip = zip_reader(bytes);
        let mut xml = String::new();
        zip.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        xml
    }

    pub(crate) fn zip_reader(bytes: &[u8]) -> zip::ZipArchive<std::io::Cursor<&[u8]>> {
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap()
    }

    #[test]
    fn exporte_un_document_complet() {
        let json = include_str!("../../tm-model/tests/fixtures/tiptap-formatting.json");
        let mut doc = Document::from_json(json).unwrap();
        let tables = include_str!("../../tm-model/tests/fixtures/tiptap-table-image.json");
        doc.content
            .extend(Document::from_json(tables).unwrap().content);
        doc.content.push(Block::PageBreak);
        doc.content.push(Block::heading(2, "Chapitre"));

        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let xml = document_xml(&bytes);
        assert!(xml.contains("Bonjour le monde"));
        assert!(xml.contains(r#"<w:rFonts w:ascii="Arial""#));
        assert!(xml.contains(r#"<w:color w:val="2266AA""#));
        assert!(xml.contains(r#"<w:jc w:val="center""#));
        assert!(xml.contains("<w:tbl>"));
        assert!(xml.contains("Ada"));
        assert!(xml.contains(r#"<w:br w:type="page""#));
        assert!(xml.contains(r#"<w:pStyle w:val="Heading1""#));
        assert!(xml.contains("☐ "));
        // Format A4 en vingtièmes de point.
        assert!(xml.contains(r#"<w:pgSz w:w="11906" w:h="16838""#));
    }

    #[test]
    fn exporte_une_image_en_base64() {
        // PNG de 1 × 1 pixel.
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        let doc = Document::new(vec![Block::Image {
            attrs: tm_model::ImageAttrs {
                src: format!("data:image/png;base64,{png}"),
                alt: None,
                title: None,
                width: Some(100.0),
                height: None,
            },
        }]);
        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let zip = zip_reader(&bytes);
        assert!(zip.file_names().any(|n| n.starts_with("word/media/")));
    }

    #[test]
    fn paquet_compresse_et_photo_gardee_en_jpeg() {
        // Une petite photo JPEG (8 × 8 pixels), fabriquée pour le test.
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(8, 8, |x, y| image::Rgb([x as u8 * 30, y as u8 * 30, 90]))
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let jpeg = jpeg.into_inner();
        let mut content: Vec<Block> = (0..200).map(|i| Block::paragraph(format!("Paragraphe {i}"))).collect();
        content.push(Block::Image {
            attrs: tm_model::ImageAttrs {
                src: format!(
                    "data:image/jpeg;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&jpeg)
                ),
                alt: None,
                title: None,
                width: None,
                height: None,
            },
        });
        let bytes = export(&Document::new(content), &PageSetup::default(), &StyleSheet::default()).unwrap();

        let mut zip = zip_reader(&bytes);
        // Le texte est compressé…
        let doc = zip.by_name("word/document.xml").unwrap();
        assert_eq!(doc.compression(), zip::CompressionMethod::Deflated);
        assert!(doc.compressed_size() * 5 < doc.size());
        drop(doc);
        // …et la photo est gardée telle quelle, sous son vrai nom.
        let name = zip
            .file_names()
            .find(|n| n.starts_with("word/media/") && !n.ends_with('/'))
            .unwrap()
            .to_string();
        assert!(name.ends_with(".jpeg"), "{name}");
        let mut stored = Vec::new();
        zip.by_name(&name).unwrap().read_to_end(&mut stored).unwrap();
        assert_eq!(stored, jpeg);
        let mut rels = String::new();
        zip.by_name("word/_rels/document.xml.rels").unwrap().read_to_string(&mut rels).unwrap();
        assert!(rels.contains(&format!("\"{}\"", &name["word/".len()..])), "{rels}");
        let mut types = String::new();
        zip.by_name("[Content_Types].xml").unwrap().read_to_string(&mut types).unwrap();
        assert!(types.contains("Extension=\"jpeg\""));

        // Relu par Text Machine : la photo revient en JPEG.
        let (relu, _, _) = crate::import(&bytes).unwrap();
        let src = relu.content.iter().find_map(|b| match b {
            Block::Image { attrs } => Some(attrs.src.clone()),
            _ => None,
        });
        assert!(src.is_some_and(|s| s.starts_with("data:image/jpeg;base64,")));
    }

    #[test]
    fn couleurs_et_tailles() {
        assert_eq!(hex(Some("#abc")), Some("AABBCC".into()));
        assert_eq!(hex(Some("rgb(1,2,3)")), None);
        assert_eq!(points("14pt"), Some(14.0));
        assert_eq!(points("16px"), Some(12.0));
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    fn sample() -> Document {
        let json = include_str!("../../tm-model/tests/fixtures/tiptap-formatting.json");
        let mut doc = Document::from_json(json).unwrap();
        let tables = include_str!("../../tm-model/tests/fixtures/tiptap-table-image.json");
        let mut more = Document::from_json(tables).unwrap().content;
        // L'image de la capture est tronquée : on met une vraie image.
        more.retain(|b| !matches!(b, Block::Image { .. }));
        doc.content.extend(more);
        doc.content.push(Block::PageBreak);
        doc.content.push(Block::heading(2, "Chapitre"));
        doc.content.push(Block::Image {
            attrs: tm_model::ImageAttrs {
                src: format!("data:image/png;base64,{PNG}"),
                alt: None,
                title: None,
                width: Some(50.0),
                height: Some(50.0),
            },
        });
        doc.content.push(Block::BulletList {
            content: vec![
                Block::ListItem {
                    content: vec![
                        Block::paragraph("puce"),
                        Block::OrderedList {
                            attrs: Default::default(),
                            content: vec![Block::ListItem {
                                content: vec![Block::paragraph("sous")],
                            }],
                        },
                    ],
                },
                Block::ListItem {
                    content: vec![Block::paragraph("puce 2")],
                },
            ],
        });
        doc.content.push(Block::HorizontalRule);
        doc
    }

    #[test]
    fn liens_vers_un_titre_et_etiquettes() {
        let link = |text: &str, href: &str, chip: Option<&str>| Inline::Text {
            text: text.into(),
            marks: vec![Mark::Link {
                attrs: tm_model::LinkAttrs {
                    href: href.into(),
                    chip: chip.map(str::to_string),
                },
            }],
        };
        let doc = Document {
            content: vec![
                Block::Paragraph {
                    attrs: Default::default(),
                    content: vec![
                        link("vers le départ", "#le-départ", None),
                        link("à faire", "notes.md", Some("#aecbfa")),
                    ],
                },
                Block::Heading {
                    attrs: tm_model::HeadingAttrs {
                        level: 2,
                        style: Default::default(),
                    },
                    content: vec![Inline::Text {
                        text: "Le départ".into(),
                        marks: vec![],
                    }],
                },
            ],
        };
        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let xml = tests::document_xml(&bytes);
        assert!(xml.contains(r#"w:anchor="tm_ledepart""#), "{xml}");
        assert!(xml.contains(r#"w:name="tm_ledepart""#), "{xml}");
        let (back, _, _) = import(&bytes).unwrap();
        let Block::Paragraph { content, .. } = &back.content[0] else {
            panic!("{back:?}")
        };
        let attrs: Vec<&tm_model::LinkAttrs> = content
            .iter()
            .filter_map(|i| match i {
                Inline::Text { marks, .. } => marks.iter().find_map(|m| match m {
                    Mark::Link { attrs } => Some(attrs),
                    _ => None,
                }),
                _ => None,
            })
            .collect();
        assert_eq!(attrs[0].href, "#tm_ledepart");
        assert!(links::anchor_matches(&attrs[0].href, "Le départ"));
        assert_eq!(attrs[1].href, "notes.md");
        assert_eq!(attrs[1].chip.as_deref(), Some("#aecbfa"));
    }

    #[test]
    fn pied_de_page_et_numero() {
        let mut page = PageSetup::default();
        page.footer = "Jean Dupont — Manuscrit".into();
        page.first_page_number = 5;
        let bytes = export(&sample(), &page, &StyleSheet::default()).unwrap();
        let (_, back, _) = import(&bytes).unwrap();
        assert!(back.page_numbers);
        assert_eq!(back.first_page_number, 5);
        assert_eq!(back.footer, page.footer);
        assert_eq!(back.header, "");
        assert!(!back.different_first_page);
        std::fs::write(std::env::temp_dir().join("tm-pied.docx"), bytes).unwrap();
    }

    #[test]
    fn formats_de_page() {
        let known = tm_model::PageSize::KNOWN;
        for size in known.into_iter().chain([tm_model::PageSize::Custom]) {
            for landscape in [false, true] {
                let mut page = PageSetup { size, landscape, ..PageSetup::default() };
                if size == tm_model::PageSize::Custom {
                    page.custom_width = 123.4;
                    page.custom_height = 201.7;
                }
                let bytes = export(&sample(), &page, &StyleSheet::default()).unwrap();
                assert_eq!(import(&bytes).unwrap().1, page);
            }
        }
    }

    #[test]
    fn aller_retour_word() {
        let doc = sample();
        let mut page = PageSetup::default();
        page.size = tm_model::PageSize::Letter;
        page.landscape = true;
        page.margins.left = 30.0;
        page.page_numbers = false;
        page.header = "Mon roman\nChapitre provisoire".into();
        page.footer = "Brouillon".into();
        page.different_first_page = true;
        let bytes = export(&doc, &page, &StyleSheet::default()).unwrap();
        let (back, back_page, _) = import(&bytes).unwrap();

        assert_eq!(back_page, page);
        assert_eq!(back.plain_text(), doc.plain_text());
        let json = back.to_json().unwrap();
        for needle in [
            r#""fontFamily":"Arial""#,
            r#""fontSize":"18pt""#,
            r##""color":"#2266aa""##,
            r##""type":"highlight","attrs":{"color":"#ffee00"}"##,
            r#""textAlign":"center""#,
            r#""lineHeight":"2""#,
            r#""indent":1"#,
            r#""type":"taskList""#,
            r#""href":"https://exemple.fr""#,
            r#""type":"superscript""#,
            r#""type":"tableHeader""#,
            r#""type":"pageBreak""#,
            r#""type":"heading","attrs":{"level":2}"#,
            r#""type":"image""#,
            r#""type":"bulletList""#,
            r#""type":"orderedList""#,
            r#""type":"horizontalRule""#,
        ] {
            assert!(json.contains(needle), "manque {needle} dans {json}");
        }
        // L'en-tête de tableau n'a pas de gras ajouté, et la sous-liste est dans la puce.
        match back
            .content
            .iter()
            .find(|b| matches!(b, Block::BulletList { .. }))
        {
            Some(Block::BulletList { content }) => {
                assert_eq!(content.len(), 2);
                assert!(matches!(&content[0], Block::ListItem { content } if content.len() == 2));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn citation_aller_retour() {
        let doc = Document::new(vec![
            Block::paragraph("Avant"),
            Block::Blockquote {
                content: vec![Block::paragraph("Cité un"), Block::paragraph("Cité deux")],
            },
            Block::paragraph("Après"),
        ]);
        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml)
            .unwrap();
        assert!(xml.contains("<w:pBdr><w:left"), "{xml}");
        let (back, _, _) = import(&bytes).unwrap();
        assert_eq!(back, doc);
    }

    #[test]
    fn refuse_un_fichier_qui_n_est_pas_word() {
        assert!(import(b"pas un docx").is_err());
    }

    #[test]
    fn onglets_et_styles_aller_retour() {
        use tm_model::{flatten_tabs, split_tabs, Tab};
        let mut first = Tab::new("Chapitre 1", Document::new(vec![Block::paragraph("Début")]));
        first.children.push(Tab::new(
            "Scène",
            Document::new(vec![Block::heading(2, "Titre 1")]),
        ));
        let tabs = vec![
            first,
            Tab::new("Annexe", Document::new(vec![Block::paragraph("Fin")])),
        ];
        let mut styles = StyleSheet::default();
        styles.heading1.bold = true;
        styles.heading1.color = Some("#1a73e8".into());
        styles.heading1.font_family = Some("Arial".into());
        styles.normal.font_size = 11.0;
        styles.normal.space_after = 8.0;
        let bytes = export(&flatten_tabs(&tabs), &PageSetup::default(), &styles).unwrap();
        let (doc, _, back_styles) = import(&bytes).unwrap();
        assert_eq!(split_tabs(doc), tabs);
        assert_eq!(back_styles, styles);
    }

    #[test]
    fn styles_personnalises_aller_retour() {
        use tm_model::{CharStyleAttrs, CustomStyle};
        let mut styles = StyleSheet::default();
        styles.custom.push(CustomStyle {
            id: "dialogue".into(),
            name: "Dialogue".into(),
            kind: StyleKind::Paragraph,
            style: ParagraphStyle {
                font_family: Some("Avenir Next".into()),
                italic: true,
                space_after: 10.0,
                ..ParagraphStyle::default()
            },
        });
        styles.custom.push(CustomStyle {
            id: "etranger".into(),
            name: "Terme étranger".into(),
            kind: StyleKind::Character,
            style: ParagraphStyle {
                italic: true,
                color: Some("#1a73e8".into()),
                ..ParagraphStyle::default()
            },
        });
        let doc = Document::new(vec![
            Block::Paragraph {
                attrs: BlockStyle {
                    custom_style: Some("dialogue".into()),
                    ..BlockStyle::default()
                },
                content: vec![Inline::text("— Bonjour.")],
            },
            Block::Paragraph {
                attrs: BlockStyle::default(),
                content: vec![
                    Inline::text("Un "),
                    Inline::Text {
                        text: "leitmotiv".into(),
                        marks: vec![Mark::CharStyle {
                            attrs: CharStyleAttrs {
                                id: "etranger".into(),
                            },
                        }],
                    },
                ],
            },
        ]);
        let bytes = export(&doc, &PageSetup::default(), &styles).unwrap();
        let (back, _, back_styles) = import(&bytes).unwrap();
        assert_eq!(back, doc);
        assert_eq!(back_styles.custom, styles.custom);
    }

    #[test]
    fn toutes_les_options_de_style_aller_retour() {
        use tm_model::CustomStyle;
        let mut styles = StyleSheet::default();
        styles.normal.text_align = Some("justify".into());
        styles.normal.first_line_indent = Some(1.0);
        styles.custom.push(CustomStyle {
            id: "exergue".into(),
            name: "Exergue".into(),
            kind: StyleKind::Paragraph,
            style: ParagraphStyle {
                font_family: Some("Lexend".into()),
                font_weight: Some(300),
                text_align: Some("right".into()),
                indent_left: Some(2.0),
                indent_right: Some(1.5),
                first_line_indent: Some(-0.5),
                ..ParagraphStyle::default()
            },
        });
        styles.custom.push(CustomStyle {
            id: "marque".into(),
            name: "Marque".into(),
            kind: StyleKind::Character,
            style: ParagraphStyle {
                font_family: Some("Lexend".into()),
                font_weight: Some(600),
                underline: true,
                strike: true,
                highlight: Some("#fff3a3".into()),
                letter_spacing: Some(1.5),
                text_transform: Some("uppercase".into()),
                vertical_align: Some("super".into()),
                ..ParagraphStyle::default()
            },
        });
        let doc = Document::new(vec![Block::paragraph("Texte")]);
        let bytes = export(&doc, &PageSetup::default(), &styles).unwrap();
        let (_, _, back) = import(&bytes).unwrap();
        assert_eq!(back.custom, styles.custom);
        assert_eq!(back.normal.text_align.as_deref(), Some("justify"));
    }

    #[test]
    fn graisse_en_nom_de_police_word() {
        assert_eq!(word_font("Lexend", 300), ("Lexend Light".into(), false));
        assert_eq!(word_font("Lexend", 700), ("Lexend".into(), true));
        assert_eq!(word_font("Lexend", 400), ("Lexend".into(), false));
        assert_eq!(word_font("Inter", 600), ("Inter SemiBold".into(), false));
    }

    fn notes_sommaire_suggestions() -> Document {
        let change = |a: &str| tm_model::ChangeAttrs {
            author: a.into(),
            date: "2026-11-22T10:00:00Z".into(),
            level: (a == "Bob").then_some(3),
        };
        Document::new(vec![
            Block::TableOfContents,
            Block::heading(2, "Introduction"),
            Block::Paragraph {
                attrs: BlockStyle::default(),
                content: vec![
                    Inline::text("Un texte"),
                    Inline::Footnote {
                        attrs: tm_model::FootnoteAttrs {
                            id: "n1".into(),
                            content: "Une note & sa suite.\nDeuxième ligne".into(),
                        },
                    },
                    Inline::text(" avec "),
                    Inline::Text {
                        text: "un ajout".into(),
                        marks: vec![Mark::Insertion {
                            attrs: change("Alice"),
                        }],
                    },
                    Inline::text(" et "),
                    Inline::Text {
                        text: "un retrait".into(),
                        marks: vec![Mark::Deletion {
                            attrs: change("Bob"),
                        }],
                    },
                    Inline::text("."),
                ],
            },
            Block::heading(3, "Détails"),
        ])
    }

    #[test]
    fn notes_sommaire_et_suggestions_aller_retour() {
        let doc = notes_sommaire_suggestions();
        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let xml = crate::tests::document_xml(&bytes);
        assert!(xml.contains("w:footnoteReference"), "{xml}");
        assert!(xml.contains("<w:ins"), "{xml}");
        assert!(xml.contains("<w:delText"), "{xml}");
        assert!(xml.contains("TOC"), "{xml}");
        let mut notes = String::new();
        use std::io::Read;
        crate::tests::zip_reader(&bytes)
            .by_name("word/footnotes.xml")
            .unwrap()
            .read_to_string(&mut notes)
            .unwrap();
        assert!(notes.contains("<w:footnoteRef/>"), "{notes}");
        assert!(!notes.contains(notes::NUMBER_MARK));

        let (back, _, _) = import(&bytes).unwrap();
        assert_eq!(back.content[0], Block::TableOfContents);
        assert!(matches!(&back.content[1], Block::Heading { attrs, .. } if attrs.level == 2));
        let Block::Paragraph { content, .. } = &back.content[2] else {
            panic!("{:?}", back.content);
        };
        assert!(
            content
                .iter()
                .any(|i| matches!(i, Inline::Footnote { attrs }
            if attrs.content == "Une note & sa suite.\nDeuxième ligne")),
            "{content:?}"
        );
        assert!(content.iter().any(|i| matches!(i, Inline::Text { text, marks }
            if text == "un ajout" && matches!(&marks[..], [Mark::Insertion { attrs }] if attrs.author == "Alice"))), "{content:?}");
        assert!(content.iter().any(|i| matches!(i, Inline::Text { text, marks }
            if text == "un retrait" && matches!(&marks[..], [Mark::Deletion { attrs }] if attrs.author == "Bob" && attrs.level == Some(3)))), "{content:?}");
    }

    #[test]
    fn notes_de_travail_en_texte_masque() {
        let doc = Document::new(vec![Block::Paragraph {
            attrs: BlockStyle::default(),
            content: vec![
                Inline::text("Texte "),
                Inline::Text {
                    text: "ma note".into(),
                    marks: vec![Mark::Annotation, Mark::Italic],
                },
            ],
        }]);
        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let xml = tests::document_xml(&bytes);
        assert_eq!(xml.matches("<w:vanish").count(), 1, "{xml}");
        let (back, _, _) = import(&bytes).unwrap();
        let Block::Paragraph { content, .. } = &back.content[0] else {
            panic!("{back:?}");
        };
        assert!(content.iter().any(|i| matches!(i, Inline::Text { text, marks }
            if text == "ma note" && marks.contains(&Mark::Annotation) && marks.contains(&Mark::Italic))), "{content:?}");
        assert!(
            content
                .iter()
                .any(|i| matches!(i, Inline::Text { text, marks }
            if text == "Texte " && !marks.contains(&Mark::Annotation))),
            "{content:?}"
        );
    }

    fn commented(text: &str, attrs: &tm_model::CommentAttrs) -> Inline {
        Inline::Text {
            text: text.into(),
            marks: vec![Mark::Comment {
                attrs: attrs.clone(),
            }],
        }
    }

    #[test]
    fn commentaires_aller_retour() {
        use tm_model::{CommentAttrs, CommentReply};
        let thread = CommentAttrs {
            id: "a".into(),
            author: "Alice".into(),
            date: "2026-11-22T10:00:00Z".into(),
            text: "À revoir\nDeuxième ligne".into(),
            replies: vec![CommentReply {
                author: "Bob".into(),
                date: "2026-11-22T11:00:00Z".into(),
                text: "D'accord".into(),
            }],
            resolved: false,
        };
        let done = CommentAttrs {
            id: "b".into(),
            author: "Alice".into(),
            date: "2026-11-22T12:00:00Z".into(),
            text: "Réglé".into(),
            replies: Vec::new(),
            resolved: true,
        };
        let doc = Document::new(vec![
            Block::Paragraph {
                attrs: BlockStyle::default(),
                content: vec![Inline::text("Avant "), commented("sur deux", &thread)],
            },
            Block::Paragraph {
                attrs: BlockStyle::default(),
                content: vec![
                    commented("paragraphes", &thread),
                    Inline::text(" puis "),
                    commented("fini", &done),
                ],
            },
        ]);
        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let xml = tests::document_xml(&bytes);
        assert_eq!(xml.matches("<w:commentRangeStart").count(), 3, "{xml}");
        assert_eq!(xml.matches("<w:commentRangeEnd").count(), 3, "{xml}");
        let mut zip = tests::zip_reader(&bytes);
        let mut ext = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("word/commentsExtended.xml").unwrap(),
            &mut ext,
        )
        .unwrap();
        assert!(ext.contains("w15:paraIdParent"), "{ext}");
        assert_eq!(ext.matches("w15:done=\"1\"").count(), 1, "{ext}");

        let (back, _, _) = import(&bytes).unwrap();
        let mut found: Vec<(String, CommentAttrs)> = Vec::new();
        for block in &back.content {
            if let Block::Paragraph { content, .. } = block {
                for inline in content {
                    if let Inline::Text { text, marks } = inline {
                        for m in marks {
                            if let Mark::Comment { attrs } = m {
                                found.push((text.clone(), attrs.clone()));
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(found.len(), 3, "{back:?}");
        assert_eq!(found[0].0, "sur deux");
        assert_eq!(found[0].1.text, "À revoir\nDeuxième ligne");
        assert_eq!(found[0].1.author, "Alice");
        assert_eq!(found[0].1.replies.len(), 1);
        assert_eq!(found[0].1.replies[0].text, "D'accord");
        assert_eq!(found[1].1.id, found[0].1.id);
        assert!(!found[0].1.resolved);
        assert_eq!(found[2].0, "fini");
        assert!(found[2].1.resolved);
    }
}

#[cfg(test)]
mod postit_tests {
    use super::*;
    use tm_model::postits::{postit_content, postit_text};
    use tm_model::PostitAttrs;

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
                    postit("rose", "Idée\nsur deux lignes"),
                    postit("bleu", ""),
                    postit("jaune", "Trois"),
                ],
            },
            Block::paragraph("Après"),
        ]);
        let bytes = export(&doc, &PageSetup::default(), &StyleSheet::default()).unwrap();
        let (back, _, _) = crate::import(&bytes).unwrap();
        assert_eq!(back.content.len(), 3, "{:#?}", back.content);
        let Block::PostitBoard { content } = &back.content[1] else {
            panic!("{:#?}", back.content)
        };
        assert_eq!(content.len(), 3);
        let colors: Vec<_> = content
            .iter()
            .map(|b| match b {
                Block::Postit { attrs, content } => (attrs.color.clone(), postit_text(content)),
                _ => panic!(),
            })
            .collect();
        assert_eq!(
            colors,
            vec![
                ("rose".into(), "Idée\nsur deux lignes".into()),
                ("bleu".into(), String::new()),
                ("jaune".into(), "Trois".into())
            ]
        );
    }
}
