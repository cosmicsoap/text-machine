//! Lecture des fichiers Word (`.docx`).
//!
//! `docx-rs` lit le fichier ; on parcourt ensuite sa représentation JSON
//! (plus stable que ses structures internes) pour reconstruire le modèle.
//! Ce qui n'a pas d'équivalent dans Text Machine (zones de texte, notes,
//! commentaires…) est ignoré, mais leur texte est gardé quand c'est possible.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use base64::Engine;
use serde_json::Value;
use tm_model::{
    Block, BlockStyle, CellAttrs, ChangeAttrs, CharStyleAttrs, CommentAttrs, CommentReply,
    CustomStyle, Document, FootnoteAttrs, HeadingAttrs, HighlightAttrs, ImageAttrs, Inline,
    LinkAttrs, Margins, Mark, OrderedListAttrs, PageSetup, PageSize, ParagraphStyle, StyleKind,
    StyleSheet, TabTitleAttrs, TaskItemAttrs, TextStyleAttrs, MAX_TAB_LEVEL,
};

use crate::DocxError;

const TWIPS_PER_MM: f64 = 1440.0 / 25.4;
const EMU_PER_PX: f64 = 9525.0;

/// Ce qu'on lit dans un fichier Word.
pub type Imported = (Document, PageSetup, StyleSheet);

/// Lit un fichier `.docx` : le document (avec ses titres d'onglet), sa mise
/// en page et ses styles de paragraphe.
pub fn import(bytes: &[u8]) -> Result<Imported, DocxError> {
    // Un fichier abîmé peut faire tourner `docx-rs` sans fin : on vérifie
    // d'abord que chaque partie XML du fichier se lit.
    verifier(bytes)?;
    let (mut bytes, notes) =
        crate::notes::extract_notes(bytes).unwrap_or_else(|_| (bytes.to_vec(), HashMap::new()));
    // Lignes d'en-tête des tableaux et commentaires sans plage : lus dans le
    // texte du fichier (voir prepare.rs).
    let mut header_rows = Vec::new();
    if let Ok(mut parts) = crate::notes::read_parts(&bytes) {
        if let Some((_, xml)) = parts.iter_mut().find(|(n, _)| n == "word/document.xml") {
            let text = String::from_utf8_lossy(xml).into_owned();
            header_rows = crate::prepare::header_rows(&text);
            if let Some(fixed) = crate::prepare::anchor_point_comments(&text) {
                *xml = fixed.into_bytes();
                bytes = crate::notes::write_parts(&parts)?;
            }
        }
    }
    // `docx-rs` s'arrête net (panique) sur certains fichiers abîmés : on
    // rattrape l'arrêt et on le rend comme une erreur ordinaire.
    let docx = std::panic::catch_unwind(|| docx_rs::read_docx(&bytes))
        .map_err(|_| DocxError::Abime("contenu inattendu".into()))?
        .map_err(|e| DocxError::Docx(e.to_string()))?;
    let json: Value =
        serde_json::from_str(&docx.json()).map_err(|e| DocxError::Docx(e.to_string()))?;
    let mut reader = Reader::new(&json);
    reader.notes = notes;
    reader.header_rows = header_rows;
    let page = reader.page_setup(&json["document"]["sectionProperty"]);
    let (width, _) = page_size_mm(&page);
    reader.content_width_px = (width - page.margins.left - page.margins.right) * 96.0 / 25.4;
    let mut out = Vec::new();
    reader.blocks(&json["document"]["children"], &mut out);
    let content = tm_model::postits::group_postits(group_lists(out));
    let mut styles = read_styles(&json["styles"], &reader.headings, &reader.theme);
    // Styles de paragraphe du fichier (ni titres, ni texte normal…) utilisés
    // dans le texte : ils deviennent des styles personnalisés.
    for style in json["styles"]["styles"].as_array().into_iter().flatten() {
        let id = style["styleId"].as_str().unwrap_or_default();
        if !reader.used_styles.borrow().contains(id) {
            continue;
        }
        // Il part du texte normal du fichier (sur lequel il est presque toujours basé).
        let mut st = styles.normal.clone();
        apply_word_style(&reader.theme, &mut st, &style["runProperty"], &style["paragraphProperty"]);
        styles.custom.push(CustomStyle {
            id: foreign_style_id(id),
            name: style["name"].as_str().unwrap_or(id).to_string(),
            kind: StyleKind::Paragraph,
            style: st,
        });
    }
    Ok((Document::new(content), page, styles))
}

/// Polices du thème Word : Word écrit souvent « police du thème » au lieu
/// d'un nom (`asciiTheme="minorHAnsi"`), le vrai nom étant dans le thème
/// (Calibri, Aptos…). Sans ça, le texte prenait la police par défaut.
#[derive(Default)]
struct ThemeFonts {
    /// Police des titres (« major »).
    major: Option<String>,
    /// Police du texte (« minor »).
    minor: Option<String>,
}

impl ThemeFonts {
    fn read(json: &Value) -> Self {
        let scheme = &json["themes"][0]["fontSchema"];
        let latin = |group: &str| {
            scheme[group]["latin"]
                .as_str()
                .map(str::trim)
                .filter(|f| !f.is_empty())
                .map(str::to_string)
        };
        Self {
            major: latin("majorFont"),
            minor: latin("minorFont"),
        }
    }

    /// La police d'un `w:rFonts` lu par docx-rs : son nom, ou celle du thème.
    fn font(&self, fonts: &Value) -> Option<String> {
        let named = fonts["ascii"].as_str().or(fonts["hiAnsi"].as_str());
        if let Some(name) = named.map(str::trim).filter(|f| !f.is_empty()) {
            return Some(name.to_string());
        }
        let theme = fonts["asciiTheme"]
            .as_str()
            .or(fonts["hiAnsiTheme"].as_str())?;
        if theme.starts_with("major") {
            self.major.clone()
        } else if theme.starts_with("minor") {
            self.minor.clone()
        } else {
            None
        }
    }
}

