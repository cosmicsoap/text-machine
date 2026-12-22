//! Lecture des fichiers LibreOffice (`.odt`).
//!
//! On lit `styles.xml` (styles nommés, mise en page) et `content.xml` (le
//! texte et ses styles « automatiques ») avec roxmltree, puis on parcourt
//! le texte pour reconstruire le modèle de Text Machine. Un style automatique
//! (« P3 », « T7 ») hérite d'un style nommé (« Heading 1 »…) : on remonte la
//! chaîne des parents pour trouver chaque propriété.

use std::collections::HashMap;
use std::io::Read;

use base64::Engine;
use roxmltree::{Document as Xml, Node};
use tm_model::{
    postits, Block, BlockStyle, CellAttrs, ChangeAttrs, CharStyleAttrs, CommentAttrs, CommentReply,
    CustomStyle, Document, FootnoteAttrs, HeadingAttrs, HighlightAttrs, ImageAttrs, Inline,
    LinkAttrs, Margins, Mark, OrderedListAttrs, PageSetup, ParagraphStyle, StyleKind,
    StyleSheet, TabTitleAttrs, TaskItemAttrs, TextStyleAttrs, MAX_TAB_LEVEL,
};

use crate::OdtError;

const OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const FO: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const SVG: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const LOEXT: &str = "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0";

/// Ce qu'on lit dans un fichier LibreOffice.
pub type Imported = (Document, PageSetup, StyleSheet);

/// Lit un fichier `.odt` sur le disque.
pub fn open(path: impl AsRef<std::path::Path>) -> Result<Imported, OdtError> {
    import(&std::fs::read(path)?)
}

fn odt_err(e: impl std::fmt::Display) -> OdtError {
    OdtError::Odt(e.to_string())
}

/// Lit un fichier `.odt` : le document (avec ses titres d'onglet), sa mise
/// en page et ses styles.
pub fn import(bytes: &[u8]) -> Result<Imported, OdtError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(odt_err)?;
    let mut part = |name: &str| -> Option<Vec<u8>> {
        let mut f = zip.by_name(name).ok()?;
        let mut data = Vec::new();
        f.read_to_end(&mut data).ok()?;
        Some(data)
    };
    let content = part("content.xml").ok_or_else(|| odt_err("content.xml manquant"))?;
    let styles = part("styles.xml").unwrap_or_default();
    let content = String::from_utf8_lossy(&content).into_owned();
    let styles = String::from_utf8_lossy(&styles).into_owned();
    let content_xml = Xml::parse(&content).map_err(odt_err)?;
    let styles_xml = if styles.is_empty() { None } else { Xml::parse(&styles).ok() };

    // Images : les fichiers cités par le texte.
    let mut pictures = HashMap::new();
    for n in content_xml.descendants().filter(|n| n.has_tag_name((DRAW, "image"))) {
        if let Some(href) = n.attribute((XLINK, "href")) {
            if let Some(data) = part(href) {
                pictures.insert(href.to_string(), data);
            }
        }
    }

    let mut reader = Reader::new(styles_xml.as_ref(), &content_xml);
    reader.pictures = pictures;
    let mut page = reader.page_setup(styles_xml.as_ref());
    let (w, _) = page.dimensions_mm();
    reader.content_cm = ((w - page.margins.left - page.margins.right) / 10.0).max(5.0);
    let body = content_xml
        .descendants()
        .find(|n| n.has_tag_name((OFFICE, "text")))
        .ok_or_else(|| odt_err("pas de texte"))?;
    if let Some(first) = reader.first_page_number(body) {
        page.first_page_number = first;
    }
    reader.read_changes(body);
    let mut out = Vec::new();
    reader.blocks(body, &mut out, &Ctx::default());
    let content = postits::group_postits(group(out));
    let sheet = reader.style_sheet();
    Ok((Document::new(content), page, sheet))
}

/// Un style lu : famille, parent, nom affiché, propriétés.
#[derive(Default, Clone)]
struct StyleDef {
    family: String,
    parent: Option<String>,
    display: Option<String>,
    automatic: bool,
    para: HashMap<String, String>,
    text: HashMap<String, String>,
    list_style: Option<String>,
}

/// Un niveau de liste : numérotée ou à puces.
type ListDef = Vec<bool>;

#[derive(Default, Clone)]
struct Ctx {
    /// Style de liste en cours (hérité par les listes imbriquées).
    list_style: Option<String>,
    list_level: usize,
}

/// Un bloc lu, avant de regrouper citations, code et cases à cocher.
enum Item {
    Block(Block),
    Quote(Block),
    Code(String),
    Task { checked: bool, para: Block },
}

struct Change {
    insertion: bool,
    attrs: ChangeAttrs,
    deleted: String,
}

struct Reader {
    styles: HashMap<String, StyleDef>,
    lists: HashMap<String, ListDef>,
    pictures: HashMap<String, Vec<u8>>,
    changes: HashMap<String, Change>,
    notes: usize,
    /// Commentaires ouverts (par nom), et leur contenu.
    open_comments: Vec<CommentAttrs>,
    comment_count: usize,
    /// Insertion en cours (suggestion).
    open_insertion: Option<ChangeAttrs>,
    /// Polices déclarées : nom dans le fichier → famille.
    fonts: HashMap<String, String>,
    /// Largeur du texte sur la page, en cm.
    content_cm: f64,
    /// Styles d'autres logiciels utilisés (nom du style).
    used_custom: std::collections::BTreeSet<String>,
}

fn attr_map(node: Option<Node>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(n) = node {
        for a in n.attributes() {
            // « fo:font-weight » : préfixe habituel + nom local.
            let prefix = match a.namespace() {
                Some(FO) => "fo:",
                Some(STYLE) => "style:",
                Some(SVG) => "svg:",
                Some(TABLE) => "table:",
                Some(LOEXT) => "loext:",
                _ => "",
            };
            out.insert(format!("{prefix}{}", a.name()), a.value().to_string());
        }
    }
    out
}

