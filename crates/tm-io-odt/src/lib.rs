//! Lecture et écriture LibreOffice (`.odt`, format OpenDocument) pour Text
//! Machine.
//!
//! Un fichier `.odt` est un dossier compressé (zip) qui contient surtout :
//!
//! - `content.xml` : le texte, avec ses mises en forme « automatiques »
//!   (gras d'un mot, alignement d'un paragraphe…) ;
//! - `styles.xml` : les styles nommés (« Titre 1 », « Citation »…), la
//!   mise en page, l'en-tête et le pied de page ;
//! - `Pictures/` : les images ;
//! - `META-INF/manifest.xml` : la liste des fichiers.
//!
//! Gardé dans les deux sens : styles (texte normal, titre, titres 1 à 5,
//! citation, code, styles personnalisés), gras/italique/souligné/barré,
//! exposant et indice, police, taille, couleur, surlignage, liens, listes à
//! puces et numérotées (imbriquées), cases à cocher, tableaux (ligne d'en-
//! tête répétée, cases fusionnées, largeur des colonnes), images, notes de
//! bas de page, commentaires (avec réponses), suggestions (modifications
//! suivies), sauts de page, table des matières, onglets, post-it, format de
//! page, marges, en-tête, pied de page et numéros de page. Les notes de
//! travail ne sont jamais écrites.
//!
//! L'écriture est dans ce fichier, la lecture dans `import.rs`.

mod import;

pub use import::{import, open, Imported};

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;

use tm_model::{
    annotations, Block, BlockStyle, ChangeAttrs, CommentAttrs, Document, Inline, Mark, PageSetup,
    ParagraphStyle, StyleKind, StyleSheet,
};