/// Les styles « Normal », « Title » et « heading 1 à 3 » du fichier,
/// convertis en feuille de styles. Ce que le fichier ne précise pas garde
/// la valeur par défaut de Text Machine, sauf la police du texte normal :
/// sans police dans le fichier, elle reste vide, et l'éditeur met celle des
/// styles par défaut choisis par l'utilisateur.
fn read_styles(styles: &Value, headings: &HashMap<String, u8>, theme: &ThemeFonts) -> StyleSheet {
    let mut sheet = StyleSheet::default();
    sheet.normal.font_family = None;
    let defaults = &styles["docDefaults"];
    apply_word_style(
        theme,
        &mut sheet.normal,
        &defaults["runPropertyDefault"]["runProperty"],
        &defaults["paragraphPropertyDefault"]["paragraphProperty"],
    );
    let mut seen = [false; 7];
    for style in styles["styles"].as_array().into_iter().flatten() {
        let id = style["styleId"].as_str().unwrap_or_default();
        let (run, para) = (&style["runProperty"], &style["paragraphProperty"]);
        let custom = id
            .strip_prefix(crate::CUSTOM_PARA_PREFIX)
            .map(|rest| (rest, StyleKind::Paragraph))
            .or_else(|| {
                id.strip_prefix(crate::CUSTOM_CHAR_PREFIX)
                    .map(|rest| (rest, StyleKind::Character))
            });
        if let Some((custom_id, kind)) = custom.filter(|(rest, _)| !rest.is_empty()) {
            let mut st = ParagraphStyle::default();
            apply_word_style(theme, &mut st, run, para);
            let name = style["name"].as_str().unwrap_or(custom_id).to_string();
            sheet.custom.push(CustomStyle {
                id: custom_id.to_string(),
                name,
                kind,
                style: st,
            });
        } else if id == "Normal" {
            apply_word_style(theme, &mut sheet.normal, run, para);
        } else if id == "Quote" {
            apply_word_style(theme, &mut sheet.quote, run, para);
        } else if id == "TMCode" {
            apply_word_style(theme, &mut sheet.code, run, para);
        } else if let Some(&level) = headings.get(id) {
            // Plusieurs styles peuvent donner le même niveau : le premier gagne.
            if !std::mem::replace(&mut seen[level as usize], true) {
                apply_word_style(theme, sheet.heading_mut(level), run, para);
            }
        }
    }
    sheet
}

/// « Lexend Light » → (« Lexend », 300) : Word nomme ainsi les graisses.
pub(crate) fn split_weight(font: &str) -> (String, Option<u16>) {
    for (weight, suffix) in crate::WEIGHT_NAMES {
        if let Some(family) = font.strip_suffix(suffix).and_then(|f| f.strip_suffix(' ')) {
            if !family.trim().is_empty() {
                return (family.to_string(), Some(weight));
            }
        }
    }
    (font.to_string(), None)
}

fn apply_word_style(theme: &ThemeFonts, style: &mut ParagraphStyle, run: &Value, para: &Value) {
    if let Some(font) = theme.font(&run["fonts"]) {
        // La graisse est dans le nom (« Lexend Light »). Une autre police
        // sans graisse dans son nom : graisse normale.
        let (family, weight) = split_weight(&font);
        if weight.is_some() || style.font_family.as_deref() != Some(family.as_str()) {
            style.font_weight = weight;
        }
        style.font_family = Some(family);
    }
    if let Some(sz) = run["sz"].as_u64() {
        style.font_size = sz as f64 / 2.0;
    }
    if let Some(b) = run["bold"].as_bool() {
        style.bold = b;
    }
    if run["underline"].as_str().is_some_and(|u| u != "none") {
        style.underline = true;
    }
    if run["strike"].as_bool() == Some(true) {
        style.strike = true;
    }
    if let Some(fill) = run["shading"]["fill"].as_str().and_then(css_color) {
        style.highlight = Some(fill);
    }
    if let Some(cs) = run["characterSpacing"].as_f64().filter(|v| *v != 0.0) {
        style.letter_spacing = Some((cs / 20.0 * 100.0).round() / 100.0);
    }
    if run["caps"].as_bool() == Some(true) {
        style.text_transform = Some("uppercase".into());
    }
    match run["vertAlign"].as_str() {
        Some("superscript") => style.vertical_align = Some("super".into()),
        Some("subscript") => style.vertical_align = Some("sub".into()),
        _ => {}
    }
    match para["alignment"].as_str() {
        Some("center") => style.text_align = Some("center".into()),
        Some("right" | "end") => style.text_align = Some("right".into()),
        Some("both" | "distribute") => style.text_align = Some("justify".into()),
        _ => {}
    }
    let cm = |v: &Value| {
        v.as_f64()
            .filter(|v| *v != 0.0)
            .map(|tw| (tw / 567.0 * 100.0).round() / 100.0)
    };
    let ind = &para["indent"];
    if let Some(v) = cm(&ind["start"]) {
        style.indent_left = Some(v);
    }
    if let Some(v) = cm(&ind["end"]) {
        style.indent_right = Some(v);
    }
    match ind["specialIndent"]["type"].as_str() {
        Some("firstLine") => style.first_line_indent = cm(&ind["specialIndent"]["val"]),
        Some("hanging") => style.first_line_indent = cm(&ind["specialIndent"]["val"]).map(|v| -v),
        _ => {}
    }
    if let Some(i) = run["italic"].as_bool() {
        style.italic = i;
    }
    if let Some(c) = run["color"]
        .as_str()
        .filter(|c| c.len() == 6 && *c != "000000")
    {
        style.color = Some(format!("#{}", c.to_lowercase()));
    }
    let ls = &para["lineSpacing"];
    if ls["lineRule"].as_str().unwrap_or("auto") == "auto" {
        if let Some(line) = ls["line"].as_f64().filter(|l| *l > 0.0) {
            style.line_height = (line / 240.0 * 100.0).round() / 100.0;
        }
    }
    if let Some(before) = ls["before"].as_f64() {
        style.space_before = before / 20.0;
    }
    if let Some(after) = ls["after"].as_f64() {
        style.space_after = after / 20.0;
    }
}

/// Largeur et hauteur de la page, en millimètres.
fn page_size_mm(page: &PageSetup) -> (f64, f64) {
    let (w, h) = match page.size {
        PageSize::Letter => (215.9, 279.4),
        _ => (210.0, 297.0),
    };
    if page.landscape {
        (h, w)
    } else {
        (w, h)
    }
}

/// Identifiant Text Machine d'un style venu d'un autre logiciel.
fn foreign_style_id(word_id: &str) -> String {
    let clean: String = word_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    format!("w-{clean}")
}