impl Reader {
    fn new(styles: Option<&Xml>, content: &Xml) -> Self {
        let mut r = Self {
            styles: HashMap::new(),
            lists: HashMap::new(),
            pictures: HashMap::new(),
            changes: HashMap::new(),
            notes: 0,
            open_comments: Vec::new(),
            comment_count: 0,
            open_insertion: None,
            content_cm: 16.0,
            fonts: HashMap::new(),
            used_custom: Default::default(),
        };
        for doc in styles.into_iter().chain(std::iter::once(content)) {
            for n in doc.descendants() {
                let automatic = n
                    .parent()
                    .is_some_and(|p| p.has_tag_name((OFFICE, "automatic-styles")));
                if n.has_tag_name((STYLE, "font-face")) {
                    if let (Some(name), Some(family)) = (n.attribute((STYLE, "name")), n.attribute((SVG, "font-family"))) {
                        r.fonts.insert(name.to_string(), family.trim_matches(['\'', '"']).to_string());
                    }
                } else if n.has_tag_name((STYLE, "style")) {
                    let Some(name) = n.attribute((STYLE, "name")) else { continue };
                    let child = |tag: &str| n.children().find(|c| c.has_tag_name((STYLE, tag)));
                    r.styles.insert(
                        name.to_string(),
                        StyleDef {
                            family: n.attribute((STYLE, "family")).unwrap_or_default().to_string(),
                            parent: n.attribute((STYLE, "parent-style-name")).map(str::to_string),
                            display: n.attribute((STYLE, "display-name")).map(str::to_string),
                            automatic,
                            para: attr_map(child("paragraph-properties").or_else(|| child("table-column-properties"))),
                            text: attr_map(child("text-properties")),
                            list_style: n.attribute((STYLE, "list-style-name")).map(str::to_string),
                        },
                    );
                } else if n.has_tag_name((STYLE, "default-style"))
                    && n.attribute((STYLE, "family")) == Some("paragraph")
                {
                    let child = |tag: &str| n.children().find(|c| c.has_tag_name((STYLE, tag)));
                    r.styles.insert(
                        "\u{0}default".into(),
                        StyleDef {
                            family: "paragraph".into(),
                            para: attr_map(child("paragraph-properties")),
                            text: attr_map(child("text-properties")),
                            ..Default::default()
                        },
                    );
                } else if n.has_tag_name((TEXT, "list-style")) {
                    let Some(name) = n.attribute((STYLE, "name")) else { continue };
                    let mut levels = vec![false; 10];
                    for l in n.children().filter(|c| c.is_element()) {
                        let level: usize = l
                            .attribute((TEXT, "level"))
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(1);
                        let numbered = l.has_tag_name((TEXT, "list-level-style-number"))
                            && l.attribute((STYLE, "num-format")).is_some_and(|f| !f.is_empty());
                        if (1..=10).contains(&level) {
                            levels[level - 1] = numbered;
                        }
                    }
                    r.lists.insert(name.to_string(), levels);
                }
            }
        }
        r
    }

    /// La famille d'une police déclarée (« Arial1 » → « Arial »).
    fn font(&self, name: &str) -> String {
        self.fonts.get(name).cloned().unwrap_or_else(|| name.to_string())
    }

    /// Une propriété d'un style, cherchée dans ses parents si besoin.
    fn prop(&self, style: Option<&str>, para: bool, key: &str) -> Option<String> {
        let mut name = style.map(str::to_string);
        let mut guard = 0;
        while let Some(n) = name {
            let def = self.styles.get(&n)?;
            let map = if para { &def.para } else { &def.text };
            if let Some(v) = map.get(key) {
                return Some(v.clone());
            }
            name = def.parent.clone();
            guard += 1;
            if guard > 20 {
                break;
            }
        }
        let def = self.styles.get("\u{0}default")?;
        (if para { &def.para } else { &def.text }).get(key).cloned()
    }

    /// Une propriété d'un style nommé, sans remonter jusqu'au texte normal
    /// (« Standard ») : ce qui vient de lui est déjà dans le style de base.
    fn style_prop(&self, name: &str, para: bool, key: &str) -> Option<String> {
        if name == "Standard" || name == "\u{0}default" {
            return self.prop(Some(name), para, key);
        }
        let mut current = Some(name.to_string());
        let mut guard = 0;
        while let Some(n) = current.filter(|n| n != "Standard" && guard < 20) {
            let def = self.styles.get(&n)?;
            if let Some(v) = (if para { &def.para } else { &def.text }).get(key) {
                return Some(v.clone());
            }
            current = def.parent.clone();
            guard += 1;
        }
        None
    }

    /// Le premier style nommé (non automatique) de la chaîne, et son nom affiché.
    fn named(&self, style: Option<&str>) -> Option<(String, String)> {
        let mut name = style.map(str::to_string);
        let mut guard = 0;
        while let Some(n) = name {
            let def = self.styles.get(&n)?;
            if !def.automatic {
                let display = def.display.clone().unwrap_or_else(|| unescape_name(&n));
                return Some((n, display));
            }
            name = def.parent.clone();
            guard += 1;
            if guard > 20 {
                break;
            }
        }
        None
    }

    fn list_style_of(&self, style: Option<&str>) -> Option<String> {
        let mut name = style.map(str::to_string);
        while let Some(n) = name {
            let def = self.styles.get(&n)?;
            if def.list_style.is_some() {
                return def.list_style.clone();
            }
            name = def.parent.clone();
        }
        None
    }

    /// Les suggestions déclarées en tête du texte.
    fn read_changes(&mut self, body: Node) {
        for region in body.descendants().filter(|n| n.has_tag_name((TEXT, "changed-region"))) {
            let id = region
                .attribute((TEXT, "id"))
                .or_else(|| region.attribute(("http://www.w3.org/XML/1998/namespace", "id")))
                .unwrap_or_default()
                .to_string();
            let Some(kind) = region.children().find(|c| c.is_element()) else { continue };
            let insertion = kind.has_tag_name((TEXT, "insertion"));
            if !insertion && !kind.has_tag_name((TEXT, "deletion")) {
                continue;
            }
            let info = kind.children().find(|c| c.has_tag_name((OFFICE, "change-info")));
            let text_of = |tag: &str| {
                info.and_then(|i| i.children().find(|c| c.has_tag_name((DC, tag))))
                    .and_then(|c| c.text())
                    .unwrap_or_default()
                    .to_string()
            };
            let deleted = kind
                .children()
                .filter(|c| c.has_tag_name((TEXT, "p")) || c.has_tag_name((TEXT, "h")))
                .map(plain)
                .collect::<Vec<_>>()
                .join("\n");
            self.changes.insert(
                id,
                Change {
                    insertion,
                    attrs: ChangeAttrs::from_word_author(&text_of("creator"), &text_of("date")),
                    deleted,
                },
            );
        }
    }

    fn blocks(&mut self, parent: Node, out: &mut Vec<Item>, ctx: &Ctx) {
        for n in parent.children().filter(|n| n.is_element()) {
            match (n.tag_name().namespace(), n.tag_name().name()) {
                (Some(TEXT), "p") => self.paragraph(n, None, out),
                (Some(TEXT), "h") => {
                    let level = n
                        .attribute((TEXT, "outline-level"))
                        .and_then(|v| v.parse::<u8>().ok())
                        .unwrap_or(1);
                    self.paragraph(n, Some(level), out)
                }
                (Some(TEXT), "list") => {
                    let list = self.list(n, ctx);
                    out.push(Item::Block(list));
                }
                (Some(TABLE), "table") => out.push(Item::Block(self.table(n))),
                (Some(TEXT), "table-of-content") => out.push(Item::Block(Block::TableOfContents)),
                (Some(TEXT), "section" | "soft-page-break") | (Some(TEXT), "index-body") => {
                    self.blocks(n, out, ctx)
                }
                (Some(TEXT), "tracked-changes" | "sequence-decls" | "variable-decls" | "user-field-decls") => {}
                _ => {}
            }
        }
    }

