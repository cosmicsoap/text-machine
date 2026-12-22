//! Traduction d'un document Text Machine en « source Typst » : un texte
//! que Typst sait mettre en pages (comme du HTML pour un navigateur).
//!
//! Le but est que le PDF ressemble le plus possible à l'écran : chaque
//! réglage de l'éditeur (styles de paragraphe, marges, listes, tableaux,
//! couleurs des suggestions…) est repris avec les mêmes valeurs que la
//! feuille de style de l'éditeur (`app/src/styles.css` et
//! `app/src/stylesheet.ts`).
//!
//! Comment lire ce fichier :
//! - [`build`] écrit le début du fichier Typst (format des pages, en-tête,
//!   pied de page, polices), puis chaque onglet ;
//! - `Writer::block` traduit un bloc (paragraphe, titre, liste…) et
//!   `Writer::inlines` le texte d'un paragraphe, morceau par morceau ;
//! - tout le texte du document est écrit entre guillemets (`#"Bonjour"`) :
//!   Typst l'affiche tel quel, sans chercher de commandes dedans.

use std::fmt::Write as _;

use tm_model::links;
use tm_model::{
    Block, BlockStyle, CellAttrs, Inline, Mark, PageSetup, ParagraphStyle, StyleKind, StyleSheet,
    Tab, MAX_TAB_LEVEL,
};

/// Le fichier Typst principal et les images qu'il utilise (chemin, contenu).
pub struct TypstSource {
    pub main: String,
    pub files: Vec<(String, Vec<u8>)>,
}