/// Ce que devient un style de paragraphe d'un autre logiciel (Word,
/// LibreOffice, Google Docs) d'après son nom.
enum ForeignStyle {
    /// Texte normal (pas de style à part).
    Normal,
    /// Citation : un bloc de citation.
    Quote,
    /// Un style déjà dans Text Machine (« sous-titre », « legende »).
    Builtin(&'static str),
    /// Un style à lui : style personnalisé.
    Custom,
}

fn foreign_style(name: &str) -> ForeignStyle {
    let name = name.trim().to_lowercase();
    match name.as_str() {
        "quote" | "intense quote" | "quotations" | "block quotation" | "block text" | "citation" => {
            ForeignStyle::Quote
        }
        "subtitle" | "sous-titre" => ForeignStyle::Builtin("sous-titre"),
        "caption" | "légende" | "legende" => ForeignStyle::Builtin("legende"),
        "normal" | "standard" | "default" | "default style" | "body text" | "text body"
        | "corps de texte" | "list paragraph" | "paragraphe de liste" | "header" | "footer"
        | "header and footer" | "footnote text" | "endnote text" | "table contents"
        | "table heading" | "index" | "list" | "heading" | "no spacing" | "sans interligne"
        | "frame contents" | "comment text" | "balloon text" | "normal (web)" | "contents heading"
        | "toc heading" | "first paragraph" | "compact" => ForeignStyle::Normal,
        n if n.starts_with("toc ") || n.starts_with("contents ") || n.starts_with("list ") => {
            ForeignStyle::Normal
        }
        _ => ForeignStyle::Custom,
    }
}

/// Lit un fichier `.docx` sur le disque.
/// Le fichier est-il un vrai .docx, aux parties XML bien formées ?
/// (`docx-rs` peut boucler sans fin sur un XML coupé en plein milieu.)
pub(crate) fn verifier(bytes: &[u8]) -> Result<(), DocxError> {
    let parts = crate::notes::read_parts(bytes)
        .map_err(|_| DocxError::Abime("ce n'est pas un fichier Word lisible".into()))?;
    if !parts.iter().any(|(name, _)| name == "word/document.xml") {
        return Err(DocxError::Abime("le texte du document est introuvable".into()));
    }
    for (name, data) in &parts {
        if !(name.ends_with(".xml") || name.ends_with(".rels")) {
            continue;
        }
        // UTF-16 (rare, avec sa marque au début) : on laisse `docx-rs` décider.
        if data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]) {
            continue;
        }
        let text = std::str::from_utf8(data)
            .map_err(|_| DocxError::Abime(format!("partie {name} : texte coupé")))?;
        let text = text.trim_start_matches('\u{feff}');
        if let Err(e) = roxmltree::Document::parse(text) {
            return Err(DocxError::Abime(format!("partie {name} : {e}")));
        }
    }
    Ok(())
}

pub fn open(path: impl AsRef<std::path::Path>) -> Result<Imported, DocxError> {
    import(&std::fs::read(path)?)
}

struct Reader {
    /// Identifiant de style → niveau de titre (1 = « Titre »).
    headings: HashMap<String, u8>,
    /// Identifiant de style → niveau d'onglet (styles « TMTab1 »…).
    tab_styles: HashMap<String, u8>,
    /// Numérotation → (identifiant de liste, format par niveau).
    numberings: HashMap<u64, Vec<String>>,
    images: HashMap<String, String>,
    links: HashMap<String, String>,
    default_size: Option<u64>,
    default_font: Option<String>,
    theme: ThemeFonts,
    /// Texte des notes de bas de page, par identifiant Word.
    notes: HashMap<String, String>,
    note_count: Cell<usize>,
    /// Discussions du fichier (commentaire et réponses), par numéro Word
    /// du premier commentaire ; une réponse renvoie à son commentaire.
    comments: HashMap<u64, CommentAttrs>,
    reply_of: HashMap<u64, u64>,
    /// Discussions dont la plage est ouverte à l'endroit lu.
    open_comments: RefCell<Vec<CommentAttrs>>,
    /// Lignes d'en-tête de chaque tableau (voir prepare.rs), et numéro du
    /// prochain tableau lu.
    header_rows: crate::prepare::HeaderRows,
    tables_read: Cell<usize>,
    /// Largeur du texte entre les marges, en pixels.
    content_width_px: f64,
    /// Style Word → nom, pour les paragraphes.
    style_names: HashMap<String, String>,
    /// Styles d'autres logiciels utilisés : ils deviennent des styles personnalisés.
    used_styles: RefCell<std::collections::BTreeSet<String>>,
}

/// Un bloc lu, avant de regrouper les éléments de liste.
enum Item {
    Block(Block),
    ListPara {
        num: u64,
        level: usize,
        ordered: bool,
        para: Block,
    },
    Task {
        checked: bool,
        para: Block,
    },
    /// Paragraphe de citation (trait à gauche).
    Quote(Block),
}

impl Reader {
    fn new(json: &Value) -> Self {
        let mut headings = HashMap::new();
        let mut tab_styles = HashMap::new();
        let mut style_names = HashMap::new();
        for style in json["styles"]["styles"].as_array().into_iter().flatten() {
            let id = style["styleId"].as_str().unwrap_or_default().to_string();
            if style["styleType"].as_str() == Some("paragraph") {
                style_names.insert(id.clone(), style["name"].as_str().unwrap_or(&id).to_string());
            }
            if let Some(level) = id
                .strip_prefix(crate::TAB_STYLE_PREFIX)
                .and_then(|n| n.parse::<u8>().ok())
            {
                tab_styles.insert(id, level.clamp(1, MAX_TAB_LEVEL));
                continue;
            }
            let name = style["name"].as_str().unwrap_or_default().to_lowercase();
            let level = if name == "title" || id == "Title" {
                Some(1)
            } else {
                name.strip_prefix("heading ")
                    .and_then(|n| n.trim().parse::<u8>().ok())
                    .map(|n| (n + 1).min(6))
            };
            if let Some(level) = level {
                headings.insert(id, level);
            }
        }

        let mut abstracts: HashMap<u64, Vec<String>> = HashMap::new();
        let numbering = &json["numberings"];
        for a in numbering["abstractNums"].as_array().into_iter().flatten() {
            let formats = a["levels"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| l["format"].as_str().unwrap_or("bullet").to_string())
                .collect();
            // En cas de doublon, la dernière définition gagne (comme Word).
            abstracts.insert(a["id"].as_u64().unwrap_or(0), formats);
        }
        let mut numberings = HashMap::new();
        for n in numbering["numberings"].as_array().into_iter().flatten() {
            let abs = n["abstractNumId"].as_u64().unwrap_or(0);
            if let Some(formats) = abstracts.get(&abs) {
                numberings.insert(n["id"].as_u64().unwrap_or(0), formats.clone());
            }
        }

        let mut images = HashMap::new();
        for img in json["images"].as_array().into_iter().flatten() {
            if let (Some(id), Some(data)) = (img[0].as_str(), img[2].as_str()) {
                images.insert(id.to_string(), data.to_string());
            }
        }
        let mut links = HashMap::new();
        for link in json["hyperlinks"].as_array().into_iter().flatten() {
            if let (Some(id), Some(url)) = (link[0].as_str(), link[1].as_str()) {
                links.insert(id.to_string(), url.to_string());
            }
        }

        let defaults = &json["styles"]["docDefaults"]["runPropertyDefault"]["runProperty"];
        let theme = ThemeFonts::read(json);
        Self {
            headings,
            tab_styles,
            numberings,
            images,
            links,
            default_size: defaults["sz"].as_u64(),
            default_font: theme.font(&defaults["fonts"]),
            theme,
            notes: HashMap::new(),
            note_count: Cell::new(0),
            comments: HashMap::new(),
            reply_of: HashMap::new(),
            open_comments: RefCell::new(Vec::new()),
            header_rows: Vec::new(),
            tables_read: Cell::new(0),
            content_width_px: 624.0,
            style_names,
            used_styles: RefCell::new(Default::default()),
        }
        .with_comments(json)
    }