    fn list(&mut self, node: Node, ctx: &Ctx) -> Block {
        let style = node
            .attribute((TEXT, "style-name"))
            .map(str::to_string)
            .or_else(|| ctx.list_style.clone())
            .or_else(|| {
                // Style de liste venu du style du premier paragraphe.
                node.descendants()
                    .find(|d| d.has_tag_name((TEXT, "p")))
                    .and_then(|p| self.list_style_of(p.attribute((TEXT, "style-name"))))
            });
        let ordered = style
            .as_ref()
            .and_then(|s| self.lists.get(s))
            .and_then(|l| l.get(ctx.list_level).copied())
            .unwrap_or(false);
        let inner = Ctx {
            list_style: style,
            list_level: ctx.list_level + 1,
        };
        let mut items = Vec::new();
        let mut start = 1;
        for (i, item) in node
            .children()
            .filter(|c| c.has_tag_name((TEXT, "list-item")) || c.has_tag_name((TEXT, "list-header")))
            .enumerate()
        {
            if i == 0 {
                if let Some(v) = item.attribute((TEXT, "start-value")).and_then(|v| v.parse().ok()) {
                    start = v;
                }
            }
            let mut parts = Vec::new();
            self.blocks(item, &mut parts, &inner);
            let mut content: Vec<Block> = group(parts);
            if content.is_empty() {
                content.push(Block::Paragraph {
                    attrs: BlockStyle::default(),
                    content: vec![],
                });
            }
            // Dans une liste : pas de retrait en plus.
            for b in &mut content {
                if let Block::Paragraph { attrs, .. } = b {
                    attrs.indent = None;
                }
            }
            items.push(Block::ListItem { content });
        }
        if ordered {
            Block::OrderedList {
                attrs: OrderedListAttrs { start },
                content: items,
            }
        } else {
            Block::BulletList { content: items }
        }
    }

    fn paragraph(&mut self, node: Node, outline: Option<u8>, out: &mut Vec<Item>) {
        let style = node.attribute((TEXT, "style-name"));
        let named = self.named(style);
        let display = named.as_ref().map(|(_, d)| d.as_str()).unwrap_or("");
        let internal = named.as_ref().map(|(n, _)| n.as_str()).unwrap_or("");

        // Saut de page avant le paragraphe.
        let brk = self.prop(style, true, "fo:break-before").as_deref() == Some("page")
            && !display.starts_with(crate::TAB_STYLE);
        if brk {
            out.push(Item::Block(Block::PageBreak));
        }

        // Titre d'onglet.
        if let Some(level) = display
            .strip_prefix(crate::TAB_STYLE)
            .and_then(|l| l.trim().parse::<u8>().ok())
        {
            out.push(Item::Block(Block::TabTitle {
                attrs: TabTitleAttrs {
                    level: level.clamp(1, MAX_TAB_LEVEL),
                    title: plain(node).trim().to_string(),
                },
            }));
            return;
        }
        // Post-it : le texte et la couleur du fond.
        if display == crate::POSTIT_STYLE {
            let color = self
                .prop(style, true, "fo:background-color")
                .map(|c| postits::nearest_postit_color(&c))
                .unwrap_or_else(|| "jaune".into());
            let text = plain(node).replace('\u{a0}', " ");
            out.push(Item::Block(Block::Postit {
                attrs: tm_model::PostitAttrs { color },
                content: postits::postit_content(text.trim_matches(' ')),
            }));
            return;
        }
        // Ligne horizontale.
        if display == "Horizontal Line" && plain(node).trim().is_empty() {
            out.push(Item::Block(Block::HorizontalRule));
            return;
        }
        // Code : une ligne par paragraphe, regroupées ensuite.
        if matches!(display, "Preformatted Text" | "Source Text") {
            out.push(Item::Code(plain(node)));
            return;
        }

        // Titre : `text:h`, ou style de titre.
        let heading_level = if display == "Title" || internal == "Title" {
            Some(1)
        } else if let Some(level) = outline.filter(|l| *l > 0) {
            Some((level + 1).min(6))
        } else {
            display
                .strip_prefix("Heading ")
                .and_then(|n| n.trim().parse::<u8>().ok())
                .map(|n| (n + 1).min(6))
        };

        let mut attrs = BlockStyle::default();
        // Ce que le style automatique change (alignement, interligne, retrait).
        let auto = style.and_then(|s| self.styles.get(s)).filter(|d| d.automatic).cloned();
        if let Some(def) = &auto {
            if let Some(a) = def.para.get("fo:text-align") {
                attrs.text_align = match a.as_str() {
                    "center" => Some("center".into()),
                    "end" | "right" => Some("right".into()),
                    "justify" => Some("justify".into()),
                    _ => None,
                };
            }
            if let Some(lh) = def.para.get("fo:line-height").and_then(|v| v.strip_suffix('%')) {
                if let Ok(v) = lh.trim().parse::<f64>() {
                    attrs.line_height = Some(format_number(v / 100.0));
                }
            }
            if let Some(ml) = def.para.get("fo:margin-left").and_then(|v| length_cm(v)) {
                let steps = (ml / crate::INDENT_STEP_CM).round() as i64;
                if steps > 0 {
                    attrs.indent = Some(steps.min(8) as u8);
                }
            }
        }
        // Style de paragraphe : citation, style à soi…
        let mut quote = false;
        if heading_level.is_none() {
            if let Some(id) = internal.strip_prefix(crate::CUSTOM_PREFIX) {
                attrs.custom_style = Some(id.to_string());
            } else {
                match foreign_style(display) {
                    Foreign::Quote => quote = true,
                    Foreign::Builtin(id) => attrs.custom_style = Some(id.into()),
                    Foreign::Custom => {
                        self.used_custom.insert(internal.to_string());
                        attrs.custom_style = Some(foreign_id(display));
                    }
                    Foreign::Normal => {}
                }
            }
        }
        if quote {
            // Le retrait vient du style de citation.
            attrs.indent = None;
        }

        // Mise en forme posée sur tout le paragraphe (style automatique).
        let base = auto.map(|d| self.text_marks(&d.text)).unwrap_or_default();
        let mut pieces = Vec::new();
        let mut inlines = Vec::new();
        self.inlines(node, &base, &mut inlines, &mut pieces);
        pieces.push(Piece::Text(inlines));

        let had_other = pieces.iter().any(|p| !matches!(p, Piece::Text(_)));
        let mut first = true;
        for piece in pieces {
            match piece {
                Piece::Block(b) => out.push(Item::Block(b)),
                Piece::Text(mut content) => {
                    if content.is_empty() && had_other {
                        continue;
                    }
                    let block = match heading_level {
                        Some(level) => Block::Heading {
                            attrs: HeadingAttrs {
                                level,
                                style: attrs.clone(),
                            },
                            content,
                        },
                        None => {
                            // Case à cocher : « ☐ » ou « ☑ » en tête.
                            if first {
                                if let Some(checked) = take_checkbox(&mut content) {
                                    let para = Block::Paragraph {
                                        attrs: BlockStyle {
                                            indent: None,
                                            ..attrs.clone()
                                        },
                                        content,
                                    };
                                    out.push(Item::Task { checked, para });
                                    first = false;
                                    continue;
                                }
                            }
                            Block::Paragraph {
                                attrs: attrs.clone(),
                                content,
                            }
                        }
                    };
                    out.push(if quote { Item::Quote(block) } else { Item::Block(block) });
                }
            }
            first = false;
        }
    }