/// Polices de secours, comme `font-family: …, Lexend` dans l'éditeur.
/// Lexend et Libertinus Serif sont fournies avec l'application (licence OFL).
pub const BUNDLED_DEFAULT: &str = "Lexend";
pub const BUNDLED_SERIF: &str = "Libertinus Serif";
const MONO_FONTS: &[&str] = &[
    "Courier",
    "Courier New",
    "Consolas",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

/// Couleurs de l'éditeur (styles.css).
const MUTED: &str = "#5f6368";
const LINE: &str = "#dadce0";
const ACCENT: &str = "#0b57d0";
const LINK: &str = "#1155cc";
const INK: &str = "#1f1f1f";
const BORDER: &str = "#9aa0a6";

/// 1 pixel CSS = 0,75 point.
const PT_PER_PX: f64 = 0.75;
/// Points par millimètre (72 points par pouce).
const PT_PER_MM: f64 = 72.0 / 25.4;
/// Un cran de retrait (bouton « Augmenter le retrait »), en centimètres.
const INDENT_STEP_CM: f64 = 1.27;
/// Retrait des listes (`padding-left: 40px` des navigateurs), en points.
const LIST_INDENT_PT: f64 = 30.0;
/// Au-delà, un paragraphe peut être coupé entre deux pages (à l'écran, un
/// paragraphe passe toujours en entier sur la page suivante ; mais un très
/// long paragraphe déborderait de la page).
const UNBREAKABLE_MAX_CHARS: usize = 1200;

/// Écrit la source Typst de `tabs`. Avec plusieurs onglets, chacun commence
/// sur une nouvelle page par son titre (comme « PDF, tous les onglets »).
pub fn build(tabs: &[Tab], page: &PageSetup, styles: &StyleSheet, title: &str) -> TypstSource {
    let mut w = Writer::new(styles);
    w.preamble(page, title);
    let mut flat = Vec::new();
    flatten(tabs, 0, &mut flat);
    let several = flat.len() > 1;
    // Cibles des liens `#…` : titres d'onglet (s'ils sont imprimés) et
    // titres, dans l'ordre du document, avec leur étiquette Typst.
    let mut count = 0;
    for (i, (_, tab)) in flat.iter().enumerate() {
        if several {
            w.anchors.push((tab.title.clone(), format!("tm-t-{i}")));
        }
        for (_, text) in collect_headings(&tab.document.content) {
            w.anchors.push((text, format!("tm-h-{count}")));
            count += 1;
        }
    }
    for (i, (depth, tab)) in flat.iter().enumerate() {
        if i > 0 {
            w.out.push_str("#pagebreak(weak: true)\n");
        }
        // Les tables des matières listent les titres de leur onglet.
        w.toc = collect_headings(&tab.document.content);
        w.toc_offset = w.heading_count;
        if several {
            w.tab_title(*depth, &tab.title, Some(format!("tm-t-{i}")));
        }
        let ctx = Ctx::root(styles);
        for block in &tab.document.content {
            w.block(block, &ctx);
        }
    }
    TypstSource {
        main: w.out,
        files: w.files,
    }
}

fn flatten<'a>(tabs: &'a [Tab], depth: u8, out: &mut Vec<(u8, &'a Tab)>) {
    for tab in tabs {
        out.push((depth.min(MAX_TAB_LEVEL - 1), tab));
        flatten(&tab.children, depth + 1, out);
    }
}

/// Les titres d'un onglet, dans l'ordre (niveau, texte), où qu'ils soient.
fn collect_headings(blocks: &[Block]) -> Vec<(u8, String)> {
    fn walk(blocks: &[Block], out: &mut Vec<(u8, String)>) {
        for block in blocks {
            match block {
                Block::Heading { attrs, content } => out.push((attrs.level, plain(content))),
                other => {
                    if let Some(children) = children(other) {
                        walk(children, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, &mut out);
    out
}

fn children(block: &Block) -> Option<&[Block]> {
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

fn plain(content: &[Inline]) -> String {
    let mut s = String::new();
    for inline in content {
        if let Inline::Text { text, .. } = inline {
            s.push_str(text);
        }
    }
    s.trim().to_string()
}

/// Ce qui vient du bloc parent : couleur du texte (grise dans une citation),
/// marges des paragraphes (nulles dans un tableau), profondeur des listes.
#[derive(Clone)]
struct Ctx {
    /// Couleur héritée, pour le texte normal sans couleur.
    fill: String,
    in_cell: bool,
    list_depth: u8,
    /// Dans une citation : les paragraphes prennent le style « Citation ».
    quote: bool,
}

impl Ctx {
    fn root(styles: &StyleSheet) -> Self {
        Self {
            fill: styles
                .normal
                .color
                .clone()
                .unwrap_or_else(|| "#000000".into()),
            in_cell: false,
            list_depth: 0,
            quote: false,
        }
    }
}

struct Writer<'a> {
    out: String,
    files: Vec<(String, Vec<u8>)>,
    styles: &'a StyleSheet,
    /// Titres de l'onglet en cours, pour sa table des matières.
    toc: Vec<(u8, String)>,
    /// Numéro du premier titre de l'onglet en cours.
    toc_offset: usize,
    /// Nombre de titres déjà écrits : chacun a l'étiquette `<tm-h-N>`.
    heading_count: usize,
    /// Titres et onglets que visent les liens `#…` : (texte, étiquette).
    anchors: Vec<(String, String)>,
    /// Hauteur du texte d'une page (sans les marges), en points : une
    /// image plus haute est réduite pour tenir sur une page.
    body_height_pt: f64,
    /// Ce qu'il faut ajouter au compteur de pages (« + 4 »), vide d'ordinaire.
    page_shift: String,
}

impl<'a> Writer<'a> {
    fn new(styles: &'a StyleSheet) -> Self {
        Self {
            out: String::new(),
            files: Vec::new(),
            styles,
            toc: Vec::new(),
            toc_offset: 0,
            heading_count: 0,
            page_shift: String::new(),
            anchors: Vec::new(),
            body_height_pt: f64::INFINITY,
        }
    }

    /// Format des pages, polices par défaut, en-tête et pied de page, et
    /// la fonction `tm-p` qui place un paragraphe.
    fn preamble(&mut self, page: &PageSetup, title: &str) {
        let s = self.styles;
        let n = &s.normal;
        let (w_mm, h_mm) = page.dimensions_mm();
        let m = &page.margins;
        self.body_height_pt = ((h_mm - m.top - m.bottom) * PT_PER_MM).max(36.0);
        let normal_fonts = font_list(s.font_of(n));
        let o = &mut self.out;
        let _ = writeln!(o, "#set document(title: {})", string(title));
        // Les « bords » du texte donnent la hauteur de chaque ligne, comme
        // `line-height` en CSS : `tm-edges(1.5)` fait des lignes de 1,5 fois
        // la taille du texte.
        o.push_str(
            "#let tm-edges(lh) = (top-edge: (lh / 2 + 0.35) * 1em, bottom-edge: -(lh / 2 - 0.35) * 1em)\n",
        );
        o.push_str(concat!(
            "#let tm-p(above: 0pt, below: 0pt, ml: 0pt, mr: 0pt, first: 0pt, hanging: 0pt,",
            " al: \"left\", lh: 1.5, breakable: false, sticky: false, body) = block(above: above, below: below,",
            " breakable: breakable, sticky: sticky, width: 100%, inset: (left: ml, right: mr))[\n",
            "  #set text(..tm-edges(lh))\n",
            "  #set par(first-line-indent: (amount: first, all: true), hanging-indent: hanging,",
            " justify: al == \"justify\")\n",
            "  #set align(if al == \"center\" { center } else if al == \"right\" { right } else { left })\n",
            "  #body\n",
            "]\n",
        ));
        let _ = writeln!(
            o,
            "#set text(font: {normal_fonts}, size: {}pt, fill: {}, lang: \"fr\", hyphenate: false, ..tm-edges({}))",
            num(n.font_size),
            color(n.color.as_deref().unwrap_or("#000000")),
            num(n.line_height),
        );
        o.push_str(
            "#set par(leading: 0pt, spacing: 0pt, linebreaks: \"simple\", justify: false)\n",
        );
        o.push_str("#set block(spacing: 0pt)\n");
        // Les titres gardent la mise en forme de leur style (pas celle de Typst).
        o.push_str("#set heading(numbering: none)\n");
        o.push_str("#show heading: set text(size: 1em, weight: \"regular\")\n");
        o.push_str("#show heading: it => it.body\n");
        let _ = writeln!(
            o,
            "#show raw: set text(font: {}, size: 1em)",
            fonts_expr(MONO_FONTS.iter().copied().chain([BUNDLED_SERIF]))
        );
        // Notes de bas de page : trait gris sur un tiers de la largeur, texte
        // en 9 points, numéro en bleu (comme à l'écran).
        let _ = writeln!(
            o,
            "#set footnote.entry(separator: pad(bottom: 6pt, line(length: 33%, stroke: 0.75pt + {})), clearance: 10pt, gap: 2pt, indent: 0pt)",
            color(BORDER)
        );
        let _ = writeln!(
            o,
            concat!(
                "#show footnote.entry: it => {{\n",
                "  set text(size: 9pt, fill: {}, ..tm-edges(1.35))\n",
                "  let n = counter(footnote).at(it.note.location()).first()\n",
                "  grid(columns: (0.9em, 1fr), column-gutter: 3pt,",
                " text(size: 0.75em, fill: {}, baseline: -0.35em, str(n)), it.note.body)\n",
                "}}"
            ),
            color(INK),
            color(ACCENT)
        );
        let _ = writeln!(o, "#show footnote: set text(fill: {})", color(ACCENT));
        let _ = writeln!(
            o,
            "#set footnote(numbering: n => super(typographic: false, size: 0.7em, baseline: -0.4em, str(n)))"
        );

        // Décalage si la première page ne porte pas le numéro 1.
        self.page_shift = match page.first_page_number {
            1 => String::new(),
            n => format!(" + {}", n as i64 - 1).replace("+ -", "- "),
        };
        let shift = &self.page_shift;

        // En-tête et pied de page : centrés dans la marge, en 10 points gris.
        let lines = |text: &str, number: bool| -> Option<String> {
            let mut items: Vec<String> = Vec::new();
            if !text.is_empty() {
                items.extend(text.split('\n').map(|l| format!("[{}]", text_or_space(l))));
            }
            if number {
                items.push(format!("[#(counter(page).get().first(){shift})]"));
            }
            (!items.is_empty()).then(|| format!("stack(spacing: 1.5pt, {})", items.join(", ")))
        };
        let header = lines(&page.header, false);
        let footer = lines(&page.footer, page.page_numbers);
        let margin_part = |content: Option<String>, height: f64| -> String {
            match content {
                None => "none".into(),
                Some(c) => {
                    let first = if page.different_first_page {
                        "if counter(page).get().first() > 1 "
                    } else {
                        ""
                    };
                    format!(
                        "context {first}{{ set text(size: 10pt, fill: {}, ..tm-edges(1.3)); block(width: 100%, height: {}mm, align(center + horizon, {c})) }}",
                        color(MUTED),
                        num(height)
                    )
                }
            }
        };
        let header = margin_part(header, m.top);
        let footer = margin_part(footer, m.bottom);
        let _ = writeln!(
            self.out,
            "#set page(width: {}mm, height: {}mm, margin: (top: {}mm, bottom: {}mm, left: {}mm, right: {}mm), header-ascent: 0pt, footer-descent: 0pt, header: {header}, footer: {footer})",
            num(w_mm),
            num(h_mm),
            num(m.top),
            num(m.bottom),
            num(m.left),
            num(m.right),
        );
    }

    /// Titre d'un onglet (export de tous les onglets) : comme un titre de
    /// niveau 1 (onglet), 2 (sous-onglet) ou 3, en gras.
    fn tab_title(&mut self, depth: u8, title: &str, label: Option<String>) {
        let level = depth + 1;
        let style = self.styles.heading(level).clone();
        let ctx = Ctx::root(self.styles);
        let content = vec![Inline::Text {
            text: title.to_string(),
            marks: vec![Mark::Bold],
        }];
        self.paragraph(
            &style,
            &BlockStyle::default(),
            &content,
            &ctx,
            Some(level),
            true,
            label,
        );
    }

    fn block(&mut self, block: &Block, ctx: &Ctx) {
        match block {
            Block::Paragraph { attrs, content } => {
                let (style, explicit) = match attrs
                    .custom_style
                    .as_deref()
                    .and_then(|id| self.styles.custom(id))
                    .filter(|c| c.kind == StyleKind::Paragraph)
                {
                    Some(c) => (resolved_custom(self.styles, &c.style), true),
                    None if ctx.quote => (resolved_custom(self.styles, &self.styles.quote), true),
                    None => (self.styles.normal.clone(), false),
                };
                self.paragraph(&style, attrs, content, ctx, None, explicit, None);
            }
            Block::Heading { attrs, content } => {
                let style = self.styles.heading(attrs.level).clone();
                let label = format!("tm-h-{}", self.heading_count);
                self.heading_count += 1;
                self.paragraph(
                    &style,
                    &attrs.style,
                    content,
                    ctx,
                    Some(attrs.level),
                    true,
                    Some(label),
                );
            }
            Block::Blockquote { content } => {
                // margin: 1em 40px 1em 0 ; trait gris à gauche ; texte gris.
                let _ = writeln!(
                    self.out,
                    "#block(above: 1em, below: 1em, width: 100%, inset: (left: 1em + 2.25pt, right: 30pt), stroke: (left: 2.25pt + {}))[",
                    color(LINE)
                );
                let _ = writeln!(self.out, "#set text(fill: {})", color(MUTED));
                let inner = Ctx {
                    fill: MUTED.into(),
                    quote: true,
                    ..ctx.clone()
                };
                for b in content {
                    self.block(b, &inner);
                }
                self.out.push_str("]\n");
            }
            Block::BulletList { content } => self.list(content, ctx, None),
            Block::OrderedList { attrs, content } => self.list(content, ctx, Some(attrs.start)),
            Block::TaskList { content } => self.task_list(content, ctx),
            Block::ListItem { content } | Block::TaskItem { content, .. } => {
                for b in content {
                    self.block(b, ctx);
                }
            }
            Block::CodeBlock { content, .. } => {
                let mut text = String::new();
                for inline in content {
                    match inline {
                        Inline::Text { text: t, .. } => text.push_str(t),
                        Inline::HardBreak => text.push('\n'),
                        Inline::Footnote { .. } => {}
                    }
                }
                // Police et taille du style « Code » (à chasse fixe).
                let code = &self.styles.code;
                let fonts = fonts_expr(
                    code.font_family
                        .as_deref()
                        .into_iter()
                        .chain(MONO_FONTS.iter().copied())
                        .chain([BUNDLED_SERIF]),
                );
                let fill = code.color.as_deref().unwrap_or("#000000");
                let _ = writeln!(
                    self.out,
                    "#block(above: {}pt + 1em, below: {}pt + 1em, width: 100%)[\n#show raw: set text(font: {fonts}, size: {}pt, fill: {}, weight: {})\n#set par(leading: {}em)\n#raw(block: true, {})]",
                    num(code.space_before),
                    num(code.space_after),
                    num(code.font_size),
                    color(fill),
                    code.weight(),
                    num((code.line_height - 1.0).max(0.1) * 0.9),
                    string_keep_lines(&text)
                );
            }
            Block::HorizontalRule => {
                let _ = writeln!(
                    self.out,
                    "#block(above: 0.5em, below: 0.5em, line(length: 100%, stroke: 0.75pt + {}))",
                    color(BORDER)
                );
            }
            Block::PageBreak => self.out.push_str("#pagebreak(weak: true)\n"),
            Block::Table { content } => self.table(content, ctx),
            Block::TableRow { .. } | Block::TableCell { .. } | Block::TableHeader { .. } => {
                // Hors d'un tableau (ne devrait pas arriver) : le contenu seul.
                if let Some(children) = children(block) {
                    for b in children {
                        self.block(b, ctx);
                    }
                }
            }
            // Tableau de post-it : une grille de cases de couleur, toutes de
            // la même taille (trois par ligne).
            Block::PostitBoard { content } => {
                let notes: Vec<String> = content
                    .iter()
                    .filter_map(|b| match b {
                        Block::Postit { attrs, content } => Some(format!(
                            "  block(width: 100%, height: 4.2cm, fill: {}, inset: 8pt, radius: 3pt, clip: true, breakable: false, text(size: 0.9em, fill: black, {})),\n",
                            color(tm_model::postits::postit_hex(&attrs.color)),
                            string_keep_lines(&tm_model::postits::postit_text(content))
                        )),
                        _ => None,
                    })
                    .collect();
                if !notes.is_empty() {
                    let _ = writeln!(
                        self.out,
                        "#block(above: 1em, below: 1em, grid(columns: (1fr, 1fr, 1fr), gutter: 10pt,\n{}))",
                        notes.concat()
                    );
                }
            }
            Block::Postit { .. } => {
                // Hors d'un tableau (ne devrait pas arriver) : un tableau d'un seul.
                self.block(
                    &Block::PostitBoard {
                        content: vec![block.clone()],
                    },
                    ctx,
                );
            }
            Block::TabTitle { attrs } => {
                self.tab_title(attrs.level.saturating_sub(1), &attrs.title, None)
            }
            Block::Image { attrs } => self.image(&attrs.src, attrs.width),
            Block::TableOfContents => self.table_of_contents(),
        }
    }

    /// Un paragraphe ou un titre. `explicit` : le style donne sa couleur
    /// (noir par défaut), sinon la couleur est héritée (texte normal).
    #[allow(clippy::too_many_arguments)]
    fn paragraph(
        &mut self,
        style: &ParagraphStyle,
        attrs: &BlockStyle,
        content: &[Inline],
        ctx: &Ctx,
        heading: Option<u8>,
        explicit: bool,
        label: Option<String>,
    ) {
        let (above, below) = if ctx.in_cell {
            (0.0, 0.0)
        } else {
            (style.space_before, style.space_after)
        };
        let lh = attrs
            .line_height
            .as_deref()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(style.line_height);
        let align = attrs
            .text_align
            .clone()
            .or_else(|| style.text_align.clone())
            .unwrap_or_else(|| "left".into());
        // Retraits (en cm), comme la règle CSS de stylesheet.ts.
        let mut left = match attrs.indent {
            Some(n) if n > 0 => n as f64 * INDENT_STEP_CM,
            _ => style.indent_left.unwrap_or(0.0),
        };
        let right = style.indent_right.unwrap_or(0.0);
        let mut first = style.first_line_indent.unwrap_or(0.0);
        let mut hanging = 0.0;
        if first < 0.0 {
            // Retrait suspendu : la première ligne déborde à gauche.
            hanging = -first;
            if attrs.indent.unwrap_or(0) == 0 && style.indent_left.is_none() {
                // padding-left = retrait : la première ligne reste à 0.
            } else {
                left = (left - hanging).max(0.0);
            }
            first = 0.0;
        }
        let chars: usize = content
            .iter()
            .map(|i| match i {
                Inline::Text { text, .. } => text.chars().count(),
                _ => 1,
            })
            .sum();
        let breakable = chars > UNBREAKABLE_MAX_CHARS;
        // Un titre reste sur la même page que le paragraphe qui le suit.
        let sticky = heading.is_some();
        let _ = write!(
            self.out,
            "#tm-p(above: {}pt, below: {}pt, ml: {}cm, mr: {}cm, first: {}cm, hanging: {}cm, al: {}, lh: {}, breakable: {breakable}, sticky: {sticky})[",
            num(above),
            num(below),
            num(left),
            num(right),
            num(first),
            num(hanging),
            string(&align),
            num(lh),
        );
        let fill = if explicit {
            style.color.clone().unwrap_or_else(|| "#000000".into())
        } else {
            style.color.clone().unwrap_or_else(|| ctx.fill.clone())
        };
        let base = CharProps::from_style(self.styles, style, Some(&fill), false);
        // Pour un titre, la mise en forme va dans le titre lui-même, sinon
        // Typst y ajouterait la sienne (gras, plus grand).
        if let Some(level) = heading {
            let _ = write!(
                self.out,
                "#heading(level: {}, outlined: false)[",
                level.max(1)
            );
        }
        let _ = writeln!(self.out, "#set text({})", base.text_args());
        for (name, args) in base.wrappers() {
            let _ = writeln!(self.out, "#show: {name}.with({args})");
        }
        self.inlines(content, base.transform.as_deref());
        if heading.is_some() {
            self.out.push(']');
            if let Some(label) = label {
                let _ = write!(self.out, " <{label}>");
            }
        }
        self.out.push_str("]\n");
    }

    /// Le texte d'un paragraphe : chaque morceau avec sa mise en forme.
    fn inlines(&mut self, content: &[Inline], transform: Option<&str>) {
        let mut word_start = true;
        let empty = content
            .iter()
            .all(|i| matches!(i, Inline::Text { text, .. } if text.is_empty()));
        if empty {
            // Un paragraphe vide garde la hauteur d'une ligne, comme à l'écran.
            self.out.push_str("#\"\\u{200B}\"");
            return;
        }
        for (i, inline) in content.iter().enumerate() {
            match inline {
                Inline::Text { text, marks } => {
                    let mut props = CharProps::from_marks(self.styles, marks);
                    props.link = props.link.take().and_then(|href| self.link_target(&href));
                    let tr = props.transform.as_deref().or(transform);
                    let shown = apply_transform(text, tr, &mut word_start);
                    self.out
                        .push_str(&props.wrap(&format!("#{}", string(&shown))));
                }
                Inline::HardBreak => {
                    self.out.push_str("#linebreak()");
                    word_start = true;
                    if i + 1 == content.len() {
                        // Ligne vide après un retour à la ligne final.
                        self.out.push_str("#\"\\u{200B}\"");
                    }
                }
                Inline::Footnote { attrs } => {
                    let paras: Vec<String> = attrs
                        .content
                        .split('\n')
                        .map(|p| format!("#{}", string(p)))
                        .collect();
                    let _ = write!(self.out, "#footnote[{}]", paras.join("#parbreak()"));
                }
            }
        }
    }

    /// Où mène un lien, en Typst : une adresse, ou l'étiquette du titre visé
    /// par un lien `#…` (aucun lien si ce titre n'existe pas).
    fn link_target(&self, href: &str) -> Option<String> {
        if !href.starts_with('#') {
            return Some(string(href));
        }
        self.anchors
            .iter()
            .find(|(title, _)| links::anchor_matches(href, title))
            .map(|(_, label)| format!("<{label}>"))
    }

    /// Liste à puces (`start` vide) ou numérotée.
    fn list(&mut self, items: &[Block], ctx: &Ctx, start: Option<u32>) {
        let spacing = if ctx.list_depth == 0 && !ctx.in_cell {
            "1em"
        } else {
            "0pt"
        };
        let _ = writeln!(
            self.out,
            "#block(above: {spacing}, below: {spacing}, width: 100%)["
        );
        let inner = Ctx {
            list_depth: ctx.list_depth + 1,
            ..ctx.clone()
        };
        for (i, item) in items.iter().enumerate() {
            let marker = match start {
                Some(s) => format!("#\"{}.\"#h(0.3em)", s as usize + i),
                // Les puces des navigateurs sont un peu plus loin du texte.
                None => match ctx.list_depth {
                    0 => "#\"•\"#h(0.6em)".into(),
                    1 => "#\"◦\"#h(0.6em)".into(),
                    _ => "#\"▪\"#h(0.6em)".into(),
                },
            };
            // Espace sous l'élément : celui de son dernier paragraphe (en CSS,
            // la marge du paragraphe « sort » de l'élément de liste).
            let below = match children(item).and_then(|c| c.last()) {
                Some(Block::Paragraph { .. }) if !ctx.in_cell => self.styles.normal.space_after,
                _ => 0.0,
            };
            let _ = writeln!(
                self.out,
                "#block(below: {}pt, grid(columns: ({}pt, 1fr), align(right)[{marker}], [",
                num(below),
                num(LIST_INDENT_PT)
            );
            if let Some(children) = children(item) {
                for b in children {
                    self.block(b, &inner);
                }
            }
            self.out.push_str("]))\n");
        }
        self.out.push_str("]\n");
    }

    /// Liste de cases à cocher : une case, puis le texte (barré et gris
    /// une fois coché).
    fn task_list(&mut self, items: &[Block], ctx: &Ctx) {
        let spacing = if ctx.list_depth == 0 && !ctx.in_cell {
            "1em"
        } else {
            "0pt"
        };
        let _ = writeln!(
            self.out,
            "#block(above: {spacing}, below: {spacing}, width: 100%, inset: (left: 0.2em))["
        );
        let inner = Ctx {
            list_depth: ctx.list_depth + 1,
            ..ctx.clone()
        };
        for item in items {
            let checked = matches!(item, Block::TaskItem { attrs, .. } if attrs.checked);
            let tick = if checked {
                "#place(center + horizon, text(size: 8pt, fill: white, ..tm-edges(1), \"✓\"))"
                    .to_string()
            } else {
                String::new()
            };
            let fill = if checked {
                color(ACCENT)
            } else {
                "white".into()
            };
            let _ = writeln!(
                self.out,
                "#grid(columns: (auto, 1fr), column-gutter: 0.5em, pad(top: 0.15em, box(width: 9.75pt, height: 9.75pt, radius: 2pt, fill: {fill}, stroke: 0.75pt + {}, baseline: 0pt)[{tick}]), [",
                if checked { color(ACCENT) } else { color("#767676") }
            );
            if checked {
                let _ = writeln!(self.out, "#set text(fill: {})\n#show: strike", color(MUTED));
            }
            let item_ctx = if checked {
                Ctx {
                    fill: MUTED.into(),
                    ..inner.clone()
                }
            } else {
                inner.clone()
            };
            if let Some(children) = children(item) {
                for b in children {
                    self.block(b, &item_ctx);
                }
            }
            self.out.push_str("])\n");
        }
        self.out.push_str("]\n");
    }

    /// Tableau : bordures grises, cellules d'en-tête sur fond gris, en gras.
    fn table(&mut self, rows: &[Block], ctx: &Ctx) {
        let cells_of = |row: &Block| -> Vec<(bool, CellAttrs, Vec<Block>)> {
            match row {
                Block::TableRow { content } => content
                    .iter()
                    .filter_map(|c| match c {
                        Block::TableCell { attrs, content } => {
                            Some((false, attrs.clone(), content.clone()))
                        }
                        Block::TableHeader { attrs, content } => {
                            Some((true, attrs.clone(), content.clone()))
                        }
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            }
        };
        let Some(first) = rows.first() else { return };
        // Largeur des colonnes : celle réglée à la souris, sinon le reste.
        let mut widths: Vec<Option<u32>> = Vec::new();
        for (_, attrs, _) in cells_of(first) {
            for i in 0..attrs.colspan.max(1) as usize {
                widths.push(
                    attrs
                        .colwidth
                        .as_ref()
                        .and_then(|w| w.get(i).copied())
                        .filter(|w| *w > 0),
                );
            }
        }
        if widths.is_empty() {
            return;
        }
        let columns: Vec<String> = widths
            .iter()
            .map(|w| match w {
                Some(px) => format!("{}pt", num(*px as f64 * PT_PER_PX)),
                None => "1fr".into(),
            })
            .collect();
        let _ = writeln!(
            self.out,
            "#block(above: 8pt, below: 8pt, width: 100%)[#table(columns: ({},), stroke: 0.75pt + {}, inset: (x: 4.5pt, y: 3pt), align: left + top,",
            columns.join(", "),
            color(BORDER)
        );
        let inner = Ctx {
            in_cell: true,
            list_depth: 0,
            ..ctx.clone()
        };
        // Première ligne faite de cases d'en-tête : `table.header`, que Typst
        // répète en haut de chaque page où le tableau continue.
        let first_cells = cells_of(first);
        let header_row = !first_cells.is_empty() && first_cells.iter().all(|(h, _, _)| *h);
        for (i, row) in rows.iter().enumerate() {
            let in_header = header_row && i == 0;
            if in_header {
                self.out.push_str("table.header(\n");
            }
            for (header, attrs, content) in cells_of(row) {
                let mut args = vec![
                    format!("colspan: {}", attrs.colspan.max(1)),
                    format!("rowspan: {}", attrs.rowspan.max(1)),
                ];
                if header {
                    args.push(format!("fill: {}", color("#f1f3f4")));
                }
                let _ = write!(self.out, "table.cell({})[", args.join(", "));
                if header {
                    self.out.push_str("#set text(weight: 700)\n");
                }
                for b in &content {
                    self.block(b, &inner);
                }
                self.out.push_str("],\n");
            }
            if in_header {
                self.out.push_str("),\n");
            }
        }
        self.out.push_str(")]\n");
    }

    /// Image : dans le texte, en base64 (`data:image/png;base64,…`).
    fn image(&mut self, src: &str, width: Option<f64>) {
        let Some((mime, data)) = tm_model::images::decode_data_url(src) else {
            return;
        };
        let ext = match mime.as_str() {
            "image/jpeg" | "image/jpg" => "jpg",
            "image/gif" => "gif",
            "image/svg+xml" => "svg",
            "image/webp" => "webp",
            _ => "png",
        };
        let path = format!("images/{}.{ext}", self.files.len() + 1);
        self.files.push((path.clone(), data));
        // Largeur en pixels (comme à l'écran), jamais plus large que la page.
        let natural = match width {
            Some(px) if px > 0.0 => format!("{}pt", num(px * PT_PER_PX)),
            _ => format!("measure(image({})).width * {PT_PER_PX}", string(&path)),
        };
        // Plus haute qu'une page : réduite pour y tenir (sans la déformer).
        let max_h = if self.body_height_pt.is_finite() {
            format!("{}pt", num(self.body_height_pt * 0.98))
        } else {
            "100000pt".into()
        };
        let p = string(&path);
        let _ = writeln!(
            self.out,
            "#block(width: 100%, layout(size => {{ let w = calc.min({natural}, size.width); let m = measure(image({p})); let h = w * (m.height / m.width); if h > {max_h} {{ image({p}, height: {max_h}) }} else {{ image({p}, width: w) }} }}))",
        );
    }

    /// Table des matières : les titres « Titre 1 » à « Titre 3 » de
    /// l'onglet, avec leur numéro de page et un lien vers eux.
    fn table_of_contents(&mut self) {
        let _ = writeln!(
            self.out,
            "#block(above: 0.5em, below: 1em, width: 100%, inset: (y: 1.5pt))["
        );
        self.out
            .push_str("#block(below: 0.4em)[#text(weight: 600)[#\"Table des matières\"]]\n");
        let entries: Vec<(usize, u8, String)> = self
            .toc
            .iter()
            .enumerate()
            .filter(|(_, (level, text))| *level >= 2 && !text.is_empty())
            .map(|(i, (level, text))| (self.toc_offset + i, *level, text.clone()))
            .collect();
        for (n, level, text) in entries {
            let pad = match level {
                3 => "1.5em",
                l if l >= 4 => "3em",
                _ => "0em",
            };
            let _ = writeln!(
                self.out,
                concat!(
                    "#block(above: 1.5pt, below: 1.5pt, inset: (left: {pad}))[#link(<tm-h-{n}>)[#text(fill: {link})[#{text}]]",
                    "#box(width: 1fr, inset: (x: 4pt), repeat(gap: 2pt)[#text(fill: {dots})[.]])",
                    "#context text(fill: {ink}, str(counter(page).at(<tm-h-{n}>).first(){shift}))]"
                ),
                shift = self.page_shift,
                pad = pad,
                n = n,
                link = color(LINK),
                text = string(&text),
                dots = color(BORDER),
                ink = color(INK),
            );
        }
        self.out.push_str("]\n");
    }
}

/// Mise en forme de caractères : celle d'un style, puis celle des marques
/// d'un morceau de texte (gras, lien, couleur…).
#[derive(Default, Clone)]
struct CharProps {
    fonts: Option<String>,
    size: Option<String>,
    weight: Option<u16>,
    italic: Option<bool>,
    fill: Option<String>,
    tracking: Option<f64>,
    underline: Option<Option<String>>,
    strike: Option<Option<String>>,
    highlight: Option<String>,
    smallcaps: bool,
    script: Option<&'static str>,
    /// Adresse brute (`from_marks`), puis cible Typst (`link_target`).
    link: Option<String>,
    /// Lien en étiquette : couleur de fond.
    chip: Option<String>,
    transform: Option<String>,
}

impl CharProps {
    /// `fill` : la couleur à donner au texte (None : héritée).
    fn from_style(
        sheet: &StyleSheet,
        s: &ParagraphStyle,
        fill: Option<&str>,
        character: bool,
    ) -> Self {
        let mut p = CharProps::default();
        // Un style de caractère sans police garde celle du paragraphe.
        if !(character && s.font_family.is_none()) {
            p.fonts = Some(font_list(sheet.font_of(s)));
        }
        let size = if s.vertical_align.is_some() {
            s.font_size * 0.65
        } else {
            s.font_size
        };
        p.size = Some(format!("{}pt", num(size)));
        p.weight = Some(s.weight());
        p.italic = Some(s.italic);
        p.fill = fill.map(str::to_string).or_else(|| s.color.clone());
        p.tracking = s.letter_spacing.filter(|v| *v != 0.0);
        if s.underline {
            p.underline = Some(None);
        }
        if s.strike {
            p.strike = Some(None);
        }
        p.highlight = s.highlight.clone();
        p.smallcaps = s.small_caps;
        p.script = match s.vertical_align.as_deref() {
            Some("super") => Some("super"),
            Some("sub") => Some("sub"),
            _ => None,
        };
        p.transform = s.text_transform.clone();
        p
    }

    /// Le style de caractère `other` par-dessus celui-ci.
    fn merge(&mut self, other: CharProps) {
        macro_rules! take {
            ($($f:ident),*) => { $( if other.$f.is_some() { self.$f = other.$f; } )* };
        }
        take!(
            fonts, size, weight, italic, fill, tracking, underline, strike, highlight, script,
            link, transform
        );
        self.smallcaps |= other.smallcaps;
    }

    /// Dans l'ordre où l'éditeur imbrique les marques : la plus intérieure
    /// l'emporte (une suggestion garde sa couleur dans un lien coloré).
    fn from_marks(sheet: &StyleSheet, marks: &[Mark]) -> Self {
        let mut p = CharProps::default();
        let mut font_weight: Option<u16> = None;
        let mut bold = false;
        let mut link_fill = None;
        let mut style_fill = None;
        let mut char_style: Option<CharProps> = None;
        let mut change: Option<(&'static str, String, String)> = None;
        for mark in marks {
            match mark {
                Mark::Bold => bold = true,
                Mark::Italic => p.italic = Some(true),
                Mark::Underline => p.underline = Some(None),
                Mark::Strike => p.strike = Some(None),
                Mark::Code => {
                    p.fonts = Some(fonts_expr(
                        MONO_FONTS.iter().copied().chain([BUNDLED_SERIF]),
                    ))
                }
                Mark::Link { attrs } => {
                    p.link = Some(attrs.href.clone());
                    match links::chip_color(attrs.chip.as_deref()) {
                        Some(bg) => {
                            link_fill = Some(links::chip_ink(&bg).to_string());
                            p.chip = Some(bg);
                        }
                        None => {
                            link_fill = Some(LINK.to_string());
                            p.underline = Some(None);
                        }
                    }
                }
                Mark::TextStyle { attrs } => {
                    if let Some(f) = attrs
                        .font_family
                        .as_deref()
                        .filter(|f| !f.trim().is_empty())
                    {
                        p.fonts = Some(font_list(Some(first_css_family(f))));
                    }
                    if let Some(size) = attrs.font_size.as_deref().and_then(css_size) {
                        p.size = Some(size);
                    }
                    if let Some(c) = attrs.color.as_deref().filter(|c| css_color(c).is_some()) {
                        style_fill = Some(c.to_string());
                    }
                    if let Some(bg) = attrs
                        .background_color
                        .as_deref()
                        .filter(|c| css_color(c).is_some())
                    {
                        p.highlight = Some(bg.to_string());
                    }
                    if let Some(w) = attrs
                        .font_weight
                        .as_deref()
                        .and_then(|w| w.trim().parse::<u16>().ok())
                    {
                        font_weight = Some(w);
                    }
                }
                Mark::Highlight { attrs } => {
                    p.highlight = Some(
                        attrs
                            .color
                            .clone()
                            .filter(|c| css_color(c).is_some())
                            .unwrap_or_else(|| "#fff3a3".into()),
                    );
                }
                Mark::Subscript => p.script = Some("sub"),
                Mark::Superscript => p.script = Some("super"),
                Mark::CharStyle { attrs } => {
                    if let Some(c) = sheet
                        .custom(&attrs.id)
                        .filter(|c| c.kind == StyleKind::Character)
                    {
                        char_style = Some(CharProps::from_style(sheet, &c.style, None, true));
                    }
                }
                Mark::Insertion { attrs } => {
                    let (fg, bg) = revision_colors(attrs.level, true);
                    change = Some(("ins", fg, bg));
                }
                Mark::Deletion { attrs } => {
                    let (fg, bg) = revision_colors(attrs.level, false);
                    change = Some(("del", fg, bg));
                }
                // Les notes de travail sont retirées avant l'export (pdf.rs).
                Mark::Comment { .. } | Mark::Annotation => {}
            }
        }
        if let Some(w) = font_weight {
            p.weight = Some(w);
        } else if bold {
            p.weight = Some(700);
        }
        p.fill = style_fill.or(link_fill);
        if let Some(cs) = char_style {
            // Graisse et style du style de caractère : seulement s'ils
            // changent quelque chose.
            let mut cs = cs;
            if cs.weight == Some(400) && p.weight.is_some() {
                cs.weight = None;
            }
            if cs.italic == Some(false) && p.italic.is_some() {
                cs.italic = None;
            }
            p.merge(cs);
        }
        if let Some((kind, fg, bg)) = change {
            p.fill = Some(fg.clone());
            p.highlight = Some(bg);
            if kind == "ins" {
                p.underline = Some(Some(fg));
            } else {
                p.strike = Some(Some(fg));
            }
        }
        p
    }

    /// Arguments de `text(…)`.
    fn text_args(&self) -> String {
        let mut args = Vec::new();
        if let Some(f) = &self.fonts {
            args.push(format!("font: {f}"));
        }
        if let Some(s) = &self.size {
            args.push(format!("size: {s}"));
        }
        if let Some(w) = self.weight {
            args.push(format!("weight: {}", w.clamp(100, 900)));
        }
        if let Some(i) = self.italic {
            args.push(format!(
                "style: {}",
                if i { "\"italic\"" } else { "\"normal\"" }
            ));
        }
        if let Some(c) = self.fill.as_deref().and_then(css_color) {
            args.push(format!("fill: {c}"));
        }
        if let Some(t) = self.tracking {
            args.push(format!("tracking: {}pt", num(t)));
        }
        args.join(", ")
    }

    /// Fonctions qui entourent le texte (soulignement, surlignage…) : nom
    /// et arguments.
    fn wrappers(&self) -> Vec<(&'static str, String)> {
        let mut w = Vec::new();
        if let Some(target) = &self.link {
            w.push(("link", target.clone()));
        }
        if let Some(bg) = self.chip.as_deref().and_then(css_color) {
            // Étiquette : fond arrondi, comme à l'écran.
            w.push((
                "box",
                format!("fill: {bg}, inset: (x: 0.3em), outset: (y: 0.2em), radius: 0.25em"),
            ));
        }
        if let Some(bg) = self.highlight.as_deref().and_then(css_color) {
            w.push(("highlight", format!("fill: {bg}")));
        }
        if let Some(stroke) = &self.underline {
            let args = stroke
                .as_deref()
                .and_then(css_color)
                .map(|c| format!("stroke: {c}"));
            w.push(("underline", args.unwrap_or_default()));
        }
        if let Some(stroke) = &self.strike {
            let args = stroke
                .as_deref()
                .and_then(css_color)
                .map(|c| format!("stroke: {c}"));
            w.push(("strike", args.unwrap_or_default()));
        }
        if self.smallcaps {
            w.push(("smallcaps", String::new()));
        }
        match self.script {
            Some("super") => w.push((
                "super",
                "typographic: false, size: 0.83em, baseline: -0.35em".into(),
            )),
            Some("sub") => w.push((
                "sub",
                "typographic: false, size: 0.83em, baseline: 0.2em".into(),
            )),
            _ => {}
        }
        w
    }

    /// `inner` (déjà en Typst) avec cette mise en forme.
    fn wrap(&self, inner: &str) -> String {
        let args = self.text_args();
        let mut out = if args.is_empty() {
            inner.to_string()
        } else {
            format!("#text({args})[{inner}]")
        };
        for (name, args) in self.wrappers().iter().rev() {
            out = format!("#{name}({args})[{out}]");
        }
        out
    }
}

/// Un style de paragraphe créé par l'utilisateur : sans police, il prend
/// celle du texte normal (comme `fontOf` dans stylesheet.ts).
fn resolved_custom(sheet: &StyleSheet, style: &ParagraphStyle) -> ParagraphStyle {
    let mut s = style.clone();
    if s.font_family.is_none() {
        s.font_family = sheet.normal.font_family.clone();
    }
    s
}

/// Couleurs d'une suggestion : vert (ajout) ou rouge (suppression) au
/// niveau 1, puis une couleur par niveau de révision (styles.css).
fn revision_colors(level: Option<u8>, insertion: bool) -> (String, String) {
    let rev = match level {
        Some(2) => Some("#1a56c4"),
        Some(3) => Some("#8430ce"),
        Some(4) => Some("#c26401"),
        Some(5) => Some("#c2185b"),
        _ => None,
    };
    match rev {
        // color-mix(… 9 %) : 9 % de 255 ≈ 0x17.
        Some(c) => (c.to_string(), format!("{c}17")),
        None if insertion => ("#137333".into(), "#34a85314".into()),
        None => ("#c5221f".into(), "#ea43350f".into()),
    }
}

/// Majuscules, minuscules ou « Première Lettre » (text-transform).
fn apply_transform(text: &str, transform: Option<&str>, word_start: &mut bool) -> String {
    let out: String = match transform {
        Some("uppercase") => text.to_uppercase(),
        Some("lowercase") => text.to_lowercase(),
        Some("capitalize") => {
            let mut s = String::new();
            let mut start = *word_start;
            for c in text.chars() {
                if start && c.is_alphanumeric() {
                    s.extend(c.to_uppercase());
                } else {
                    s.push(c);
                }
                start = c.is_whitespace() || c == '-';
            }
            s
        }
        _ => text.to_string(),
    };
    if let Some(c) = text.chars().last() {
        *word_start = c.is_whitespace() || c == '-';
    }
    out
}

/// `"Lexend", Times` → `Lexend` (la première police d'une liste CSS).
fn first_css_family(css: &str) -> &str {
    css.split(',')
        .next()
        .unwrap_or(css)
        .trim()
        .trim_matches(['"', '\''])
}

/// La police demandée, puis Lexend (fournie), puis Libertinus (fournie).
fn font_list(family: Option<&str>) -> String {
    let mut list: Vec<&str> = Vec::new();
    if let Some(f) = family.map(str::trim).filter(|f| !f.is_empty()) {
        list.push(f);
    }
    list.push(BUNDLED_DEFAULT);
    list.push(BUNDLED_SERIF);
    fonts_expr(list)
}

fn fonts_expr<'b>(names: impl IntoIterator<Item = &'b str>) -> String {
    let mut seen: Vec<String> = Vec::new();
    for n in names {
        if !seen.iter().any(|s| s.eq_ignore_ascii_case(n)) {
            seen.push(n.to_string());
        }
    }
    let items: Vec<String> = seen.iter().map(|s| string(s)).collect();
    format!("({},)", items.join(", "))
}

/// Taille CSS (`14pt`, `18px`) → taille Typst en points.
fn css_size(css: &str) -> Option<String> {
    let css = css.trim();
    let (value, factor) = match css.strip_suffix("pt") {
        Some(v) => (v, 1.0),
        None => (css.strip_suffix("px")?, PT_PER_PX),
    };
    let v: f64 = value.trim().parse().ok()?;
    (v > 0.0 && v < 1000.0).then(|| format!("{}pt", num(v * factor)))
}

/// Couleur CSS (`#abc`, `#aabbcc`, `#aabbccdd`, `rgb(…)`, `rgba(…)`) →
/// couleur Typst. `None` si elle n'est pas reconnue.
fn css_color(css: &str) -> Option<String> {
    let c = css.trim();
    if let Some(hex) = c.strip_prefix('#') {
        let ok = matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|ch| ch.is_ascii_hexdigit());
        return ok.then(|| format!("rgb(\"#{hex}\")"));
    }
    let inner = c
        .strip_prefix("rgba(")
        .or_else(|| c.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner
        .split(|ch: char| ch == ',' || ch == '/' || ch.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let channel = |p: &str| -> Option<u8> {
        if let Some(pc) = p.strip_suffix('%') {
            Some((pc.parse::<f64>().ok()?.clamp(0.0, 100.0) * 2.55).round() as u8)
        } else {
            Some(p.parse::<f64>().ok()?.clamp(0.0, 255.0).round() as u8)
        }
    };
    let (r, g, b) = (channel(parts[0])?, channel(parts[1])?, channel(parts[2])?);
    let a = match parts.get(3) {
        Some(p) => {
            if let Some(pc) = p.strip_suffix('%') {
                (pc.parse::<f64>().ok()?.clamp(0.0, 100.0) * 2.55).round() as u8
            } else {
                (p.parse::<f64>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8
            }
        }
        None => 255,
    };
    Some(format!("rgb(\"#{r:02x}{g:02x}{b:02x}{a:02x}\")"))
}

fn color(css: &str) -> String {
    css_color(css).unwrap_or_else(|| "black".into())
}

/// Texte entre guillemets, pour Typst.
fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' | '\r' => out.push(' '),
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Comme [`string`], en gardant les retours à la ligne (code).
fn string_keep_lines(s: &str) -> String {
    let lines: Vec<String> = s
        .split('\n')
        .map(|l| {
            let q = string(l);
            q[1..q.len() - 1].to_string()
        })
        .collect();
    format!("\"{}\"", lines.join("\\n"))
}

/// Une ligne d'en-tête : vide, elle garde sa hauteur.
fn text_or_space(line: &str) -> String {
    if line.trim().is_empty() {
        "#\"\\u{200B}\"".into()
    } else {
        format!("#{}", string(line))
    }
}

/// Nombre court pour Typst (`12`, `1.5`, `0.35`).
fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echappe_le_texte() {
        assert_eq!(string(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        assert_eq!(string("#set page(width: 1pt)"), "\"#set page(width: 1pt)\"");
    }

    #[test]
    fn couleurs_css() {
        assert_eq!(css_color("#c0392b").as_deref(), Some("rgb(\"#c0392b\")"));
        assert_eq!(
            css_color("rgb(255, 0, 0)").as_deref(),
            Some("rgb(\"#ff0000ff\")")
        );
        assert_eq!(
            css_color("rgba(0,0,0,0.5)").as_deref(),
            Some("rgb(\"#00000080\")")
        );
        assert_eq!(css_color("var(--x)"), None);
        assert_eq!(css_color("#zzz"), None);
    }

    #[test]
    fn tailles_css() {
        assert_eq!(css_size("14pt").as_deref(), Some("14pt"));
        assert_eq!(css_size("16px").as_deref(), Some("12pt"));
        assert_eq!(css_size("large"), None);
    }

    #[test]
    fn majuscules_aux_mots() {
        let mut start = true;
        assert_eq!(
            apply_transform("le petit-chat", Some("capitalize"), &mut start),
            "Le Petit-Chat"
        );
        assert_eq!(apply_transform("é", Some("uppercase"), &mut start), "É");
    }

    #[test]
    fn nombres_courts() {
        assert_eq!(num(12.0), "12");
        assert_eq!(num(1.25), "1.25");
        assert_eq!(num(-0.0001), "0");
    }
}