    /// Lit les commentaires Word : chaque commentaire sans parent ouvre une
    /// discussion, les autres en sont les réponses (dans l'ordre du fichier).
    fn with_comments(mut self, json: &Value) -> Self {
        let mut done: HashMap<String, bool> = HashMap::new();
        for ex in json["commentsExtended"]["children"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(id) = ex["paragraphId"].as_str() {
                done.insert(id.to_string(), ex["done"].as_bool().unwrap_or(false));
            }
        }
        let list = json["comments"]["comments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let paragraphs = |c: &Value| -> Vec<Value> {
            c["children"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["type"] == "paragraph")
                .map(|p| p["data"].clone())
                .collect()
        };
        let text_of = |c: &Value| -> String {
            paragraphs(c)
                .iter()
                .map(plain_text_of)
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string()
        };
        for c in &list {
            if !c["parentCommentId"].is_null() {
                continue;
            }
            let Some(id) = c["id"].as_u64() else { continue };
            let resolved = paragraphs(c).iter().any(|p| {
                p["id"]
                    .as_str()
                    .and_then(|i| done.get(i))
                    .copied()
                    .unwrap_or(false)
            });
            self.comments.insert(
                id,
                CommentAttrs {
                    id: format!("c{id}"),
                    author: c["author"].as_str().unwrap_or_default().to_string(),
                    date: c["date"].as_str().unwrap_or_default().to_string(),
                    text: text_of(c),
                    replies: Vec::new(),
                    resolved,
                },
            );
        }
        for c in &list {
            let (Some(id), Some(mut parent)) = (c["id"].as_u64(), c["parentCommentId"].as_u64())
            else {
                continue;
            };
            // Réponse à une réponse : rattachée à la discussion.
            while let Some(&p) = self.reply_of.get(&parent) {
                parent = p;
            }
            if let Some(thread) = self.comments.get_mut(&parent) {
                thread.replies.push(CommentReply {
                    author: c["author"].as_str().unwrap_or_default().to_string(),
                    date: c["date"].as_str().unwrap_or_default().to_string(),
                    text: text_of(c),
                });
                self.reply_of.insert(id, parent);
            }
        }
        self
    }

    /// Du texte d'un morceau, avec les appels de note (repères posés par
    /// [`crate::notes::extract_notes`]).
    fn text(&self, inlines: &mut Vec<Inline>, text: &str, marks: &[Mark]) {
        use crate::notes::{REF_END, REF_START};
        let mut rest = text;
        while let Some(i) = rest.find(REF_START) {
            push_text(inlines, &rest[..i], marks);
            let after = &rest[i + REF_START.len_utf8()..];
            let Some(j) = after.find(REF_END) else {
                rest = after;
                continue;
            };
            let n = self.note_count.get() + 1;
            self.note_count.set(n);
            inlines.push(Inline::Footnote {
                attrs: FootnoteAttrs {
                    id: format!("n{n}"),
                    content: self.notes.get(&after[..j]).cloned().unwrap_or_default(),
                },
            });
            rest = &after[j + REF_END.len_utf8()..];
        }
        push_text(inlines, rest, marks);
    }

    fn blocks(&self, children: &Value, out: &mut Vec<Item>) {
        for child in children.as_array().into_iter().flatten() {
            let data = &child["data"];
            match child["type"].as_str() {
                Some("paragraph") if is_toc_style(data["property"]["style"].as_str()) => {
                    push_toc(out)
                }
                Some("tableOfContents") => push_toc(out),
                Some("structuredDataTag") if is_toc(data) => push_toc(out),
                Some("paragraph") => self.paragraph(data, out),
                Some("table") => out.push(Item::Block(self.table(data))),
                // Blocs « conteneurs » (contrôles de contenu…) : on lit l'intérieur.
                _ => {
                    if data["children"].is_array() {
                        self.blocks(&data["children"], out);
                    }
                }
            }
        }
    }