    /// Les marques d'un style de texte (gras, couleur…).
    fn text_marks(&self, props: &HashMap<String, String>) -> Vec<Mark> {
        let mut marks = Vec::new();
        let get = |k: &str| props.get(k).map(String::as_str);
        if matches!(get("fo:font-weight"), Some(w) if w == "bold" || w.parse::<u16>().is_ok_and(|n| n >= 600)) {
            marks.push(Mark::Bold);
        }
        if matches!(get("fo:font-style"), Some("italic" | "oblique")) {
            marks.push(Mark::Italic);
        }
        if get("style:text-underline-style").is_some_and(|u| u != "none") {
            marks.push(Mark::Underline);
        }
        if get("style:text-line-through-style").is_some_and(|u| u != "none") {
            marks.push(Mark::Strike);
        }
        match get("style:text-position").map(|p| p.split_whitespace().next().unwrap_or("")) {
            Some("super") => marks.push(Mark::Superscript),
            Some("sub") => marks.push(Mark::Subscript),
            Some(v) if v.trim_end_matches('%').parse::<f64>().is_ok_and(|n| n > 0.0) => marks.push(Mark::Superscript),
            Some(v) if v.trim_end_matches('%').parse::<f64>().is_ok_and(|n| n < 0.0) => marks.push(Mark::Subscript),
            _ => {}
        }
        let mut ts = TextStyleAttrs::default();
        if let Some(font) = get("style:font-name").map(|n| self.font(n)).or(get("fo:font-family").map(str::to_string)) {
            let font = font.trim_matches(['\'', '"']);
            let (family, weight) = split_weight(font);
            ts.font_family = Some(family);
            ts.font_weight = weight.map(|w| w.to_string());
        }
        if let Some(size) = get("fo:font-size").and_then(length_pt) {
            ts.font_size = Some(format!("{}pt", format_number(size)));
        }
        if let Some(c) = get("fo:color").filter(|c| c.starts_with('#') && *c != "#000000") {
            ts.color = Some(c.to_lowercase());
        }
        if ts.font_family.as_deref() == Some(tm_model::CODE_FONT) && ts.font_size.is_none() && ts.color.is_none() {
            // Police du code seule : du code dans le texte.
            marks.push(Mark::Code);
        } else if ts != TextStyleAttrs::default() {
            marks.push(Mark::TextStyle { attrs: ts });
        }
        if let Some(bg) = get("fo:background-color").filter(|c| c.starts_with('#')) {
            marks.push(Mark::Highlight {
                attrs: HighlightAttrs {
                    color: Some(bg.to_lowercase()),
                },
            });
        }
        marks
    }

    fn span_marks(&self, style: Option<&str>) -> Vec<Mark> {
        let Some(name) = style else { return Vec::new() };
        let Some(def) = self.styles.get(name) else { return Vec::new() };
        let mut marks = Vec::new();
        // Style de caractère de Text Machine.
        let named = if def.automatic { def.parent.clone() } else { Some(name.to_string()) };
        if let Some(id) = named
            .as_deref()
            .and_then(|n| n.strip_prefix(crate::CHAR_PREFIX))
        {
            marks.push(Mark::CharStyle {
                attrs: CharStyleAttrs { id: id.to_string() },
            });
        }
        if def.automatic || named.as_deref() != Some(name) {
            marks.extend(self.text_marks(&def.text));
        } else if named.as_deref().is_some_and(|n| !n.starts_with(crate::CHAR_PREFIX) && n != "Internet_20_link") {
            // Autre style de caractère nommé : ses propriétés directement.
            marks.extend(self.text_marks(&def.text));
        }
        marks
    }