#[derive(Debug, thiserror::Error)]
pub enum OdtError {
    #[error("impossible de lire ou d'écrire le fichier : {0}")]
    Io(#[from] std::io::Error),
    #[error("ce fichier n'est pas un document LibreOffice (.odt) lisible : {0}")]
    Odt(String),
}

/// Un cran de retrait : 1,27 cm, comme dans l'éditeur.
pub(crate) const INDENT_STEP_CM: f64 = 1.27;
/// Styles des titres d'onglet (« TM Onglet 1 », « TM Onglet 2 »…) : ils
/// permettent de retrouver les onglets à l'ouverture.
pub(crate) const TAB_STYLE: &str = "TM Onglet";
pub(crate) const POSTIT_STYLE: &str = "TM Post-it";
/// Préfixe des styles personnalisés de Text Machine (« TM_dialogue »).
pub(crate) const CUSTOM_PREFIX: &str = "TM_";
pub(crate) const CHAR_PREFIX: &str = "TMChar_";
/// Repères des réponses dans le texte d'un commentaire.
pub(crate) const REPLY_MARK: &str = "\u{2014} ";

/// Graisses nommées dans le nom de la police (« Lexend Light ») : c'est
/// ainsi que LibreOffice et Word désignent les graisses autres que normal
/// et gras.
pub(crate) const WEIGHT_NAMES: [(u16, &str); 7] = [
    (100, "Thin"),
    (200, "ExtraLight"),
    (300, "Light"),
    (500, "Medium"),
    (600, "SemiBold"),
    (800, "ExtraBold"),
    (900, "Black"),
];

/// La police d'une famille dans une graisse, et le gras.
fn named_font(family: &str, weight: u16) -> (String, bool) {
    let rounded = ((weight as f64 / 100.0).round() as u16).clamp(1, 9) * 100;
    match WEIGHT_NAMES.iter().find(|(w, _)| *w == rounded) {
        Some((_, suffix)) => (format!("{family} {suffix}"), false),
        None => (family.to_string(), rounded >= 700),
    }
}

/// Exporte le document en `.odt` (le contenu du fichier).
pub fn export(doc: &Document, page: &PageSetup, styles: &StyleSheet) -> Result<Vec<u8>, OdtError> {
    let mut w = Writer::new(page, styles);
    w.headings = tm_model::headings_by_tab(&doc.content);
    let mut body = String::new();
    w.blocks(&doc.content, &mut body, &Ctx::default());
    if w.pending_break {
        let style = w.para_style(&BlockStyle::default(), None, true);
        let _ = write!(body, r#"<text:p text:style-name="{style}"/>"#);
    }
    // Commentaires encore ouverts à la fin.
    for id in std::mem::take(&mut w.open_comments) {
        let _ = write!(body, r#"<office:annotation-end office:name="{}"/>"#, esc(&id));
    }
    let content = w.content_xml(&body);
    let styles_xml = w.styles_xml();

    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let err = |e: zip::result::ZipError| OdtError::Odt(e.to_string());
    // Le type du fichier en premier, non compressé (exigé par le format).
    zip.start_file("mimetype", stored).map_err(err)?;
    zip.write_all(MIME.as_bytes())?;
    for (name, data) in [
        ("content.xml", content.into_bytes()),
        ("styles.xml", styles_xml.into_bytes()),
        ("meta.xml", META.as_bytes().to_vec()),
        ("META-INF/manifest.xml", w.manifest().into_bytes()),
    ] {
        zip.start_file(name, deflated).map_err(err)?;
        zip.write_all(&data)?;
    }
    for (name, _, data) in &w.pictures {
        zip.start_file(name.as_str(), stored).map_err(err)?;
        zip.write_all(data)?;
    }
    Ok(zip.finish().map_err(err)?.into_inner())
}

/// Exporte le document dans un fichier `.odt`.
pub fn save(
    path: impl AsRef<std::path::Path>,
    doc: &Document,
    page: &PageSetup,
    styles: &StyleSheet,
) -> Result<(), OdtError> {
    std::fs::write(path, export(doc, page, styles)?)?;
    Ok(())
}

const MIME: &str = "application/vnd.oasis.opendocument.text";

const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0""#;

const META: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.3"><office:meta><meta:generator>Text Machine</meta:generator></office:meta></office:document-meta>"#;

/// Échappe un texte pour le XML.
pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Caractères interdits en XML : retirés.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Nom de style OpenDocument (« Heading 1 » → « Heading_20_1 »).
pub(crate) fn style_name(display: &str) -> String {
    let mut out = String::new();
    for c in display.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' {
            out.push(c);
        } else if c == ' ' {
            out.push_str("_20_");
        } else {
            let _ = write!(out, "_{:x}_", c as u32);
        }
    }
    if out.chars().next().is_none_or(|c| c.is_ascii_digit() || c == '-' || c == '.') {
        out.insert(0, '_');
    }
    out
}

fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// Le nom OpenDocument d'un style personnalisé de Text Machine. « Sous-
/// titre » et « Légende » prennent les styles habituels de LibreOffice.
pub(crate) fn custom_style_name(id: &str) -> String {
    match id {
        "sous-titre" => "Subtitle".into(),
        "legende" => "Caption".into(),
        _ => style_name(&format!("{CUSTOM_PREFIX}{id}")),
    }
}

/// Propriétés de texte d'un style (police, taille, gras…).
fn text_props(style: &ParagraphStyle, fonts: &mut Fonts) -> String {
    let mut out = String::new();
    if let Some(family) = &style.font_family {
        let (font, bold) = named_font(family, style.weight());
        let _ = write!(out, r#" style:font-name="{}""#, esc(&fonts.add(&font)));
        if bold || style.bold {
            out.push_str(r#" fo:font-weight="bold""#);
        } else {
            out.push_str(r#" fo:font-weight="normal""#);
        }
    } else if style.bold || style.weight() >= 600 {
        out.push_str(r#" fo:font-weight="bold""#);
    } else {
        out.push_str(r#" fo:font-weight="normal""#);
    }
    let _ = write!(out, r#" fo:font-size="{}pt""#, num(style.font_size));
    out.push_str(if style.italic {
        r#" fo:font-style="italic""#
    } else {
        r#" fo:font-style="normal""#
    });
    let _ = write!(out, r#" fo:color="{}""#, style.color.as_deref().unwrap_or("#000000"));
    if style.underline {
        out.push_str(r#" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color""#);
    }
    if style.strike {
        out.push_str(r#" style:text-line-through-style="solid""#);
    }
    if let Some(h) = &style.highlight {
        let _ = write!(out, r#" fo:background-color="{}""#, esc(h));
    }
    if let Some(ls) = style.letter_spacing {
        let _ = write!(out, r#" fo:letter-spacing="{}pt""#, num(ls));
    }
    if style.small_caps {
        out.push_str(r#" fo:font-variant="small-caps""#);
    }
    if let Some(t @ ("uppercase" | "lowercase" | "capitalize")) = style.text_transform.as_deref() {
        let _ = write!(out, r#" fo:text-transform="{t}""#);
    }
    match style.vertical_align.as_deref() {
        Some("super") => out.push_str(r#" style:text-position="super 58%""#),
        Some("sub") => out.push_str(r#" style:text-position="sub 58%""#),
        _ => {}
    }
    out
}

/// Propriétés de paragraphe d'un style (interligne, espaces, retraits…).
fn para_props(style: &ParagraphStyle) -> String {
    let mut out = format!(
        r#" fo:line-height="{}%" fo:margin-top="{}pt" fo:margin-bottom="{}pt""#,
        num(style.line_height * 100.0),
        num(style.space_before),
        num(style.space_after)
    );
    if let Some(a) = &style.text_align {
        let _ = write!(out, r#" fo:text-align="{}""#, odf_align(a));
    }
    if let Some(v) = style.indent_left {
        let _ = write!(out, r#" fo:margin-left="{}cm""#, num(v));
    }
    if let Some(v) = style.indent_right {
        let _ = write!(out, r#" fo:margin-right="{}cm""#, num(v));
    }
    if let Some(v) = style.first_line_indent {
        let _ = write!(out, r#" fo:text-indent="{}cm""#, num(v));
    }
    out
}

fn odf_align(align: &str) -> &'static str {
    match align {
        "center" => "center",
        "right" => "end",
        "justify" => "justify",
        _ => "start",
    }
}

/// Les polices citées, déclarées en tête des fichiers.
#[derive(Default)]
struct Fonts(Vec<String>);

impl Fonts {
    fn add(&mut self, family: &str) -> String {
        if !self.0.iter().any(|f| f == family) {
            self.0.push(family.to_string());
        }
        family.to_string()
    }

    fn decls(&self) -> String {
        let mut out = String::from("<office:font-face-decls>");
        for f in &self.0 {
            let _ = write!(
                out,
                r#"<style:font-face style:name="{0}" svg:font-family="&apos;{0}&apos;"/>"#,
                esc(f)
            );
        }
        out.push_str("</office:font-face-decls>");
        out
    }
}

/// Ce qui s'applique aux paragraphes selon l'endroit où ils sont.
#[derive(Clone, Default)]
struct Ctx {
    /// Style nommé imposé (citation, code, cellule d'en-tête…).
    style: Option<String>,
    /// Préfixe d'une case à cocher (☐ ou ☑).
    task: Option<&'static str>,
    /// Retrait en plus (cases à cocher imbriquées).
    indent: u8,
}

struct Writer {
    page: PageSetup,
    sheet: StyleSheet,
    fonts: Fonts,
    /// Styles automatiques : propriétés → nom (« P3 », « T7 »…).
    auto: HashMap<String, String>,
    auto_xml: String,
    counts: HashMap<&'static str, usize>,
    pictures: Vec<(String, String, Vec<u8>)>,
    notes: usize,
    tables: usize,
    /// Prochain paragraphe : commence une nouvelle page.
    pending_break: bool,
    first_block: bool,
    first_page_done: bool,
    open_comments: Vec<String>,
    /// Commentaires déjà écrits (une plage peut couvrir plusieurs morceaux).
    written_comments: std::collections::HashSet<String>,
    /// Suggestions : les zones modifiées, déclarées en tête du texte.
    changes: Vec<String>,
    /// Titres de chaque onglet, pour les tables des matières.
    headings: Vec<Vec<(u8, String)>>,
    section: usize,
    content_width_cm: f64,
}

impl Writer {
    fn new(page: &PageSetup, sheet: &StyleSheet) -> Self {
        let (w, _) = page.dimensions_mm();
        Self {
            page: page.clone(),
            sheet: sheet.clone(),
            fonts: Fonts::default(),
            auto: HashMap::new(),
            auto_xml: String::new(),
            counts: HashMap::new(),
            pictures: Vec::new(),
            notes: 0,
            tables: 0,
            pending_break: false,
            first_block: true,
            first_page_done: false,
            open_comments: Vec::new(),
            written_comments: Default::default(),
            changes: Vec::new(),
            headings: Vec::new(),
            section: 0,
            content_width_cm: (w - page.margins.left - page.margins.right) / 10.0,
        }
    }

    /// Un style automatique (créé une seule fois pour des propriétés données).
    fn auto_style(&mut self, prefix: &'static str, xml_inside: String) -> String {
        if let Some(name) = self.auto.get(&format!("{prefix}|{xml_inside}")) {
            return name.clone();
        }
        let n = self.counts.entry(prefix).or_insert(0);
        *n += 1;
        let name = format!("{prefix}{n}");
        self.auto_xml.push_str(&xml_inside.replace("{NAME}", &name));
        self.auto.insert(format!("{prefix}|{xml_inside}"), name.clone());
        name
    }

    /// Style d'un paragraphe : son style nommé, plus alignement, interligne,
    /// retrait et saut de page.
    fn para_style(&mut self, attrs: &BlockStyle, named: Option<&str>, page_break: bool) -> String {
        let parent = named
            .map(str::to_string)
            .or_else(|| attrs.custom_style.as_deref().map(custom_style_name))
            .unwrap_or_else(|| "Standard".into());
        let mut props = String::new();
        if let Some(a) = &attrs.text_align {
            let _ = write!(props, r#" fo:text-align="{}""#, odf_align(a));
        }
        if let Some(lh) = attrs.line_height.as_deref().and_then(|v| v.parse::<f64>().ok()) {
            let _ = write!(props, r#" fo:line-height="{}%""#, num(lh * 100.0));
        }
        if let Some(n) = attrs.indent.filter(|n| *n > 0) {
            let _ = write!(props, r#" fo:margin-left="{}cm""#, num(n as f64 * INDENT_STEP_CM));
        }
        if page_break {
            props.push_str(r#" fo:break-before="page""#);
        }
        // Première page sans en-tête ni pied de page : le premier paragraphe
        // prend la page « First Page ».
        // Il porte aussi le numéro de la première page, s'il n'est pas 1.
        let first = !std::mem::replace(&mut self.first_page_done, true);
        let first_number = self.page.first_page_number;
        let master = match (first, self.page.different_first_page) {
            (true, true) => r#" style:master-page-name="First_20_Page""#,
            (true, false) if first_number != 1 => r#" style:master-page-name="Standard""#,
            _ => "",
        };
        if first && first_number != 1 {
            let _ = write!(props, r#" style:page-number="{first_number}""#);
        }
        if props.is_empty() && master.is_empty() {
            return parent;
        }
        let xml = format!(
            r#"<style:style style:name="{{NAME}}" style:family="paragraph" style:parent-style-name="{}"{master}><style:paragraph-properties{props}/></style:style>"#,
            esc(&parent)
        );
        self.auto_style("P", xml)
    }

    /// Style automatique d'un morceau de texte, d'après ses marques.
    fn text_style(&mut self, marks: &[Mark]) -> Option<String> {
        let mut props = String::new();
        let mut parent = None;
        for m in marks {
            match m {
                Mark::Bold => props.push_str(r#" fo:font-weight="bold""#),
                Mark::Italic => props.push_str(r#" fo:font-style="italic""#),
                Mark::Underline => props.push_str(r#" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color""#),
                Mark::Strike => props.push_str(r#" style:text-line-through-style="solid""#),
                Mark::Superscript => props.push_str(r#" style:text-position="super 58%""#),
                Mark::Subscript => props.push_str(r#" style:text-position="sub 58%""#),
                Mark::Code => {
                    let f = self.fonts.add(tm_model::CODE_FONT);
                    let _ = write!(props, r#" style:font-name="{}""#, esc(&f));
                }
                Mark::Highlight { attrs } => {
                    let _ = write!(props, r#" fo:background-color="{}""#, esc(attrs.color.as_deref().unwrap_or("#fff475")));
                }
                Mark::TextStyle { attrs } => {
                    if let Some(f) = &attrs.font_family {
                        let weight = attrs.font_weight.as_deref().and_then(|w| w.parse::<u16>().ok()).unwrap_or(400);
                        let (font, bold) = named_font(f.split(',').next().unwrap_or(f).trim().trim_matches(['"', '\'']), weight);
                        let f = self.fonts.add(&font);
                        let _ = write!(props, r#" style:font-name="{}""#, esc(&f));
                        if bold {
                            props.push_str(r#" fo:font-weight="bold""#);
                        }
                    }
                    if let Some(size) = attrs.font_size.as_deref().and_then(parse_size_pt) {
                        let _ = write!(props, r#" fo:font-size="{}pt""#, num(size));
                    }
                    if let Some(c) = &attrs.color {
                        let _ = write!(props, r#" fo:color="{}""#, esc(c));
                    }
                    if let Some(bg) = &attrs.background_color {
                        let _ = write!(props, r#" fo:background-color="{}""#, esc(bg));
                    }
                }
                Mark::CharStyle { attrs } => {
                    parent = Some(style_name(&format!("{CHAR_PREFIX}{}", attrs.id)));
                }
                _ => {}
            }
        }
        if props.is_empty() && parent.is_none() {
            return None;
        }
        if props.is_empty() {
            return parent;
        }
        let parent = parent
            .map(|p| format!(r#" style:parent-style-name="{}""#, esc(&p)))
            .unwrap_or_default();
        let xml = format!(
            r#"<style:style style:name="{{NAME}}" style:family="text"{parent}><style:text-properties{props}/></style:style>"#
        );
        Some(self.auto_style("T", xml))
    }

    fn blocks(&mut self, blocks: &[Block], out: &mut String, ctx: &Ctx) {
        for block in blocks {
            self.block(block, out, ctx);
            self.first_block = false;
        }
    }

    fn take_break(&mut self) -> bool {
        std::mem::take(&mut self.pending_break)
    }

    fn block(&mut self, block: &Block, out: &mut String, ctx: &Ctx) {
        match block {
            Block::Paragraph { attrs, content } => {
                let brk = self.take_break();
                let mut attrs = attrs.clone();
                if ctx.indent > 0 {
                    attrs.indent = Some(attrs.indent.unwrap_or(0) + ctx.indent);
                }
                let style = self.para_style(&attrs, ctx.style.as_deref(), brk);
                let _ = write!(out, r#"<text:p text:style-name="{}">"#, esc(&style));
                if let Some(task) = ctx.task {
                    out.push_str(task);
                }
                self.inlines(content, out);
                out.push_str("</text:p>");
            }
            Block::Heading { attrs, content } => {
                let brk = self.take_break();
                if attrs.level <= 1 {
                    let style = self.para_style(&attrs.style, Some("Title"), brk);
                    let _ = write!(out, r#"<text:p text:style-name="{}">"#, esc(&style));
                    self.inlines(content, out);
                    out.push_str("</text:p>");
                } else {
                    let level = (attrs.level - 1).min(5);
                    let named = format!("Heading_20_{level}");
                    let style = self.para_style(&attrs.style, Some(&named), brk);
                    let _ = write!(
                        out,
                        r#"<text:h text:style-name="{}" text:outline-level="{level}">"#,
                        esc(&style)
                    );
                    self.inlines(content, out);
                    out.push_str("</text:h>");
                }
            }
            Block::Blockquote { content } => {
                let inner = Ctx {
                    style: Some("Quotations".into()),
                    ..ctx.clone()
                };
                self.blocks(content, out, &inner);
            }
            Block::BulletList { content } => self.list(content, out, ctx, None),
            Block::OrderedList { attrs, content } => self.list(content, out, ctx, Some(attrs.start)),
            Block::ListItem { content } => self.blocks(content, out, ctx),
            Block::TaskList { content } => {
                for item in content {
                    if let Block::TaskItem { attrs, content } = item {
                        let mut inner = ctx.clone();
                        for (i, b) in content.iter().enumerate() {
                            inner.task = (i == 0 && matches!(b, Block::Paragraph { .. }))
                                .then_some(if attrs.checked { "☑ " } else { "☐ " });
                            if matches!(b, Block::TaskList { .. }) {
                                inner.indent = ctx.indent + 1;
                            }
                            self.block(b, out, &inner);
                        }
                    }
                }
            }
            Block::TaskItem { content, .. } => self.blocks(content, out, ctx),
            Block::CodeBlock { content, .. } => {
                let brk = self.take_break();
                let style = self.para_style(&BlockStyle::default(), Some("Preformatted_20_Text"), brk);
                // Tout le bloc dans un paragraphe, une ligne par retour à la ligne.
                let mut text = String::new();
                for i in content {
                    match i {
                        Inline::Text { text: t, .. } => text.push_str(t),
                        Inline::HardBreak => text.push('\n'),
                        Inline::Footnote { .. } => {}
                    }
                }
                let _ = write!(out, r#"<text:p text:style-name="{}">"#, esc(&style));
                write_text(out, &text);
                out.push_str("</text:p>");
            }
            Block::HorizontalRule => {
                let brk = self.take_break();
                let style = self.para_style(&BlockStyle::default(), Some("Horizontal_20_Line"), brk);
                let _ = write!(out, r#"<text:p text:style-name="{}"/>"#, esc(&style));
            }
            Block::PageBreak => self.pending_break = true,
            Block::Table { content } => self.table(content, out),
            Block::TableRow { .. } | Block::TableCell { .. } | Block::TableHeader { .. } => {}
            Block::TabTitle { attrs } => {
                // Les titres de chaque onglet, pour sa table des matières.
                self.section += 1;
                // Chaque onglet commence une page (sauf le premier).
                let brk = !self.first_block || self.take_break();
                self.pending_break = false;
                let named = style_name(&format!("{TAB_STYLE} {}", attrs.level));
                let style = self.para_style(&BlockStyle::default(), Some(&named), brk);
                let _ = write!(out, r#"<text:p text:style-name="{}">"#, esc(&style));
                write_text(out, &attrs.title);
                out.push_str("</text:p>");
            }
            Block::Image { attrs } => {
                let brk = self.take_break();
                let style = self.para_style(&BlockStyle::default(), ctx.style.as_deref(), brk);
                let _ = write!(out, r#"<text:p text:style-name="{}">"#, esc(&style));
                self.image(&attrs.src, attrs.width, attrs.height, attrs.alt.as_deref(), out);
                out.push_str("</text:p>");
            }
            Block::TableOfContents => self.table_of_contents(out),
            Block::PostitBoard { content } => self.blocks(content, out, ctx),
            Block::Postit { attrs, content } => {
                let brk = self.take_break();
                let hex = tm_model::postits::postit_hex(&attrs.color);
                let xml = format!(
                    r#"<style:style style:name="{{NAME}}" style:family="paragraph" style:parent-style-name="{}"><style:paragraph-properties fo:background-color="{hex}" fo:padding="0.2cm"{}/></style:style>"#,
                    style_name(POSTIT_STYLE),
                    if brk { r#" fo:break-before="page""# } else { "" }
                );
                let style = self.auto_style("P", xml);
                let _ = write!(out, r#"<text:p text:style-name="{style}">"#);
                let text = tm_model::postits::postit_text(content);
                for (i, line) in text.split('\n').enumerate() {
                    if i > 0 {
                        out.push_str("<text:line-break/>");
                    }
                    write_text(out, line);
                }
                out.push_str("</text:p>");
            }
        }
    }

    fn list(&mut self, items: &[Block], out: &mut String, ctx: &Ctx, ordered: Option<u32>) {
        let style = if ordered.is_some() { "TM_Numeros" } else { "TM_Puces" };
        let _ = write!(out, r#"<text:list text:style-name="{style}">"#);
        for (i, item) in items.iter().enumerate() {
            match (i, ordered) {
                (0, Some(start)) if start != 1 => {
                    let _ = write!(out, r#"<text:list-item text:start-value="{start}">"#);
                }
                _ => out.push_str("<text:list-item>"),
            }
            match item {
                Block::ListItem { content } => {
                    for b in content {
                        match b {
                            // Dans un élément de liste : paragraphes et listes seulement.
                            Block::Paragraph { .. } | Block::BulletList { .. } | Block::OrderedList { .. } => {
                                self.block(b, out, ctx)
                            }
                            Block::Heading { content, attrs } => self.block(
                                &Block::Paragraph {
                                    attrs: attrs.style.clone(),
                                    content: content.clone(),
                                },
                                out,
                                ctx,
                            ),
                            other => {
                                // Autre chose dans une liste : son texte.
                                let text = Document::new(vec![other.clone()]).plain_text();
                                out.push_str("<text:p>");
                                write_text(out, text.trim_end());
                                out.push_str("</text:p>");
                            }
                        }
                    }
                }
                other => self.block(other, out, ctx),
            }
            out.push_str("</text:list-item>");
        }
        out.push_str("</text:list>");
    }

    fn inlines(&mut self, content: &[Inline], out: &mut String) {
        let mut link: Option<String> = None;
        for inline in content {
            let marks: &[Mark] = match inline {
                Inline::Text { marks, .. } => marks,
                _ => &[],
            };
            // Les notes de travail ne sortent jamais de Text Machine.
            if annotations::is_note(marks) {
                continue;
            }
            // Commentaires : début et fin de chaque plage.
            let here: Vec<&CommentAttrs> = marks
                .iter()
                .filter_map(|m| match m {
                    Mark::Comment { attrs } => Some(attrs),
                    _ => None,
                })
                .collect();
            let ended: Vec<String> = self
                .open_comments
                .iter()
                .filter(|id| !here.iter().any(|c| &c.id == *id))
                .cloned()
                .collect();
            if !ended.is_empty() && link.take().is_some() {
                out.push_str("</text:a>");
            }
            for id in ended {
                let _ = write!(out, r#"<office:annotation-end office:name="{}"/>"#, esc(&id));
                self.open_comments.retain(|o| o != &id);
            }
            for c in here {
                if !self.open_comments.contains(&c.id) && self.written_comments.insert(c.id.clone()) {
                    if link.take().is_some() {
                        out.push_str("</text:a>");
                    }
                    write_annotation(out, c);
                    self.open_comments.push(c.id.clone());
                }
            }

            // Lien : ouvert tant que le même lien continue.
            let href = marks.iter().find_map(|m| match m {
                Mark::Link { attrs } => Some(attrs.href.clone()),
                _ => None,
            });
            if link != href {
                if link.is_some() {
                    out.push_str("</text:a>");
                }
                if let Some(h) = &href {
                    let _ = write!(
                        out,
                        r#"<text:a xlink:type="simple" xlink:href="{}" text:style-name="Internet_20_link">"#,
                        esc(h)
                    );
                }
                link = href;
            }

            match inline {
                Inline::Text { text, marks } => {
                    let change = marks.iter().find_map(|m| match m {
                        Mark::Insertion { attrs } => Some((true, attrs)),
                        Mark::Deletion { attrs } => Some((false, attrs)),
                        _ => None,
                    });
                    if let Some((false, attrs)) = change {
                        // Texte retiré : il vit dans la liste des suggestions,
                        // un repère marque sa place.
                        let id = self.change(false, attrs, text);
                        let _ = write!(out, r#"<text:change text:change-id="{id}"/>"#);
                        continue;
                    }
                    let ins = change.map(|(_, a)| self.change(true, a, ""));
                    if let Some(id) = &ins {
                        let _ = write!(out, r#"<text:change-start text:change-id="{id}"/>"#);
                    }
                    match self.text_style(marks) {
                        Some(style) => {
                            let _ = write!(out, r#"<text:span text:style-name="{}">"#, esc(&style));
                            write_text(out, text);
                            out.push_str("</text:span>");
                        }
                        None => write_text(out, text),
                    }
                    if let Some(id) = &ins {
                        let _ = write!(out, r#"<text:change-end text:change-id="{id}"/>"#);
                    }
                }
                Inline::HardBreak => out.push_str("<text:line-break/>"),
                Inline::Footnote { attrs } => {
                    self.notes += 1;
                    let n = self.notes;
                    let _ = write!(
                        out,
                        r#"<text:note text:id="ftn{n}" text:note-class="footnote"><text:note-citation>{n}</text:note-citation><text:note-body>"#
                    );
                    for line in attrs.content.split('\n') {
                        out.push_str(r#"<text:p text:style-name="Footnote">"#);
                        write_text(out, line);
                        out.push_str("</text:p>");
                    }
                    out.push_str("</text:note-body></text:note>");
                }
            }
        }
        if link.is_some() {
            out.push_str("</text:a>");
        }
    }

    /// Déclare une suggestion (ajout ou retrait) et renvoie son numéro.
    fn change(&mut self, insertion: bool, attrs: &ChangeAttrs, deleted: &str) -> String {
        let id = format!("ct{}", self.changes.len() + 1);
        let mut info = format!("<office:change-info><dc:creator>{}</dc:creator>", esc(&attrs.word_author()));
        if !attrs.date.is_empty() {
            let _ = write!(info, "<dc:date>{}</dc:date>", esc(attrs.date.trim_end_matches('Z')));
        }
        info.push_str("</office:change-info>");
        let region = if insertion {
            format!(r#"<text:changed-region xml:id="{id}" text:id="{id}"><text:insertion>{info}</text:insertion></text:changed-region>"#)
        } else {
            format!(
                r#"<text:changed-region xml:id="{id}" text:id="{id}"><text:deletion>{info}<text:p>{}</text:p></text:deletion></text:changed-region>"#,
                esc(deleted)
            )
        };
        self.changes.push(region);
        id
    }

    fn image(&mut self, src: &str, width: Option<f64>, height: Option<f64>, alt: Option<&str>, out: &mut String) {
        let Some((mime, bytes)) = tm_model::images::decode_data_url(src) else {
            return;
        };
        let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format() else {
            return;
        };
        // PNG, JPEG et GIF tels quels (on ne lit que leur taille) ; le reste
        // (WebP…) en PNG.
        let (bytes, mime, ext, (w, h)) = match mime.as_str() {
            "image/png" | "image/jpeg" | "image/jpg" | "image/gif" => {
                let Ok(size) = reader.into_dimensions() else {
                    return;
                };
                let (mime, ext) = match mime.as_str() {
                    "image/png" => ("image/png", "png"),
                    "image/gif" => ("image/gif", "gif"),
                    _ => ("image/jpeg", "jpg"),
                };
                (bytes, mime, ext, size)
            }
            _ => {
                let Ok(img) = reader.decode() else {
                    return;
                };
                let mut png = std::io::Cursor::new(Vec::new());
                if img.write_to(&mut png, image::ImageFormat::Png).is_err() {
                    return;
                }
                (png.into_inner(), "image/png", "png", (img.width(), img.height()))
            }
        };
        let (w, h) = (w as f64, h as f64);
        let name = format!("Pictures/image{}.{ext}", self.pictures.len() + 1);
        // Taille affichée (pixels à 96 ppp) : celle réglée dans l'éditeur,
        // sinon la taille réelle, sans dépasser la largeur du texte.
        let mut dw = width.unwrap_or(w) * 2.54 / 96.0;
        let mut dh = height.map(|h| h * 2.54 / 96.0).unwrap_or(dw * h / w.max(1.0));
        if dw > self.content_width_cm {
            dh *= self.content_width_cm / dw;
            dw = self.content_width_cm;
        }
        let n = self.pictures.len() + 1;
        let _ = write!(
            out,
            r#"<draw:frame draw:name="Image {n}" text:anchor-type="as-char" svg:width="{}cm" svg:height="{}cm" draw:z-index="0"><draw:image xlink:href="{name}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad" draw:mime-type="{mime}"/>"#,
            num(dw),
            num(dh)
        );
        if let Some(alt) = alt.filter(|a| !a.is_empty()) {
            let _ = write!(out, "<svg:desc>{}</svg:desc>", esc(alt));
        }
        out.push_str("</draw:frame>");
        self.pictures.push((name, mime.to_string(), bytes));
    }

    fn table(&mut self, rows: &[Block], out: &mut String) {
        self.tables += 1;
        let t = self.tables;
        let rows: Vec<&Vec<Block>> = rows
            .iter()
            .filter_map(|r| match r {
                Block::TableRow { content } => Some(content),
                _ => None,
            })
            .collect();
        let attrs_of = |c: &Block| match c {
            Block::TableCell { attrs, .. } | Block::TableHeader { attrs, .. } => attrs.clone(),
            _ => tm_model::CellAttrs::default(),
        };
        let cols = rows
            .first()
            .map(|r| r.iter().map(|c| attrs_of(c).colspan.max(1) as usize).sum::<usize>())
            .unwrap_or(1)
            .max(1);
        // Largeur des colonnes : celle réglée à la souris, sinon parts égales.
        let mut widths = vec![self.content_width_cm / cols as f64; cols];
        if let Some(first) = rows.first() {
            let px: Vec<Option<u32>> = first
                .iter()
                .flat_map(|c| {
                    let a = attrs_of(c);
                    (0..a.colspan.max(1) as usize).map(move |i| a.colwidth.as_ref().and_then(|w| w.get(i).copied()).filter(|w| *w > 0))
                })
                .collect();
            if px.len() == cols && px.iter().all(Option::is_some) {
                widths = px.iter().map(|w| w.unwrap() as f64 * 2.54 / 96.0).collect();
            }
        }
        let total: f64 = widths.iter().sum();
        let table_style = self.auto_style(
            "Ta",
            format!(
                r#"<style:style style:name="{{NAME}}" style:family="table"><style:table-properties style:width="{}cm" table:align="left" fo:margin-top="0.2cm" fo:margin-bottom="0.2cm"/></style:style>"#,
                num(total)
            ),
        );
        let _ = write!(out, r#"<table:table table:name="Tableau{t}" table:style-name="{table_style}">"#);
        for w in &widths {
            let style = self.auto_style(
                "Co",
                format!(
                    r#"<style:style style:name="{{NAME}}" style:family="table-column"><style:table-column-properties style:column-width="{}cm"/></style:style>"#,
                    num(*w)
                ),
            );
            let _ = write!(out, r#"<table:table-column table:style-name="{style}"/>"#);
        }
        let cell_style = |w: &mut Self, header: bool| {
            w.auto_style(
                "Ce",
                format!(
                    r#"<style:style style:name="{{NAME}}" style:family="table-cell"><style:table-cell-properties fo:padding="0.1cm" fo:border="0.5pt solid #bdc1c6"{}/></style:style>"#,
                    if header { r##" fo:background-color="#f1f3f4""## } else { "" }
                ),
            )
        };
        // Lignes d'en-tête : celles du haut faites de cases d'en-tête.
        let header_rows = rows
            .iter()
            .take_while(|r| !r.is_empty() && r.iter().all(|c| matches!(c, Block::TableHeader { .. })))
            .count();
        let mut covered: Vec<Vec<usize>> = vec![vec![0; cols]; rows.len()];
        for (r, row) in rows.iter().enumerate() {
            if r == 0 && header_rows > 0 {
                out.push_str("<table:table-header-rows>");
            }
            out.push_str("<table:table-row>");
            let mut col = 0;
            let mut cells = row.iter();
            loop {
                while col < cols && covered[r][col] > 0 {
                    for _ in 0..covered[r][col] {
                        out.push_str("<table:covered-table-cell/>");
                    }
                    col += covered[r][col];
                }
                let Some(cell) = cells.next() else { break };
                let (header, content) = match cell {
                    Block::TableHeader { content, .. } => (true, content),
                    Block::TableCell { content, .. } => (false, content),
                    _ => continue,
                };
                let a = attrs_of(cell);
                let span = (a.colspan.max(1) as usize).min(cols.saturating_sub(col).max(1));
                let rspan = a.rowspan.max(1) as usize;
                let style = cell_style(self, header);
                let _ = write!(out, r#"<table:table-cell table:style-name="{style}" office:value-type="string""#);
                if span > 1 {
                    let _ = write!(out, r#" table:number-columns-spanned="{span}""#);
                }
                if rspan > 1 {
                    let _ = write!(out, r#" table:number-rows-spanned="{rspan}""#);
                    for below in covered.iter_mut().skip(r + 1).take(rspan - 1) {
                        if col < cols {
                            below[col] = span;
                        }
                    }
                }
                out.push('>');
                let inner = Ctx {
                    style: Some(if header { "Table_20_Heading" } else { "Table_20_Contents" }.into()),
                    ..Ctx::default()
                };
                let before = out.len();
                self.blocks(content, out, &inner);
                if out.len() == before {
                    out.push_str("<text:p/>");
                }
                out.push_str("</table:table-cell>");
                for _ in 1..span {
                    out.push_str("<table:covered-table-cell/>");
                }
                col += span;
            }
            out.push_str("</table:table-row>");
            if r + 1 == header_rows {
                out.push_str("</table:table-header-rows>");
            }
        }
        out.push_str("</table:table>");
    }

    fn table_of_contents(&mut self, out: &mut String) {
        out.push_str(r#"<text:table-of-content text:name="Table des matières" text:protected="false"><text:table-of-content-source text:outline-level="3"><text:index-title-template/>"#);
        for level in 1..=3 {
            let _ = write!(
                out,
                r#"<text:table-of-content-entry-template text:outline-level="{level}" text:style-name="Contents_20_{level}"><text:index-entry-link-start/><text:index-entry-text/><text:index-entry-tab-stop style:type="right" style:leader-char="."/><text:index-entry-page-number/><text:index-entry-link-end/></text:table-of-content-entry-template>"#
            );
        }
        out.push_str("</text:table-of-content-source><text:index-body>");
        let entries = self.headings.get(self.section).cloned().unwrap_or_default();
        let mut any = false;
        for (level, text) in entries {
            // Titres 1 à 3 (niveaux 2 à 4 de Text Machine).
            if !(2..=4).contains(&level) {
                continue;
            }
            let l = level - 1;
            let _ = write!(out, r#"<text:p text:style-name="Contents_20_{l}">"#);
            write_text(out, &text);
            out.push_str("</text:p>");
            any = true;
        }
        if !any {
            out.push_str("<text:p/>");
        }
        out.push_str("</text:index-body></text:table-of-content>");
    }

    fn content_xml(&mut self, body: &str) -> String {
        let mut out = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {NS} office:version="1.3">"#
        );
        out.push_str(&self.fonts.decls());
        out.push_str("<office:automatic-styles>");
        out.push_str(&self.auto_xml);
        out.push_str("</office:automatic-styles><office:body><office:text>");
        if !self.changes.is_empty() {
            out.push_str(r#"<text:tracked-changes text:track-changes="false">"#);
            for c in &self.changes {
                out.push_str(c);
            }
            out.push_str("</text:tracked-changes>");
        }
        out.push_str(body);
        out.push_str("</office:text></office:body></office:document-content>");
        out
    }

    fn styles_xml(&mut self) -> String {
        let sheet = self.sheet.clone();
        let mut named = String::new();
        let mut fonts = std::mem::take(&mut self.fonts);
        let normal_font = sheet.normal.font_family.clone().unwrap_or_else(|| tm_model::DEFAULT_FONT.into());
        let normal = ParagraphStyle {
            font_family: Some(normal_font),
            ..sheet.normal.clone()
        };
        #[allow(clippy::too_many_arguments)]
        fn add(named: &mut String, fonts: &mut Fonts, name: &str, display: &str, parent: Option<&str>, style: &ParagraphStyle, extra_para: &str, outline: Option<u8>, class: &str) {
            let parent = parent.map(|p| format!(r#" style:parent-style-name="{p}""#)).unwrap_or_default();
            let outline = outline.map(|l| format!(r#" style:default-outline-level="{l}""#)).unwrap_or_default();
            let _ = write!(
                named,
                r#"<style:style style:name="{name}" style:display-name="{}" style:family="paragraph"{parent}{outline} style:class="{class}"><style:paragraph-properties{}{extra_para}/><style:text-properties{}/></style:style>"#,
                esc(display),
                para_props(style),
                text_props(style, fonts)
            );
        }
        add(&mut named, &mut fonts, "Standard", "Default Paragraph Style", None, &normal, "", None, "text");
        add(&mut named, &mut fonts, "Title", "Title", Some("Standard"), sheet.heading(1), "", None, "chapter");
        for level in 1..=5u8 {
            add(
                &mut named,
                &mut fonts,
                &format!("Heading_20_{level}"),
                &format!("Heading {level}"),
                Some("Standard"),
                sheet.heading(level + 1),
                r#" fo:keep-with-next="always""#,
                Some(level),
                "text",
            );
        }
        let quote = ParagraphStyle {
            indent_left: Some(sheet.quote.indent_left.unwrap_or(1.0)),
            ..sheet.quote.clone()
        };
        add(&mut named, &mut fonts, "Quotations", "Quotations", Some("Standard"), &quote, r#" fo:border-left="1.5pt solid #d6d9de" fo:padding-left="0.3cm""#, None, "html");
        add(&mut named, &mut fonts, "Preformatted_20_Text", "Preformatted Text", Some("Standard"), &sheet.code, r##" fo:background-color="#f1f3f4""##, None, "html");
        let small = ParagraphStyle {
            font_size: (sheet.normal.font_size - 2.0).max(8.0),
            space_before: 0.0,
            space_after: 0.0,
            line_height: 1.15,
            ..normal.clone()
        };
        add(&mut named, &mut fonts, "Footnote", "Footnote", Some("Standard"), &small, "", None, "extra");
        let cell = ParagraphStyle {
            space_before: 0.0,
            space_after: 0.0,
            ..normal.clone()
        };
        add(&mut named, &mut fonts, "Table_20_Contents", "Table Contents", Some("Standard"), &cell, "", None, "extra");
        let head = ParagraphStyle { bold: true, ..cell.clone() };
        add(&mut named, &mut fonts, "Table_20_Heading", "Table Heading", Some("Table_20_Contents"), &head, "", None, "extra");
        add(&mut named, &mut fonts, "Horizontal_20_Line", "Horizontal Line", Some("Standard"), &ParagraphStyle { space_after: 8.0, ..normal.clone() }, r#" fo:border-bottom="0.75pt solid #9aa0a6" fo:padding="0cm""#, None, "html");
        for level in 1..=3u8 {
            let toc = ParagraphStyle {
                indent_left: Some((level - 1) as f64 * 0.5),
                space_before: 0.0,
                space_after: 2.0,
                ..normal.clone()
            };
            add(&mut named, &mut fonts, &format!("Contents_20_{level}"), &format!("Contents {level}"), Some("Standard"), &toc, "", None, "index");
        }
        for level in 1..=tm_model::MAX_TAB_LEVEL {
            let base = sheet.heading(2).clone();
            let style = ParagraphStyle { bold: true, space_before: 0.0, ..base };
            let display = format!("{TAB_STYLE} {level}");
            add(&mut named, &mut fonts, &style_name(&display), &display, Some("Standard"), &style, "", None, "text");
        }
        let postit = ParagraphStyle {
            font_size: (sheet.normal.font_size - 1.0).max(8.0),
            space_before: 0.0,
            space_after: 8.0,
            line_height: 1.2,
            ..normal.clone()
        };
        add(&mut named, &mut fonts, &style_name(POSTIT_STYLE), POSTIT_STYLE, Some("Standard"), &postit, "", None, "text");
        // Styles personnalisés.
        let mut has_subtitle = false;
        let mut has_caption = false;
        for c in &sheet.custom {
            match c.kind {
                StyleKind::Paragraph => {
                    let name = custom_style_name(&c.id);
                    has_subtitle |= name == "Subtitle";
                    has_caption |= name == "Caption";
                    add(&mut named, &mut fonts, &name, &c.name, Some("Standard"), &c.style, "", None, "text");
                }
                StyleKind::Character => {
                    let _ = write!(
                        named,
                        r#"<style:style style:name="{}" style:display-name="{}" style:family="text"><style:text-properties{}/></style:style>"#,
                        style_name(&format!("{CHAR_PREFIX}{}", c.id)),
                        esc(&c.name),
                        text_props(&c.style, &mut fonts)
                    );
                }
            }
        }
        // Sous-titre et Légende cités sans être dans la feuille : styles simples.
        if !has_subtitle {
            add(&mut named, &mut fonts, "Subtitle", "Sous-titre", Some("Standard"), &ParagraphStyle { font_size: 15.0, color: Some("#666666".into()), ..normal.clone() }, "", None, "chapter");
        }
        if !has_caption {
            add(&mut named, &mut fonts, "Caption", "Légende", Some("Standard"), &ParagraphStyle { font_size: 10.0, italic: true, text_align: Some("center".into()), ..normal.clone() }, "", None, "extra");
        }
        named.push_str(r##"<style:style style:name="Internet_20_link" style:display-name="Internet Link" style:family="text"><style:text-properties fo:color="#1a73e8" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color"/></style:style>"##);

        // Mise en page, en-tête, pied de page.
        let p = &self.page;
        let (w, h) = p.dimensions_mm();
        let m = &p.margins;
        let header_lines: Vec<&str> = p.header.lines().filter(|l| !l.trim().is_empty()).collect();
        let footer_lines: Vec<&str> = p.footer.lines().filter(|l| !l.trim().is_empty()).collect();
        let has_header = !header_lines.is_empty();
        let has_footer = !footer_lines.is_empty() || p.page_numbers;
        // Les marges du texte restent celles choisies : l'en-tête est pris dedans.
        let hf = |show: bool, margin: f64, tag: &str| {
            if show {
                format!(
                    r#"<style:{tag}><style:header-footer-properties fo:min-height="0cm" fo:margin-{}="{}mm"/></style:{tag}>"#,
                    if tag == "header-style" { "bottom" } else { "top" },
                    num((margin / 2.0).max(2.0))
                )
            } else {
                format!("<style:{tag}/>")
            }
        };
        let top = if has_header { m.top / 2.0 } else { m.top };
        let bottom = if has_footer { m.bottom / 2.0 } else { m.bottom };
        let layout = format!(
            r#"<style:page-layout style:name="pm1"><style:page-layout-properties fo:page-width="{}mm" fo:page-height="{}mm" style:print-orientation="{}" fo:margin-top="{}mm" fo:margin-bottom="{}mm" fo:margin-left="{}mm" fo:margin-right="{}mm"/>{}{}</style:page-layout><style:page-layout style:name="pm2"><style:page-layout-properties fo:page-width="{}mm" fo:page-height="{}mm" style:print-orientation="{}" fo:margin-top="{}mm" fo:margin-bottom="{}mm" fo:margin-left="{}mm" fo:margin-right="{}mm"/></style:page-layout>"#,
            num(w), num(h), if p.landscape { "landscape" } else { "portrait" },
            num(top), num(bottom), num(m.left), num(m.right),
            hf(has_header, m.top, "header-style"), hf(has_footer, m.bottom, "footer-style"),
            num(w), num(h), if p.landscape { "landscape" } else { "portrait" },
            num(m.top), num(m.bottom), num(m.left), num(m.right),
        );
        let lines_xml = |lines: &[&str]| {
            lines
                .iter()
                .map(|l| format!(r#"<text:p text:style-name="TM_Marge">{}</text:p>"#, esc(l)))
                .collect::<String>()
        };
        let mut master = String::from(r#"<style:master-page style:name="Standard" style:page-layout-name="pm1">"#);
        if has_header {
            let _ = write!(master, "<style:header>{}</style:header>", lines_xml(&header_lines));
        }
        if has_footer {
            master.push_str("<style:footer>");
            master.push_str(&lines_xml(&footer_lines));
            if p.page_numbers {
                master.push_str(r#"<text:p text:style-name="TM_Marge"><text:page-number text:select-page="current">1</text:page-number></text:p>"#);
            }
            master.push_str("</style:footer>");
        }
        master.push_str("</style:master-page>");
        if p.different_first_page {
            master.push_str(r#"<style:master-page style:name="First_20_Page" style:display-name="First Page" style:page-layout-name="pm2" style:next-style-name="Standard"/>"#);
        }
        let margin_style = ParagraphStyle {
            font_size: (sheet.normal.font_size - 2.0).max(8.0),
            space_before: 0.0,
            space_after: 0.0,
            line_height: 1.15,
            text_align: Some("center".into()),
            color: Some("#5f6368".into()),
            ..normal.clone()
        };
        let auto_margin = format!(
            r#"<style:style style:name="TM_Marge" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties{}/><style:text-properties{}/></style:style>"#,
            para_props(&margin_style),
            text_props(&margin_style, &mut fonts)
        );
        let defaults = format!(
            r#"<style:default-style style:family="paragraph"><style:text-properties{} fo:language="fr" fo:country="FR"/></style:default-style>"#,
            text_props(&normal, &mut fonts)
        );
        let out = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles {NS} office:version="1.3">{}<office:styles>{defaults}{named}{LIST_STYLES_NAMED}</office:styles><office:automatic-styles>{layout}{auto_margin}</office:automatic-styles><office:master-styles>{master}</office:master-styles></office:document-styles>"#,
            fonts.decls()
        );
        self.fonts = fonts;
        out
    }

    fn manifest(&self) -> String {
        let mut out = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="application/vnd.oasis.opendocument.text"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>"#);
        for (name, mime, _) in &self.pictures {
            let _ = write!(out, r#"<manifest:file-entry manifest:full-path="{name}" manifest:media-type="{mime}"/>"#);
        }
        out.push_str("</manifest:manifest>");
        out
    }
}

/// Listes à puces et numérotées, sur cinq niveaux d'imbrication.
const LIST_STYLES_NAMED: &str = concat!(
    r#"<text:list-style style:name="TM_Puces" style:display-name="TM Puces">"#,
    r#"<text:list-level-style-bullet text:level="1" text:bullet-char="•"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="1.27cm" fo:text-indent="-0.635cm" fo:margin-left="1.27cm"/></style:list-level-properties></text:list-level-style-bullet>"#,
    r#"<text:list-level-style-bullet text:level="2" text:bullet-char="◦"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="1.905cm" fo:text-indent="-0.635cm" fo:margin-left="1.905cm"/></style:list-level-properties></text:list-level-style-bullet>"#,
    r#"<text:list-level-style-bullet text:level="3" text:bullet-char="▪"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="2.54cm" fo:text-indent="-0.635cm" fo:margin-left="2.54cm"/></style:list-level-properties></text:list-level-style-bullet>"#,
    r#"<text:list-level-style-bullet text:level="4" text:bullet-char="•"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="3.175cm" fo:text-indent="-0.635cm" fo:margin-left="3.175cm"/></style:list-level-properties></text:list-level-style-bullet>"#,
    r#"<text:list-level-style-bullet text:level="5" text:bullet-char="◦"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="3.81cm" fo:text-indent="-0.635cm" fo:margin-left="3.81cm"/></style:list-level-properties></text:list-level-style-bullet>"#,
    r#"</text:list-style>"#,
    r#"<text:list-style style:name="TM_Numeros" style:display-name="TM Numéros">"#,
    r#"<text:list-level-style-number text:level="1" style:num-suffix="." style:num-format="1"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="1.27cm" fo:text-indent="-0.635cm" fo:margin-left="1.27cm"/></style:list-level-properties></text:list-level-style-number>"#,
    r#"<text:list-level-style-number text:level="2" style:num-suffix="." style:num-format="a"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="1.905cm" fo:text-indent="-0.635cm" fo:margin-left="1.905cm"/></style:list-level-properties></text:list-level-style-number>"#,
    r#"<text:list-level-style-number text:level="3" style:num-suffix="." style:num-format="i"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="2.54cm" fo:text-indent="-0.635cm" fo:margin-left="2.54cm"/></style:list-level-properties></text:list-level-style-number>"#,
    r#"<text:list-level-style-number text:level="4" style:num-suffix="." style:num-format="1"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="3.175cm" fo:text-indent="-0.635cm" fo:margin-left="3.175cm"/></style:list-level-properties></text:list-level-style-number>"#,
    r#"<text:list-level-style-number text:level="5" style:num-suffix="." style:num-format="a"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="3.81cm" fo:text-indent="-0.635cm" fo:margin-left="3.81cm"/></style:list-level-properties></text:list-level-style-number>"#,
    r#"</text:list-style>"#,
);

/// Un commentaire (et ses réponses, une par paragraphe « — Auteur : »).
fn write_annotation(out: &mut String, c: &CommentAttrs) {
    let _ = write!(out, r#"<office:annotation office:name="{}""#, esc(&c.id));
    if c.resolved {
        out.push_str(r#" loext:resolved="true""#);
    }
    out.push('>');
    let _ = write!(out, "<dc:creator>{}</dc:creator>", esc(&c.author));
    if !c.date.is_empty() {
        let _ = write!(out, "<dc:date>{}</dc:date>", esc(c.date.trim_end_matches('Z')));
    }
    for line in c.text.split('\n') {
        out.push_str("<text:p>");
        write_text(out, line);
        out.push_str("</text:p>");
    }
    for r in &c.replies {
        let _ = write!(out, "<text:p>{REPLY_MARK}");
        write_text(out, &r.author);
        if !r.date.is_empty() {
            out.push_str(" (");
            write_text(out, &r.date);
            out.push(')');
        }
        out.push_str(" : ");
        write_text(out, &r.text.replace('\n', " "));
        out.push_str("</text:p>");
    }
    out.push_str("</office:annotation>");
}

/// Du texte, avec les espaces répétées (`<text:s/>`) et les tabulations.
fn write_text(out: &mut String, text: &str) {
    let mut spaces = 0usize;
    let flush = |out: &mut String, spaces: &mut usize, at_start: bool| {
        if *spaces == 0 {
            return;
        }
        // Une seule espace au milieu du texte s'écrit telle quelle.
        if *spaces == 1 && !at_start {
            out.push(' ');
        } else if at_start {
            let _ = write!(out, r#"<text:s text:c="{}"/>"#, *spaces);
        } else {
            out.push(' ');
            if *spaces > 1 {
                let _ = write!(out, r#"<text:s text:c="{}"/>"#, *spaces - 1);
            }
        }
        *spaces = 0;
    };
    let mut at_start = true;
    for c in text.chars() {
        match c {
            ' ' => spaces += 1,
            '\t' => {
                flush(out, &mut spaces, at_start);
                out.push_str("<text:tab/>");
                at_start = false;
            }
            '\n' => {
                flush(out, &mut spaces, at_start);
                out.push_str("<text:line-break/>");
                at_start = true;
            }
            c => {
                flush(out, &mut spaces, at_start);
                out.push_str(&esc(&c.to_string()));
                at_start = false;
            }
        }
    }
    // Espaces à la fin : gardées.
    if spaces > 0 {
        if at_start {
            let _ = write!(out, r#"<text:s text:c="{spaces}"/>"#);
        } else {
            out.push(' ');
            if spaces > 1 {
                let _ = write!(out, r#"<text:s text:c="{}"/>"#, spaces - 1);
            }
        }
    }
}

/// « 14pt », « 18px », « 1.2em » → points.
pub(crate) fn parse_size_pt(value: &str) -> Option<f64> {
    let v = value.trim();
    if let Some(n) = v.strip_suffix("pt") {
        return n.trim().parse().ok();
    }
    if let Some(n) = v.strip_suffix("px") {
        return n.trim().parse::<f64>().ok().map(|px| px * 0.75);
    }
    v.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_de_style() {
        assert_eq!(style_name("Heading 1"), "Heading_20_1");
        assert_eq!(style_name("TM Onglet 2"), "TM_20_Onglet_20_2");
        assert_eq!(style_name("TM_dialogue"), "TM_dialogue");
        assert_eq!(style_name("Légende"), "L_e9_gende");
    }

    #[test]
    fn espaces_et_tabulations() {
        let mut out = String::new();
        write_text(&mut out, "  a  b\tc ");
        assert_eq!(out, r#"<text:s text:c="2"/>a <text:s text:c="1"/>b<text:tab/>c "#);
    }
}