    fn paragraph(&self, data: &Value, out: &mut Vec<Item>) {
        let prop = &data["property"];
        let mut style = BlockStyle::default();
        if let Some(align) = prop["alignment"].as_str() {
            style.text_align = match align {
                "center" => Some("center".into()),
                "right" | "end" => Some("right".into()),
                "both" | "justify" | "distribute" => Some("justify".into()),
                _ => None,
            };
        }
        if prop["lineSpacing"]["lineRule"].as_str().unwrap_or("auto") == "auto" {
            if let Some(line) = prop["lineSpacing"]["line"].as_f64() {
                let lh = ((line / 240.0) * 100.0).round() / 100.0;
                if lh > 0.0 {
                    style.line_height = Some(format_number(lh));
                }
            }
        }
        let numbering = prop["numberingProperty"]["id"]
            .as_u64()
            .filter(|id| *id != 0);
        if numbering.is_none() {
            let start = prop["indent"]["start"].as_f64().unwrap_or(0.0);
            let steps = (start / 720.0).round() as i64;
            if steps > 0 {
                style.indent = Some(steps.min(8) as u8);
            }
        }
        // Titre d'onglet : seulement son texte.
        if let Some(&level) = prop["style"].as_str().and_then(|s| self.tab_styles.get(s)) {
            let (mut inlines, mut pieces) = (Vec::new(), Vec::new());
            for child in data["children"].as_array().into_iter().flatten() {
                self.paragraph_child(child, &[], &mut inlines, &mut pieces);
            }
            let title = Document::new(vec![Block::Paragraph {
                attrs: BlockStyle::default(),
                content: inlines,
            }])
            .plain_text()
            .trim()
            .to_string();
            out.push(Item::Block(Block::TabTitle {
                attrs: TabTitleAttrs { level, title },
            }));
            return;
        }
        // Post-it : son texte et sa couleur (celle du surlignage).
        if prop["style"].as_str() == Some(crate::POSTIT_STYLE) {
            let (mut inlines, mut pieces) = (Vec::new(), Vec::new());
            for child in data["children"].as_array().into_iter().flatten() {
                self.paragraph_child(child, &[], &mut inlines, &mut pieces);
            }
            let color = inlines
                .iter()
                .find_map(|i| match i {
                    Inline::Text { marks, .. } => marks.iter().find_map(|m| match m {
                        Mark::Highlight { attrs } => attrs.color.clone(),
                        _ => None,
                    }),
                    _ => None,
                })
                .map(|c| tm_model::postits::nearest_postit_color(&c))
                .unwrap_or_default();
            let text = tm_model::postits::postit_text(&inlines).replace('\u{a0}', " ");
            let text = text.trim_matches(' ');
            out.push(Item::Block(Block::Postit {
                attrs: tm_model::PostitAttrs {
                    color: if color.is_empty() {
                        "jaune".into()
                    } else {
                        color
                    },
                },
                content: tm_model::postits::postit_content(text),
            }));
            return;
        }
        let heading = prop["style"]
            .as_str()
            .and_then(|s| self.headings.get(s))
            .copied();
        let mut quote_style = false;
        if heading.is_none() {
            style.custom_style = prop["style"]
                .as_str()
                .and_then(|s| s.strip_prefix(crate::CUSTOM_PARA_PREFIX))
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            // Style d'un autre logiciel : citation, sous-titre, légende, ou
            // style personnalisé.
            let word_style = prop["style"].as_str().filter(|s| {
                !s.starts_with(crate::CUSTOM_PARA_PREFIX) && *s != crate::QUOTE_STYLE && *s != crate::CODE_STYLE
            });
            if let (None, Some(id)) = (&style.custom_style, word_style) {
                let name = self.style_names.get(id).map(String::as_str).unwrap_or(id);
                match foreign_style(name) {
                    ForeignStyle::Quote => quote_style = true,
                    ForeignStyle::Builtin(builtin) => style.custom_style = Some(builtin.to_string()),
                    ForeignStyle::Custom if self.style_names.contains_key(id) => {
                        self.used_styles.borrow_mut().insert(id.to_string());
                        style.custom_style = Some(foreign_style_id(id));
                    }
                    _ => {}
                }
            }
        }
        // Une citation : trait à gauche (ou style de citation), sans
        // numérotation ni titre.
        let quote = numbering.is_none()
            && heading.is_none()
            && (quote_style
                || prop["borders"]["left"]["val"]
                    .as_str()
                    .is_some_and(|v| !matches!(v, "nil" | "none")));
        if quote {
            style.indent = if quote_style {
                // Le retrait vient du style de citation.
                None
            } else {
                style.indent.and_then(|n| n.checked_sub(1)).filter(|n| *n > 0)
            };
        }

        // Le texte, découpé aux images et aux sauts de page (qui sont des blocs).
        let mut pieces: Vec<Piece> = Vec::new();
        let mut inlines = Vec::new();
        for child in data["children"].as_array().into_iter().flatten() {
            self.paragraph_child(child, &[], &mut inlines, &mut pieces);
        }
        pieces.push(Piece::Text(inlines));

        let make = |content: Vec<Inline>| match heading {
            Some(level) => Block::Heading {
                attrs: HeadingAttrs {
                    level,
                    style: style.clone(),
                },
                content,
            },
            None => Block::Paragraph {
                attrs: style.clone(),
                content,
            },
        };

        let had_other = pieces.iter().any(|p| !matches!(p, Piece::Text(_)));
        let mut first_text = true;
        for piece in pieces {
            match piece {
                Piece::Text(content) => {
                    if content.is_empty() && had_other {
                        continue;
                    }
                    let mut content = content;
                    // Une case à cocher exportée par Text Machine : « ☐ » ou « ☑ ».
                    let task = if first_text && heading.is_none() {
                        take_checkbox(&mut content)
                    } else {
                        None
                    };
                    // Ligne de séparation exportée par Text Machine.
                    if matches!(content.as_slice(), [Inline::Text { text, .. }] if text == "⁂") {
                        out.push(Item::Block(Block::HorizontalRule));
                        first_text = false;
                        continue;
                    }
                    let para = make(content);
                    let item = match (task, numbering) {
                        (Some(checked), _) => Item::Task {
                            checked,
                            para: strip_indent(para),
                        },
                        (None, Some(num)) => {
                            let level =
                                prop["numberingProperty"]["level"].as_u64().unwrap_or(0) as usize;
                            let ordered = self
                                .numberings
                                .get(&num)
                                .and_then(|f| f.get(level))
                                .is_some_and(|f| f != "bullet" && f != "none");
                            Item::ListPara {
                                num,
                                level,
                                ordered,
                                para,
                            }
                        }
                        _ if quote => Item::Quote(unquote_color(para)),
                        _ => Item::Block(para),
                    };
                    out.push(item);
                    first_text = false;
                }
                Piece::Block(block) => out.push(Item::Block(block)),
            }
        }
    }

    fn paragraph_child(
        &self,
        child: &Value,
        marks: &[Mark],
        inlines: &mut Vec<Inline>,
        pieces: &mut Vec<Piece>,
    ) {
        let data = &child["data"];
        match child["type"].as_str() {
            Some("run") => self.run(data, marks, inlines, pieces),
            Some("hyperlink") => {
                let href = data["rid"]
                    .as_str()
                    .and_then(|rid| self.links.get(rid).cloned())
                    .or_else(|| {
                        data["anchor"]
                            .as_str()
                            .or(data["link"].as_str())
                            // Signets cachés de Word (« _Toc… » de la table
                            // des matières) : pas des liens pour nous.
                            .filter(|a| !a.starts_with('_'))
                            .map(|a| format!("#{a}"))
                    });
                let mut marks = marks.to_vec();
                let linked = href.is_some();
                if let Some(href) = href {
                    marks.push(Mark::Link {
                        attrs: LinkAttrs { href, chip: None },
                    });
                }
                let start = inlines.len();
                for c in data["children"].as_array().into_iter().flatten() {
                    self.paragraph_child(c, &marks, inlines, pieces);
                }
                if linked {
                    let start = start.min(inlines.len());
                    chip_from_shading(&mut inlines[start..]);
                }
            }
            Some("commentRangeStart") => {
                if let Some(thread) = data["id"].as_u64().and_then(|id| self.comments.get(&id)) {
                    let mut open = self.open_comments.borrow_mut();
                    if !open.iter().any(|c| c.id == thread.id) {
                        open.push(thread.clone());
                    }
                }
            }
            Some("commentRangeEnd") => {
                if let Some(thread) = data["id"].as_u64().and_then(|id| self.comments.get(&id)) {
                    self.open_comments
                        .borrow_mut()
                        .retain(|c| c.id != thread.id);
                }
            }
            // Suivi des modifications : des suggestions dans Text Machine.
            Some(kind @ ("insert" | "delete")) => {
                let attrs = ChangeAttrs::from_word_author(
                    data["author"].as_str().unwrap_or_default(),
                    data["date"].as_str().unwrap_or_default(),
                );
                let mut marks = marks.to_vec();
                marks.push(if kind == "insert" {
                    Mark::Insertion { attrs }
                } else {
                    Mark::Deletion { attrs }
                });
                for c in data["children"].as_array().into_iter().flatten() {
                    self.paragraph_child(c, &marks, inlines, pieces);
                }
            }
            _ => {
                for c in data["children"].as_array().into_iter().flatten() {
                    self.paragraph_child(c, marks, inlines, pieces);
                }
            }
        }
    }

    fn run(
        &self,
        data: &Value,
        outer: &[Mark],
        inlines: &mut Vec<Inline>,
        pieces: &mut Vec<Piece>,
    ) {
        let in_link = outer.iter().any(|m| matches!(m, Mark::Link { .. }));
        let mut marks = outer.to_vec();
        marks.extend(self.run_marks(&data["runProperty"], in_link));
        for thread in self.open_comments.borrow().iter() {
            marks.push(Mark::Comment {
                attrs: thread.clone(),
            });
        }
        for c in data["children"].as_array().into_iter().flatten() {
            let d = &c["data"];
            match c["type"].as_str() {
                Some("text" | "deleteText") => {
                    self.text(inlines, d["text"].as_str().unwrap_or_default(), &marks)
                }
                Some("tab") => push_text(inlines, "\t", &marks),
                Some("break") => {
                    if d["breakType"].as_str() == Some("page") {
                        pieces.push(Piece::Text(std::mem::take(inlines)));
                        pieces.push(Piece::Block(Block::PageBreak));
                    } else {
                        inlines.push(Inline::HardBreak);
                    }
                }
                Some("drawing") => {
                    if let Some(image) = self.image(d) {
                        pieces.push(Piece::Text(std::mem::take(inlines)));
                        pieces.push(Piece::Block(image));
                    }
                }
                _ => {}
            }
        }
    }