    fn inlines(&mut self, node: Node, marks: &[Mark], out: &mut Vec<Inline>, pieces: &mut Vec<Piece>) {
        for c in node.children() {
            if c.is_text() {
                let text = collapse(c.text().unwrap_or_default());
                self.push_text(out, &text, marks);
                continue;
            }
            if !c.is_element() {
                continue;
            }
            match (c.tag_name().namespace(), c.tag_name().name()) {
                (Some(TEXT), "span") => {
                    let mut m = marks.to_vec();
                    merge_marks(&mut m, self.span_marks(c.attribute((TEXT, "style-name"))));
                    self.inlines(c, &m, out, pieces);
                }
                (Some(TEXT), "a") => {
                    let mut m = marks.to_vec();
                    if let Some(href) = c.attribute((XLINK, "href")) {
                        m.push(Mark::Link {
                            attrs: LinkAttrs {
                                href: href.to_string(),
                                chip: None,
                            },
                        });
                    }
                    self.inlines(c, &m, out, pieces);
                }
                (Some(TEXT), "s") => {
                    let n: usize = c.attribute((TEXT, "c")).and_then(|v| v.parse().ok()).unwrap_or(1);
                    self.push_text(out, &" ".repeat(n), marks);
                }
                (Some(TEXT), "tab") => self.push_text(out, "\t", marks),
                (Some(TEXT), "line-break") => out.push(Inline::HardBreak),
                (Some(TEXT), "note") => {
                    let body = c.children().find(|b| b.has_tag_name((TEXT, "note-body")));
                    let content = body
                        .map(|b| {
                            b.children()
                                .filter(|p| p.is_element())
                                .map(plain)
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_default();
                    self.notes += 1;
                    out.push(Inline::Footnote {
                        attrs: FootnoteAttrs {
                            id: format!("n{}", self.notes),
                            content: content.trim().to_string(),
                        },
                    });
                }
                (Some(OFFICE), "annotation") => {
                    let comment = self.comment(c);
                    if c.attribute((OFFICE, "name")).is_some() {
                        self.open_comments.push(comment);
                    } else {
                        // Commentaire sans plage : posé sur le morceau d'avant.
                        if let Some(Inline::Text { marks, .. }) = out.iter_mut().rev().find(|i| matches!(i, Inline::Text { .. })) {
                            marks.push(Mark::Comment { attrs: comment });
                        }
                    }
                }
                (Some(OFFICE), "annotation-end") => {
                    let name = c.attribute((OFFICE, "name")).unwrap_or_default();
                    self.open_comments.retain(|o| o.id != format!("c-{name}") && o.id != name);
                }
                (Some(TEXT), "change-start") => {
                    let id = c.attribute((TEXT, "change-id")).unwrap_or_default();
                    if let Some(ch) = self.changes.get(id).filter(|ch| ch.insertion) {
                        self.open_insertion = Some(ch.attrs.clone());
                    }
                }
                (Some(TEXT), "change-end") => self.open_insertion = None,
                (Some(TEXT), "change") => {
                    let id = c.attribute((TEXT, "change-id")).unwrap_or_default();
                    if let Some(ch) = self.changes.get(id).filter(|ch| !ch.insertion) {
                        let mut m = marks.to_vec();
                        m.push(Mark::Deletion { attrs: ch.attrs.clone() });
                        let text = ch.deleted.clone();
                        push_text(out, &text, &m);
                    }
                }
                (Some(DRAW), "frame") => {
                    if let Some(img) = self.image(c) {
                        pieces.push(Piece::Text(std::mem::take(out)));
                        pieces.push(Piece::Block(img));
                    } else {
                        // Zone de texte : son texte.
                        for tb in c.children().filter(|t| t.has_tag_name((DRAW, "text-box"))) {
                            for p in tb.children().filter(|p| p.is_element()) {
                                self.inlines(p, marks, out, pieces);
                            }
                        }
                    }
                }
                (Some(TEXT), "bookmark" | "bookmark-start" | "bookmark-end" | "soft-page-break" | "reference-mark" | "reference-mark-start" | "reference-mark-end") => {}
                (Some(TEXT), "sequence" | "page-number" | "page-count" | "date" | "time" | "chapter" | "title" | "subject" | "author-name" | "bookmark-ref" | "reference-ref" | "sequence-ref" | "note-ref" | "user-defined" | "variable-get" | "text-input" | "placeholder" | "ruby" | "meta" | "meta-field" | "hidden-text") => {
                    // Champs : leur texte affiché.
                    self.inlines(c, marks, out, pieces);
                }
                _ => {}
            }
        }
    }

    fn push_text(&self, out: &mut Vec<Inline>, text: &str, marks: &[Mark]) {
        let mut m = marks.to_vec();
        for c in &self.open_comments {
            m.push(Mark::Comment { attrs: c.clone() });
        }
        if let Some(a) = &self.open_insertion {
            m.push(Mark::Insertion { attrs: a.clone() });
        }
        push_text(out, text, &m);
    }

    fn comment(&mut self, node: Node) -> CommentAttrs {
        self.comment_count += 1;
        let author = node
            .children()
            .find(|c| c.has_tag_name((DC, "creator")))
            .and_then(|c| c.text())
            .unwrap_or_default()
            .to_string();
        let date = node
            .children()
            .find(|c| c.has_tag_name((DC, "date")))
            .and_then(|c| c.text())
            .unwrap_or_default()
            .to_string();
        let mut lines = Vec::new();
        let mut replies = Vec::new();
        for p in node.children().filter(|c| c.has_tag_name((TEXT, "p"))) {
            let text = plain(p);
            // Réponse écrite par Text Machine : « — Auteur (date) : texte ».
            if let Some(rest) = text.strip_prefix(crate::REPLY_MARK) {
                if let Some((who, said)) = rest.split_once(" : ") {
                    let (who, when) = match who.rsplit_once(" (") {
                        Some((w, d)) if d.ends_with(')') => (w, d.trim_end_matches(')')),
                        _ => (who, ""),
                    };
                    replies.push(CommentReply {
                        author: who.to_string(),
                        date: when.to_string(),
                        text: said.to_string(),
                    });
                    continue;
                }
            }
            lines.push(text);
        }
        let id = node
            .attribute((OFFICE, "name"))
            .map(str::to_string)
            .unwrap_or_else(|| format!("c{}", self.comment_count));
        CommentAttrs {
            id,
            author,
            date,
            text: lines.join("\n").trim().to_string(),
            replies,
            resolved: node.attribute((LOEXT, "resolved")) == Some("true"),
        }
    }

    fn image(&self, frame: Node) -> Option<Block> {
        let img = frame.children().find(|c| c.has_tag_name((DRAW, "image")))?;
        let bytes = match img.attribute((XLINK, "href")) {
            Some(href) if !href.is_empty() => self.pictures.get(href)?.clone(),
            _ => {
                let data = img.children().find(|c| c.has_tag_name((OFFICE, "binary-data")))?;
                let text: String = data.text().unwrap_or_default().split_whitespace().collect();
                base64::engine::general_purpose::STANDARD.decode(text).ok()?
            }
        };
        let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            "image/png"
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF8") {
            "image/gif"
        } else if bytes.starts_with(b"RIFF") {
            "image/webp"
        } else {
            return None;
        };
        let px = |a: Option<&str>| a.and_then(length_cm).map(|cm| (cm * 96.0 / 2.54).round());
        let alt = frame
            .children()
            .find(|c| c.has_tag_name((SVG, "desc")) || c.has_tag_name((SVG, "title")))
            .and_then(|c| c.text())
            .map(str::to_string);
        Some(Block::Image {
            attrs: ImageAttrs {
                src: format!(
                    "data:{mime};base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&bytes)
                ),
                alt,
                title: None,
                width: px(frame.attribute((SVG, "width"))),
                height: px(frame.attribute((SVG, "height"))),
            },
        })
    }

    fn table(&mut self, node: Node) -> Block {
        // Largeur des colonnes (en cm), répétitions comprises.
        let mut widths: Vec<Option<(f64, bool)>> = Vec::new();
        let columns = |n: Node, widths: &mut Vec<Option<(f64, bool)>>| {
            let repeat: usize = n
                .attribute((TABLE, "number-columns-repeated"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let w = n
                .attribute((TABLE, "style-name"))
                .and_then(|s| self.styles.get(s))
                .and_then(|d| {
                    // Largeur exacte, ou relative (« 16385* ») : remise à
                    // l'échelle de la page plus bas.
                    match d.para.get("style:column-width").and_then(|v| length_cm(v)) {
                        Some(cm) => Some((cm, false)),
                        None => d
                            .para
                            .get("style:rel-column-width")
                            .and_then(|v| v.trim_end_matches('*').trim().parse::<f64>().ok())
                            .map(|r| (r, true)),
                    }
                });
            for _ in 0..repeat.min(1000) {
                widths.push(w);
            }
        };
        // Les lignes : dans le tableau, dans « en-tête », ou dans des groupes.
        let mut rows: Vec<(Node, bool)> = Vec::new();
        fn collect<'a, 'i>(n: Node<'a, 'i>, header: bool, rows: &mut Vec<(Node<'a, 'i>, bool)>, cols: &mut dyn FnMut(Node<'a, 'i>)) {
            for c in n.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "table-row" => rows.push((c, header)),
                    "table-header-rows" => collect(c, true, rows, cols),
                    "table-rows" | "table-row-group" => collect(c, header, rows, cols),
                    "table-column" => cols(c),
                    "table-columns" | "table-header-columns" | "table-column-group" => collect(c, header, rows, cols),
                    _ => {}
                }
            }
        }
        {
            let mut cols = |c: Node| columns(c, &mut widths);
            collect(node, false, &mut rows, &mut cols);
        }
        let relative = widths.iter().flatten().any(|(_, rel)| *rel);
        let known: Vec<f64> = widths.iter().flatten().map(|(w, _)| *w).collect();
        let total: f64 = known.iter().sum();
        let uneven = known.len() == widths.len()
            && !known.is_empty()
            && known.iter().any(|w| (w - known[0]).abs() > total * 0.003);
        // Largeurs relatives : réparties sur la largeur du texte. Exactes :
        // jamais plus larges que la page.
        let page = self.content_cm;
        let scale = if relative || total > page { page / total } else { 1.0 };
        let widths: Vec<Option<f64>> = widths.iter().map(|w| w.map(|(w, _)| w)).collect();

        let mut out_rows = Vec::new();
        for (r, (row, header)) in rows.iter().enumerate() {
            let _ = r;
            let mut cells = Vec::new();
            let mut col = 0usize;
            for cell in row.children().filter(|c| c.is_element()) {
                let repeat: usize = cell
                    .attribute((TABLE, "number-columns-repeated"))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1)
                    .min(100);
                if cell.has_tag_name((TABLE, "covered-table-cell")) {
                    col += repeat;
                    continue;
                }
                if !cell.has_tag_name((TABLE, "table-cell")) {
                    continue;
                }
                for _ in 0..repeat {
                    let colspan: u32 = cell
                        .attribute((TABLE, "number-columns-spanned"))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1)
                        .max(1);
                    let rowspan: u32 = cell
                        .attribute((TABLE, "number-rows-spanned"))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1)
                        .max(1);
                    let mut parts = Vec::new();
                    self.blocks(cell, &mut parts, &Ctx::default());
                    let mut content = group(parts);
                    if content.is_empty() {
                        content.push(Block::Paragraph {
                            attrs: BlockStyle::default(),
                            content: vec![],
                        });
                    }
                    let colwidth = uneven.then(|| {
                        (col..col + colspan as usize)
                            .map(|i| {
                                widths
                                    .get(i)
                                    .copied()
                                    .flatten()
                                    .map_or(100, |cm| ((cm * scale * 96.0 / 2.54).round() as u32).max(20))
                            })
                            .collect()
                    });
                    let attrs = CellAttrs {
                        colspan,
                        rowspan,
                        colwidth,
                        ..CellAttrs::default()
                    };
                    cells.push(if *header {
                        Block::TableHeader {
                            attrs,
                            content: content.into_iter().map(unbold).collect(),
                        }
                    } else {
                        Block::TableCell { attrs, content }
                    });
                    col += colspan as usize;
                }
            }
            out_rows.push(Block::TableRow { content: cells });
        }
        Block::Table { content: out_rows }
    }

    /// Numéro de la première page : LibreOffice le range dans le style du
    /// premier paragraphe.
    fn first_page_number(&self, body: Node) -> Option<u32> {
        // Le texte supprimé en suggestion est rangé avant le document.
        let first = body
            .children()
            .filter(|n| !n.has_tag_name((TEXT, "tracked-changes")))
            .flat_map(|n| n.descendants())
            .find(|n| n.has_tag_name((TEXT, "p")) || n.has_tag_name((TEXT, "h")))?;
        let number = self.style_prop(first.attribute((TEXT, "style-name"))?, true, "style:page-number")?;
        number.parse::<u32>().ok().map(|n| n.min(9999))
    }

    fn page_setup(&self, styles: Option<&Xml>) -> PageSetup {
        let mut page = PageSetup::default();
        let Some(doc) = styles else { return page };
        let master = doc
            .descendants()
            .filter(|n| n.has_tag_name((STYLE, "master-page")))
            .find(|n| n.attribute((STYLE, "name")) == Some("Standard"))
            .or_else(|| doc.descendants().find(|n| n.has_tag_name((STYLE, "master-page"))));
        let Some(master) = master else { return page };
        let layout_name = master.attribute((STYLE, "page-layout-name")).unwrap_or_default();
        let layout = doc
            .descendants()
            .filter(|n| n.has_tag_name((STYLE, "page-layout")))
            .find(|n| n.attribute((STYLE, "name")) == Some(layout_name));
        let mm = |v: Option<&str>| v.and_then(length_cm).map(|cm| (cm * 100.0).round() / 10.0);
        if let Some(props) = layout.and_then(|l| l.children().find(|c| c.has_tag_name((STYLE, "page-layout-properties")))) {
            if let (Some(w), Some(h)) = (mm(props.attribute((FO, "page-width"))), mm(props.attribute((FO, "page-height")))) {
                page.set_dimensions_mm(w, h);
            }
            let d = Margins::default();
            page.margins = Margins {
                top: mm(props.attribute((FO, "margin-top"))).unwrap_or(d.top),
                bottom: mm(props.attribute((FO, "margin-bottom"))).unwrap_or(d.bottom),
                left: mm(props.attribute((FO, "margin-left"))).unwrap_or(d.left),
                right: mm(props.attribute((FO, "margin-right"))).unwrap_or(d.right),
            };
            // L'en-tête et le pied de page prennent de la place dans les
            // marges : on la rend au texte.
            let hf = |tag: &str| {
                layout
                    .and_then(|l| l.children().find(|c| c.has_tag_name((STYLE, tag))))
                    .and_then(|h| h.children().find(|c| c.has_tag_name((STYLE, "header-footer-properties"))))
                    .map(|p| {
                        mm(p.attribute((FO, "min-height"))).unwrap_or(0.0)
                            + mm(p.attribute((FO, "margin-bottom"))).unwrap_or(0.0)
                            + mm(p.attribute((FO, "margin-top"))).unwrap_or(0.0)
                    })
            };
            if master.children().any(|c| c.has_tag_name((STYLE, "header"))) {
                page.margins.top = ((page.margins.top + hf("header-style").unwrap_or(0.0)) * 10.0).round() / 10.0;
            }
            if master.children().any(|c| c.has_tag_name((STYLE, "footer"))) {
                page.margins.bottom = ((page.margins.bottom + hf("footer-style").unwrap_or(0.0)) * 10.0).round() / 10.0;
            }
        }
        let text_of = |tag: &str| -> (String, bool) {
            let Some(part) = master.children().find(|c| c.has_tag_name((STYLE, tag))) else {
                return (String::new(), false);
            };
            let mut numbers = false;
            let mut lines = Vec::new();
            for p in part.children().filter(|c| c.is_element()) {
                if p.descendants().any(|d| d.has_tag_name((TEXT, "page-number"))) {
                    numbers = true;
                    // Ligne du numéro seul : pas recopiée.
                    let without: String = p
                        .descendants()
                        .filter(|d| d.is_text() && !d.ancestors().any(|a| a.has_tag_name((TEXT, "page-number"))))
                        .map(|d| d.text().unwrap_or_default())
                        .collect();
                    let without = without.trim().trim_end_matches(['-', '–', ':']).trim();
                    if !without.is_empty() && !matches!(without.to_lowercase().as_str(), "page" | "p.") {
                        lines.push(without.to_string());
                    }
                    continue;
                }
                let t = plain(p);
                if !t.trim().is_empty() {
                    lines.push(t.trim().to_string());
                }
            }
            (lines.join("\n"), numbers)
        };
        let (header, n1) = text_of("header");
        let (footer, n2) = text_of("footer");
        page.header = header;
        page.footer = footer;
        page.page_numbers = n1 || n2;
        page.different_first_page = doc
            .descendants()
            .any(|n| n.has_tag_name((STYLE, "master-page")) && n.attribute((STYLE, "next-style-name")) == Some(master.attribute((STYLE, "name")).unwrap_or("Standard")) && n.attribute((STYLE, "name")) != master.attribute((STYLE, "name")));
        page
    }

    /// Un style nommé du fichier en style de Text Machine.
    fn paragraph_style(&self, name: &str, base: &ParagraphStyle) -> ParagraphStyle {
        let mut st = base.clone();
        let p = |k: &str| self.style_prop(name, true, k);
        let t = |k: &str| self.style_prop(name, false, k);
        if let Some(font) = t("style:font-name").map(|n| self.font(&n)).or_else(|| t("fo:font-family")) {
            let (family, weight) = split_weight(font.trim_matches(['\'', '"']));
            if weight.is_some() || st.font_family.as_deref() != Some(family.as_str()) {
                st.font_weight = weight;
            }
            st.font_family = Some(family);
        }
        if let Some(size) = t("fo:font-size").and_then(|v| length_pt(&v)) {
            st.font_size = size;
        }
        if let Some(w) = t("fo:font-weight") {
            st.bold = w == "bold" || w.parse::<u16>().is_ok_and(|n| n >= 600);
        }
        if let Some(s) = t("fo:font-style") {
            st.italic = s == "italic" || s == "oblique";
        }
        if let Some(c) = t("fo:color").filter(|c| c.starts_with('#')) {
            st.color = (c != "#000000").then(|| c.to_lowercase());
        }
        if let Some(u) = t("style:text-underline-style") {
            st.underline = u != "none";
        }
        if let Some(u) = t("style:text-line-through-style") {
            st.strike = u != "none";
        }
        if let Some(bg) = t("fo:background-color").filter(|c| c.starts_with('#')) {
            st.highlight = Some(bg.to_lowercase());
        }
        if let Some(ls) = t("fo:letter-spacing").and_then(|v| length_pt(&v)).filter(|v| *v != 0.0) {
            st.letter_spacing = Some((ls * 100.0).round() / 100.0);
        }
        if t("fo:font-variant").as_deref() == Some("small-caps") {
            st.small_caps = true;
        }
        if let Some(tt) = t("fo:text-transform").filter(|v| v != "none") {
            st.text_transform = Some(tt);
        }
        match t("style:text-position").as_deref().map(|v| v.split_whitespace().next().unwrap_or("")) {
            Some("super") => st.vertical_align = Some("super".into()),
            Some("sub") => st.vertical_align = Some("sub".into()),
            _ => {}
        }
        if let Some(lh) = p("fo:line-height").and_then(|v| v.strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok())) {
            st.line_height = (lh / 100.0 * 100.0).round() / 100.0;
        }
        if let Some(v) = p("fo:margin-top").and_then(|v| length_pt(&v)) {
            st.space_before = (v * 10.0).round() / 10.0;
        }
        if let Some(v) = p("fo:margin-bottom").and_then(|v| length_pt(&v)) {
            st.space_after = (v * 10.0).round() / 10.0;
        }
        match p("fo:text-align").as_deref() {
            Some("center") => st.text_align = Some("center".into()),
            Some("end" | "right") => st.text_align = Some("right".into()),
            Some("justify") => st.text_align = Some("justify".into()),
            Some(_) => st.text_align = None,
            None => {}
        }
        let cm = |k: &str| p(k).and_then(|v| length_cm(&v)).filter(|v| *v != 0.0).map(|v| (v * 100.0).round() / 100.0);
        if let Some(v) = cm("fo:margin-left") {
            st.indent_left = Some(v);
        }
        if let Some(v) = cm("fo:margin-right") {
            st.indent_right = Some(v);
        }
        if let Some(v) = cm("fo:text-indent") {
            st.first_line_indent = Some(v);
        }
        st
    }

    fn style_sheet(&self) -> StyleSheet {
        let mut sheet = StyleSheet::default();
        // Le texte normal : le style « Standard » (ou les réglages par défaut).
        let mut normal = sheet.normal.clone();
        normal.font_family = None;
        let normal_name = if self.styles.contains_key("Standard") { "Standard" } else { "\u{0}default" };
        sheet.normal = self.paragraph_style(normal_name, &normal);
        let by_display = |display: &str| {
            self.styles
                .iter()
                .find(|(n, d)| !d.automatic && d.family == "paragraph" && (d.display.as_deref() == Some(display) || unescape_name(n) == display))
                .map(|(n, _)| n.clone())
        };
        let normal_family = sheet.normal.font_family.clone();
        let apply = |slot: &mut ParagraphStyle, display: &str| {
            if let Some(name) = by_display(display) {
                // On ne garde que ce que le style change vraiment par rapport
                // au style de Text Machine.
                *slot = self.paragraph_style(&name, slot);
                // La police du texte normal : pas recopiée dans chaque style.
                if slot.font_family == normal_family {
                    slot.font_family = None;
                }
            }
        };
        apply(&mut sheet.title, "Title");
        for level in 1..=5u8 {
            let mut st = sheet.heading(level + 1).clone();
            apply(&mut st, &format!("Heading {level}"));
            *sheet.heading_mut(level + 1) = st;
        }
        apply(&mut sheet.quote, "Quotations");
        if sheet.quote.indent_left == Some(1.0) {
            sheet.quote.indent_left = None;
        }
        apply(&mut sheet.code, "Preformatted Text");

        // Styles personnalisés de Text Machine, puis ceux d'autres logiciels.
        let mut names: Vec<&String> = self.styles.keys().collect();
        names.sort();
        for name in names {
            let def = &self.styles[name];
            if def.automatic {
                continue;
            }
            let display = def.display.clone().unwrap_or_else(|| unescape_name(name));
            // Styles propres à l'export (titres d'onglet, post-it) : pas des styles à soi.
            if display.starts_with(crate::TAB_STYLE) || display == crate::POSTIT_STYLE {
                continue;
            }
            let (id, kind) = if let Some(id) = name.strip_prefix(crate::CUSTOM_PREFIX) {
                (id.to_string(), StyleKind::Paragraph)
            } else if let Some(id) = name.strip_prefix(crate::CHAR_PREFIX) {
                (id.to_string(), StyleKind::Character)
            } else if self.used_custom.contains(name) {
                (foreign_id(&display), StyleKind::Paragraph)
            } else if (name == "Subtitle" || name == "Caption") && def.family == "paragraph" {
                // Sous-titre et Légende : ceux de Text Machine, réglés par le fichier.
                (if name == "Subtitle" { "sous-titre" } else { "legende" }.to_string(), StyleKind::Paragraph)
            } else {
                continue;
            };
            let style = self.paragraph_style(name, &sheet.normal);
            sheet.custom.push(CustomStyle {
                id,
                name: if name == "Subtitle" && display == "Subtitle" {
                    "Sous-titre".into()
                } else if name == "Caption" && display == "Caption" {
                    "Légende".into()
                } else {
                    display
                },
                kind,
                style,
            });
        }
        sheet
    }
}

/// Un morceau de paragraphe : du texte, ou une image (qui devient un bloc).
enum Piece {
    Text(Vec<Inline>),
    Block(Block),
}

/// Regroupe citations, lignes de code et cases à cocher qui se suivent.
fn group(items: Vec<Item>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut iter = items.into_iter().peekable();
    while let Some(item) = iter.next() {
        match item {
            Item::Block(b) => out.push(b),
            Item::Quote(b) => {
                let mut content = vec![b];
                while let Some(Item::Quote(_)) = iter.peek() {
                    if let Some(Item::Quote(b)) = iter.next() {
                        content.push(b);
                    }
                }
                out.push(Block::Blockquote { content });
            }
            Item::Code(line) => {
                let mut lines = vec![line];
                while let Some(Item::Code(_)) = iter.peek() {
                    if let Some(Item::Code(l)) = iter.next() {
                        lines.push(l);
                    }
                }
                // L'éditeur garde le code en texte, avec des retours à la ligne.
                let text = lines.join("\n");
                out.push(Block::CodeBlock {
                    attrs: Default::default(),
                    content: if text.is_empty() { vec![] } else { vec![Inline::text(text)] },
                });
            }
            Item::Task { checked, para } => {
                let mut items = vec![task_item(checked, para)];
                while let Some(Item::Task { .. }) = iter.peek() {
                    if let Some(Item::Task { checked, para }) = iter.next() {
                        items.push(task_item(checked, para));
                    }
                }
                out.push(Block::TaskList { content: items });
            }
        }
    }
    out
}