    fn run_marks(&self, rp: &Value, in_link: bool) -> Vec<Mark> {
        let on = |key: &str| match &rp[key] {
            Value::Bool(b) => *b,
            Value::Null => false,
            _ => true,
        };
        let mut marks = Vec::new();
        if let Some(id) = rp["style"]
            .as_str()
            .and_then(|s| s.strip_prefix(crate::CUSTOM_CHAR_PREFIX))
            .filter(|s| !s.is_empty())
        {
            marks.push(Mark::CharStyle {
                attrs: CharStyleAttrs { id: id.to_string() },
            });
        }
        if on("bold") {
            marks.push(Mark::Bold);
        }
        if on("italic") {
            marks.push(Mark::Italic);
        }
        if !in_link {
            if let Some(u) = rp["underline"].as_str() {
                if u != "none" {
                    marks.push(Mark::Underline);
                }
            }
        }
        if on("strike") || on("dstrike") {
            marks.push(Mark::Strike);
        }
        // Texte masqué de Word : une note de travail.
        if on("vanish") {
            marks.push(Mark::Annotation);
        }
        match rp["vertAlign"].as_str() {
            Some("superscript") => marks.push(Mark::Superscript),
            Some("subscript") => marks.push(Mark::Subscript),
            _ => {}
        }

        let mut style = TextStyleAttrs::default();
        if let Some(font) = self.theme.font(&rp["fonts"]) {
            if Some(&font) != self.default_font.as_ref() {
                let (family, weight) = split_weight(&font);
                style.font_family = Some(family);
                style.font_weight = weight.map(|w| w.to_string());
            }
        }
        if let Some(sz) = rp["sz"].as_u64() {
            if Some(sz) != self.default_size {
                style.font_size = Some(format!("{}pt", format_number(sz as f64 / 2.0)));
            }
        }
        if !in_link {
            if let Some(color) = rp["color"].as_str().and_then(css_color) {
                style.color = Some(color);
            }
        }
        if style != TextStyleAttrs::default() {
            marks.push(Mark::TextStyle { attrs: style });
        }

        let highlight = rp["shading"]["fill"]
            .as_str()
            .and_then(css_color)
            .or_else(|| rp["highlight"].as_str().and_then(named_highlight));
        if let Some(color) = highlight {
            marks.push(Mark::Highlight {
                attrs: HighlightAttrs { color: Some(color) },
            });
        }
        marks
    }

    fn image(&self, drawing: &Value) -> Option<Block> {
        let pic = &drawing["data"];
        let data = self.images.get(pic["id"].as_str()?)?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .ok()?;
        let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            "image/png"
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF8") {
            "image/gif"
        } else {
            return None;
        };
        let width = pic["size"][0]
            .as_f64()
            .map(|emu| (emu / EMU_PER_PX).round());
        let height = pic["size"][1]
            .as_f64()
            .map(|emu| (emu / EMU_PER_PX).round());
        Some(Block::Image {
            attrs: ImageAttrs {
                src: format!("data:{mime};base64,{data}"),
                alt: None,
                title: None,
                width,
                height,
            },
        })
    }

    fn table(&self, data: &Value) -> Block {
        let index = self.tables_read.get();
        self.tables_read.set(index + 1);
        let rows_json: Vec<&Value> = data["rows"].as_array().into_iter().flatten().collect();
        // Lignes « répéter en haut de chaque page » (si le compte des lignes
        // correspond bien à ce tableau).
        let header_rows = self
            .header_rows
            .get(index)
            .filter(|h| h.len() == rows_json.len());
        // Largeur des colonnes de la grille (en vingtièmes de point).
        let grid: Vec<f64> = data["grid"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect();
        let total: f64 = grid.iter().sum();
        let uneven = grid.iter().any(|w| (w - total / grid.len() as f64).abs() > total * 0.02 / grid.len() as f64 + 1.0);
        // Plus large que la page : ramené à la largeur du texte.
        let scale = if total / 15.0 > self.content_width_px && total > 0.0 {
            self.content_width_px / (total / 15.0)
        } else {
            1.0
        };

        // Position de chaque case dans la grille, pour les fusions verticales.
        struct Pos {
            col: usize,
            merge: Option<String>,
        }
        let layout: Vec<Vec<Pos>> = rows_json
            .iter()
            .map(|row| {
                let mut col = row["data"]["property"]["gridBefore"].as_u64().unwrap_or(0) as usize;
                row["data"]["cells"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|cell| {
                        let p = &cell["data"]["property"];
                        let pos = Pos {
                            col,
                            merge: p["verticalMerge"].as_str().map(str::to_string),
                        };
                        col += p["gridSpan"].as_u64().unwrap_or(1).max(1) as usize;
                        pos
                    })
                    .collect()
            })
            .collect();
        let continues_at = |r: usize, col: usize| {
            layout
                .get(r)
                .is_some_and(|row| row.iter().any(|p| p.col == col && p.merge.as_deref() == Some("continue")))
        };

        let mut rows = Vec::new();
        for (r, row) in rows_json.iter().enumerate() {
            let mut cells = Vec::new();
            let marked_header = header_rows.is_some_and(|h| h[r]);
            for (c, cell) in row["data"]["cells"].as_array().into_iter().flatten().enumerate() {
                let d = &cell["data"];
                // Cellules fusionnées verticalement : seule la première est
                // gardée, elle s'étend sur les lignes suivantes.
                if d["property"]["verticalMerge"].as_str() == Some("continue") {
                    continue;
                }
                let mut items = Vec::new();
                self.blocks(&d["children"], &mut items);
                let mut content = group_lists(items);
                if content.is_empty() {
                    content.push(Block::Paragraph {
                        attrs: BlockStyle::default(),
                        content: vec![],
                    });
                }
                let colspan = d["property"]["gridSpan"].as_u64().unwrap_or(1).max(1) as u32;
                let col = layout[r].get(c).map_or(0, |p| p.col);
                let mut rowspan = 1;
                if d["property"]["verticalMerge"].as_str() == Some("restart") {
                    while continues_at(r + rowspan as usize, col) {
                        rowspan += 1;
                    }
                }
                let colwidth = (uneven && col + colspan as usize <= grid.len()).then(|| {
                    grid[col..col + colspan as usize]
                        .iter()
                        .map(|w| ((w / 15.0) * scale).round().max(20.0) as u32)
                        .collect()
                });
                let attrs = CellAttrs {
                    colspan,
                    rowspan,
                    colwidth,
                    ..CellAttrs::default()
                };
                let header = marked_header
                    || (r == 0
                        && d["property"]["shading"]["fill"]
                            .as_str()
                            .is_some_and(|f| f != "auto"));
                cells.push(if header {
                    // Le gras de l'en-tête vient du style de la cellule.
                    Block::TableHeader {
                        attrs,
                        content: content.into_iter().map(unbold).collect(),
                    }
                } else {
                    Block::TableCell { attrs, content }
                });
            }
            rows.push(Block::TableRow { content: cells });
        }
        Block::Table { content: rows }
    }

    fn page_setup(&self, section: &Value) -> PageSetup {
        let mut page = PageSetup::default();
        let mm = |v: &Value| v.as_f64().map(|t| (t / TWIPS_PER_MM * 10.0).round() / 10.0);
        if let (Some(w), Some(h)) = (mm(&section["pageSize"]["w"]), mm(&section["pageSize"]["h"])) {
            page.landscape = w > h;
            let (short, long) = (w.min(h), w.max(h));
            let letter = (short - 215.9).abs() + (long - 279.4).abs();
            let a4 = (short - 210.0).abs() + (long - 297.0).abs();
            page.size = if letter < a4 {
                PageSize::Letter
            } else {
                PageSize::A4
            };
        }
        let m = &section["pageMargin"];
        let default = Margins::default();
        page.margins = Margins {
            top: mm(&m["top"]).unwrap_or(default.top),
            bottom: mm(&m["bottom"]).unwrap_or(default.bottom),
            left: mm(&m["left"]).unwrap_or(default.left),
            right: mm(&m["right"]).unwrap_or(default.right),
        };
        page.page_numbers = section["footer"].to_string().contains("PAGE");
        page.header = header_text(&section["header"]);
        page.footer = header_text(&section["footer"]);
        page.different_first_page = section["titlePg"].as_bool().unwrap_or(false);
        page
    }
}