fn task_item(checked: bool, para: Block) -> Block {
    Block::TaskItem {
        attrs: TaskItemAttrs { checked },
        content: vec![para],
    }
}

/// « ☐ » ou « ☑ » en tête du texte : une case à cocher.
fn take_checkbox(content: &mut Vec<Inline>) -> Option<bool> {
    let Some(Inline::Text { text, .. }) = content.first_mut() else { return None };
    let checked = if let Some(rest) = text.strip_prefix("☑ ").or_else(|| text.strip_prefix("☒ ")) {
        *text = rest.to_string();
        true
    } else {
        let rest = text.strip_prefix("☐ ")?;
        *text = rest.to_string();
        false
    };
    if text.is_empty() {
        content.remove(0);
    }
    Some(checked)
}

/// Le gras d'une cellule d'en-tête vient de son style : retiré du texte.
fn unbold(block: Block) -> Block {
    match block {
        Block::Paragraph { attrs, content } => Block::Paragraph {
            attrs,
            content: content
                .into_iter()
                .map(|i| match i {
                    Inline::Text { text, marks } => Inline::Text {
                        text,
                        marks: marks.into_iter().filter(|m| !matches!(m, Mark::Bold)).collect(),
                    },
                    other => other,
                })
                .collect(),
        },
        other => other,
    }
}