/// Texte d'un en-tête ou d'un pied de page lu par docx-rs (`[rid, contenu]`),
/// une ligne par paragraphe, sans le paragraphe du numéro de page.
fn header_text(part: &Value) -> String {
    fn texts(v: &Value, out: &mut String) {
        match v {
            Value::Object(map) => {
                if map.get("type").and_then(Value::as_str) == Some("text") {
                    if let Some(t) = map["data"]["text"].as_str() {
                        out.push_str(t);
                    }
                    return;
                }
                for child in map.values() {
                    texts(child, out);
                }
            }
            Value::Array(list) => list.iter().for_each(|c| texts(c, out)),
            _ => {}
        }
    }
    let content = part.get(1).unwrap_or(part);
    let mut lines = Vec::new();
    for child in content["children"].as_array().into_iter().flatten() {
        if child["type"] != "paragraph" {
            continue;
        }
        let raw = child.to_string();
        if raw.contains("PAGE") || raw.contains("pageNum") {
            continue;
        }
        let mut line = String::new();
        texts(child, &mut line);
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

enum Piece {
    Text(Vec<Inline>),
    Block(Block),
}

/// Style d'une ligne de sommaire : « TOC1 » (Word), « ToC1 », « Contents 1 »…
fn is_toc_style(style: Option<&str>) -> bool {
    let Some(style) = style else { return false };
    let lower = style.to_lowercase().replace(' ', "");
    ["toc", "contents", "tabledesmatières"].iter().any(|p| {
        lower
            .strip_prefix(p)
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    })
}

/// Un contrôle de contenu qui contient un sommaire (champ TOC ou lignes de sommaire).
fn is_toc(data: &Value) -> bool {
    let json = data.to_string();
    json.contains("\"TOC ")
        || json.contains("\"tableOfContents\"")
        || data["children"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|c| is_toc_style(c["data"]["property"]["style"].as_str()))
}

/// Un seul bloc pour toutes les lignes d'un sommaire.
fn push_toc(out: &mut Vec<Item>) {
    if !matches!(out.last(), Some(Item::Block(Block::TableOfContents))) {
        out.push(Item::Block(Block::TableOfContents));
    }
}

/// Le texte d'un paragraphe de commentaire (sauts de ligne compris).
fn plain_text_of(value: &Value) -> String {
    fn walk(v: &Value, out: &mut String) {
        match v {
            Value::Object(map) => {
                match map.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = map.get("data").and_then(|d| d["text"].as_str()) {
                            out.push_str(t);
                        }
                        return;
                    }
                    Some("break") => {
                        out.push('\n');
                        return;
                    }
                    _ => {}
                }
                for (key, child) in map {
                    if key == "children" || key == "data" {
                        walk(child, out);
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    let mut out = String::new();
    walk(value, &mut out);
    out
}

fn push_text(inlines: &mut Vec<Inline>, text: &str, marks: &[Mark]) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text {
        text: prev,
        marks: pm,
    }) = inlines.last_mut()
    {
        if pm == marks {
            prev.push_str(text);
            return;
        }
    }
    inlines.push(Inline::Text {
        text: text.to_string(),
        marks: marks.to_vec(),
    });
}

/// Retire « ☐ » / « ☑ » du début du paragraphe ; renvoie l'état de la case.
fn take_checkbox(content: &mut Vec<Inline>) -> Option<bool> {
    let Some(Inline::Text { text, .. }) = content.first_mut() else {
        return None;
    };
    let checked = if text.starts_with('☑') || text.starts_with('☒') {
        true
    } else if text.starts_with('☐') {
        false
    } else {
        return None;
    };
    let rest = text.chars().skip(1).collect::<String>();
    let rest = rest.strip_prefix(' ').unwrap_or(&rest).to_string();
    if rest.is_empty() {
        content.remove(0);
    } else {
        *text = rest;
    }
    Some(checked)
}

/// Le retrait d'une case à cocher vient de la liste, pas du paragraphe.
fn strip_indent(block: Block) -> Block {
    match block {
        Block::Paragraph { mut attrs, content } => {
            attrs.indent = None;
            Block::Paragraph { attrs, content }
        }
        other => other,
    }
}

/// Le gris des citations vient de la citation, pas du texte : on l'enlève.
fn unquote_color(block: Block) -> Block {
    match block {
        Block::Paragraph { attrs, content } => Block::Paragraph {
            attrs,
            content: content
                .into_iter()
                .map(|i| match i {
                    Inline::Text { text, marks } => Inline::Text {
                        text,
                        marks: marks
                            .into_iter()
                            .filter_map(|m| match m {
                                Mark::TextStyle { mut attrs } => {
                                    if attrs.color.as_deref() == Some("#5f6670") {
                                        attrs.color = None;
                                    }
                                    (attrs != TextStyleAttrs::default())
                                        .then_some(Mark::TextStyle { attrs })
                                }
                                other => Some(other),
                            })
                            .collect(),
                    },
                    other => other,
                })
                .collect(),
        },
        other => other,
    }
}

fn unbold(block: Block) -> Block {
    match block {
        Block::Paragraph { attrs, content } => Block::Paragraph {
            attrs,
            content: content
                .into_iter()
                .map(|i| match i {
                    Inline::Text { text, marks } => Inline::Text {
                        text,
                        marks: marks.into_iter().filter(|m| *m != Mark::Bold).collect(),
                    },
                    other => other,
                })
                .collect(),
        },
        other => other,
    }
}

/// Regroupe les paragraphes numérotés consécutifs en listes (imbriquées
/// selon leur niveau), et les cases à cocher consécutives en une liste.
fn group_lists(items: Vec<Item>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut iter = items.into_iter().peekable();
    while let Some(item) = iter.next() {
        match item {
            Item::Block(b) => out.push(b),
            Item::Quote(para) => {
                let mut content = vec![para];
                while let Some(Item::Quote(_)) = iter.peek() {
                    if let Some(Item::Quote(para)) = iter.next() {
                        content.push(para);
                    }
                }
                out.push(Block::Blockquote { content });
            }
            Item::Task { checked, para } => {
                let mut content = vec![task_item(checked, para)];
                while let Some(Item::Task { .. }) = iter.peek() {
                    if let Some(Item::Task { checked, para }) = iter.next() {
                        content.push(task_item(checked, para));
                    }
                }
                out.push(Block::TaskList { content });
            }
            Item::ListPara {
                num,
                level,
                ordered,
                para,
            } => {
                let top = level;
                let mut run = vec![(level, ordered, para)];
                // Une sous-liste peut avoir sa propre numérotation : elle reste
                // dans la liste tant qu'elle est plus indentée.
                while let Some(Item::ListPara {
                    num: n, level: l, ..
                }) = iter.peek()
                {
                    if *n != num && *l <= top {
                        break;
                    }
                    if let Some(Item::ListPara {
                        level,
                        ordered,
                        para,
                        ..
                    }) = iter.next()
                    {
                        run.push((level, ordered, para));
                    }
                }
                let min = run.iter().map(|(l, ..)| *l).min().unwrap_or(0);
                let mut pos = 0;
                out.push(build_list(&mut run, &mut pos, min));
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

fn build_list(run: &mut Vec<(usize, bool, Block)>, pos: &mut usize, level: usize) -> Block {
    let ordered = run[*pos].1;
    let mut items: Vec<Block> = Vec::new();
    while *pos < run.len() {
        let l = run[*pos].0;
        if l < level {
            break;
        }
        if l > level {
            // Sous-liste : elle va dans l'élément précédent.
            let sub = build_list(run, pos, l);
            match items.last_mut() {
                Some(Block::ListItem { content }) => content.push(sub),
                _ => items.push(Block::ListItem {
                    content: vec![
                        Block::Paragraph {
                            attrs: BlockStyle::default(),
                            content: vec![],
                        },
                        sub,
                    ],
                }),
            }
            continue;
        }
        let para = std::mem::replace(
            &mut run[*pos].2,
            Block::Paragraph {
                attrs: BlockStyle::default(),
                content: vec![],
            },
        );
        items.push(Block::ListItem {
            content: vec![para],
        });
        *pos += 1;
    }
    if ordered {
        Block::OrderedList {
            attrs: OrderedListAttrs::default(),
            content: items,
        }
    } else {
        Block::BulletList { content: items }
    }
}

/// `C0392B` → `#c0392b` ; `auto` → rien.
/// Lien sur fond coloré (écrit ainsi par Text Machine) : une étiquette.
/// Le fond devient la couleur de l'étiquette au lieu d'un surlignage.
fn chip_from_shading(inlines: &mut [Inline]) {
    let fill = |marks: &[Mark]| {
        marks.iter().find_map(|m| match m {
            Mark::Highlight { attrs } => attrs.color.clone(),
            _ => None,
        })
    };
    let mut color: Option<String> = None;
    for inline in inlines.iter() {
        if let Inline::Text { marks, .. } = inline {
            match (fill(marks), &color) {
                (None, _) => return,
                (Some(c), Some(prev)) if &c != prev => return,
                (Some(c), _) => color = Some(c),
            }
        }
    }
    let Some(color) = color else { return };
    for inline in inlines.iter_mut() {
        if let Inline::Text { marks, .. } = inline {
            marks.retain(|m| !matches!(m, Mark::Highlight { .. }));
            for m in marks.iter_mut() {
                if let Mark::Link { attrs } = m {
                    attrs.chip = Some(color.clone());
                }
            }
        }
    }
}

fn css_color(value: &str) -> Option<String> {
    (value.len() == 6 && value.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", value.to_lowercase()))
}

/// Couleurs de surlignage prédéfinies de Word.
fn named_highlight(name: &str) -> Option<String> {
    Some(
        match name {
            "yellow" => "#ffff00",
            "green" => "#00ff00",
            "cyan" => "#00ffff",
            "magenta" => "#ff00ff",
            "blue" => "#0000ff",
            "red" => "#ff0000",
            "darkBlue" => "#000080",
            "darkCyan" => "#008080",
            "darkGreen" => "#008000",
            "darkMagenta" => "#800080",
            "darkRed" => "#800000",
            "darkYellow" => "#808000",
            "darkGray" => "#808080",
            "lightGray" => "#c0c0c0",
            "black" => "#000000",
            _ => return None,
        }
        .to_string(),
    )
}

/// 1.5 → "1.5", 2.0 → "2", 1.15 → "1.15".
fn format_number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    /// Un petit fichier Word comme ceux de Word : la police n'est pas nommée,
    /// elle renvoie au thème (Aptos pour le texte, Aptos Display pour les titres).
    fn word_with_theme(normal_font: &str) -> Vec<u8> {
        let files = [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/></Types>"#.to_string(),
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string(),
            ),
            (
                "word/_rels/document.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/></Relationships>"#.to_string(),
            ),
            (
                "word/document.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Titre</w:t></w:r></w:p><w:p><w:r><w:t>Bonjour</w:t></w:r></w:p></w:body></w:document>"#.to_string(),
            ),
            (
                "word/styles.xml",
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr>{normal_font}<w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/><w:sz w:val="40"/></w:rPr></w:style></w:styles>"#
                ),
            ),
            (
                "word/theme/theme1.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Aptos Display"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Aptos"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#.to_string(),
            ),
        ];
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in files {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn police_du_theme_word() {
        let bytes =
            word_with_theme(r#"<w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/>"#);
        let (doc, _, styles) = super::import(&bytes).unwrap();
        assert_eq!(styles.normal.font_family.as_deref(), Some("Aptos"));
        assert_eq!(
            styles.heading1.font_family.as_deref(),
            Some("Aptos Display")
        );
        // Le texte ne reçoit pas de police en plus : il suit le style.
        assert!(!doc.to_json().unwrap().contains("fontFamily"));
    }

    #[test]
    fn sans_police_style_vide() {
        let (_, _, styles) = super::import(&word_with_theme("")).unwrap();
        assert_eq!(styles.normal.font_family, None);
    }
}