/// Ajoute des marques sans doublon (la plus intérieure gagne).
fn merge_marks(into: &mut Vec<Mark>, more: Vec<Mark>) {
    for m in more {
        match &m {
            Mark::TextStyle { attrs } => {
                if let Some(Mark::TextStyle { attrs: old }) = into.iter_mut().find(|x| matches!(x, Mark::TextStyle { .. })) {
                    if attrs.font_family.is_some() {
                        old.font_family = attrs.font_family.clone();
                        old.font_weight = attrs.font_weight.clone();
                    }
                    if attrs.font_size.is_some() {
                        old.font_size = attrs.font_size.clone();
                    }
                    if attrs.color.is_some() {
                        old.color = attrs.color.clone();
                    }
                    continue;
                }
            }
            Mark::Highlight { .. } => into.retain(|x| !matches!(x, Mark::Highlight { .. })),
            _ => {
                if into.contains(&m) {
                    continue;
                }
            }
        }
        into.push(m);
    }
}

/// Ajoute du texte, collé au morceau d'avant s'il a les mêmes marques.
fn push_text(out: &mut Vec<Inline>, text: &str, marks: &[Mark]) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text { text: prev, marks: pm }) = out.last_mut() {
        if pm.as_slice() == marks {
            prev.push_str(text);
            return;
        }
    }
    out.push(Inline::Text {
        text: text.to_string(),
        marks: marks.to_vec(),
    });
}

/// Dans le texte OpenDocument, les espaces et retours à la ligne du fichier
/// comptent comme une seule espace (les vraies espaces sont `<text:s/>`).
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\n' | '\r' | '\t') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// Le texte d'un élément (espaces, tabulations et retours compris).
fn plain(node: Node) -> String {
    let mut out = String::new();
    fn walk(n: Node, out: &mut String) {
        for c in n.children() {
            if c.is_text() {
                out.push_str(&collapse(c.text().unwrap_or_default()));
            } else if c.is_element() {
                match c.tag_name().name() {
                    "s" => {
                        let k: usize = c.attribute((TEXT, "c")).and_then(|v| v.parse().ok()).unwrap_or(1);
                        out.push_str(&" ".repeat(k));
                    }
                    "tab" => out.push('\t'),
                    "line-break" => out.push('\n'),
                    "note" | "annotation" | "change" | "tracked-changes" => {}
                    _ => walk(c, out),
                }
            }
        }
    }
    walk(node, &mut out);
    out
}

/// « Heading_20_1 » → « Heading 1 ».
fn unescape_name(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(i) = rest.find('_') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('_') {
            if let Ok(code) = u32::from_str_radix(&after[..j], 16) {
                if let Some(c) = char::from_u32(code).filter(|_| j > 0 && j <= 6) {
                    out.push(c);
                    rest = &after[j + 1..];
                    continue;
                }
            }
        }
        out.push('_');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Une longueur (« 2cm », « 20mm », « 1in », « 12pt ») en centimètres.
pub(crate) fn length_cm(v: &str) -> Option<f64> {
    let v = v.trim();
    let (n, unit) = v.split_at(v.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(v.len()));
    let n: f64 = n.trim().parse().ok()?;
    Some(match unit {
        "cm" => n,
        "mm" => n / 10.0,
        "in" | "inch" => n * 2.54,
        "pt" => n * 2.54 / 72.0,
        "pc" => n * 12.0 * 2.54 / 72.0,
        "px" => n * 2.54 / 96.0,
        "" => n,
        _ => return None,
    })
}

/// Une longueur en points.
fn length_pt(v: &str) -> Option<f64> {
    if v.trim().ends_with('%') {
        return None;
    }
    length_cm(v).map(|cm| (cm * 72.0 / 2.54 * 100.0).round() / 100.0)
}

fn format_number(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// « Lexend Light » → (« Lexend », 300).
fn split_weight(font: &str) -> (String, Option<u16>) {
    for (weight, suffix) in crate::WEIGHT_NAMES {
        if let Some(family) = font.strip_suffix(suffix).and_then(|f| f.strip_suffix(' ')) {
            if !family.trim().is_empty() {
                return (family.to_string(), Some(weight));
            }
        }
    }
    (font.to_string(), None)
}

/// Identifiant Text Machine d'un style venu d'un autre logiciel.
fn foreign_id(display: &str) -> String {
    let clean: String = display
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    format!("o-{clean}")
}

enum Foreign {
    Normal,
    Quote,
    Builtin(&'static str),
    Custom,
}

/// Ce que devient un style de paragraphe d'un autre logiciel, d'après son nom.
fn foreign_style(display: &str) -> Foreign {
    let name = display.trim().to_lowercase();
    match name.as_str() {
        "" => Foreign::Normal,
        "quotations" | "quote" | "intense quote" | "block quotation" | "citation" | "citations" => Foreign::Quote,
        "subtitle" | "sous-titre" => Foreign::Builtin("sous-titre"),
        "caption" | "légende" | "legende" | "illustration" | "figure" | "drawing" => Foreign::Builtin("legende"),
        "standard" | "default paragraph style" | "default style" | "default" | "text body" | "body text"
        | "corps de texte" | "first line indent" | "hanging indent" | "list" | "list contents" | "list heading"
        | "table contents" | "table heading" | "header" | "footer" | "header and footer" | "footnote"
        | "endnote" | "index" | "heading" | "text" | "normal" | "frame contents" | "contents heading"
        | "horizontal line" | "marginalia" | "signature" | "salutation" | "addressee" | "sender" => Foreign::Normal,
        n if n.starts_with("contents ") || n.starts_with("list ") || n.starts_with("numbering ") || n.starts_with("index ") || n.starts_with("heading") => Foreign::Normal,
        _ => Foreign::Custom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longueurs() {
        assert_eq!(length_cm("2cm"), Some(2.0));
        assert_eq!(length_cm("25.4mm"), Some(2.54));
        assert_eq!(length_cm("1in"), Some(2.54));
        assert_eq!(length_pt("12pt"), Some(12.0));
        assert_eq!(length_pt("130%"), None);
        assert_eq!(unescape_name("Heading_20_1"), "Heading 1");
        assert_eq!(unescape_name("L_e9_gende"), "Légende");
        assert_eq!(unescape_name("TM_dialogue"), "TM_dialogue");
    }
}
