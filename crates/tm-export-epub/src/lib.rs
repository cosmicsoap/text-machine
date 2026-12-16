//! Export EPUB de Text Machine : un livre numérique, à lire sur liseuse
//! (Kobo, Kindle via « Envoyer vers Kindle », Apple Livres…).
//!
//! Un fichier EPUB est un .zip qui contient de petites pages web (XHTML),
//! une feuille de style, les images, et deux fichiers qui décrivent le
//! livre : `content.opf` (titre, auteur, liste des fichiers, ordre de
//! lecture) et la table des matières (`nav.xhtml`, plus `toc.ncx` pour les
//! anciennes liseuses).
//!
//! Comment le livre est découpé :
//! - chaque onglet du document commence un nouveau fichier (un chapitre),
//!   avec son titre en tête (sauf s'il n'y a qu'un onglet) ;
//! - un « Titre » ou un « Titre 1 » commence aussi un nouveau fichier, de
//!   même qu'un saut de page ;
//! - la table des matières de la liseuse liste les onglets et les titres
//!   (jusqu'à « Titre 2 »).
//!
//! Ce qui change par rapport à l'écran : les suggestions sont montrées
//! acceptées (texte ajouté gardé, texte supprimé retiré), les commentaires
//! disparaissent, les notes de bas de page deviennent des notes « pop-up »
//! (sur les liseuses qui savent le faire), les liens vers d'autres fichiers
//! de l'ordinateur deviennent du texte simple. Les polices ne sont pas
//! imposées : la liseuse garde celle choisie par le lecteur.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write};

use base64::Engine;
use tm_model::{links, postits, Block, Inline, Mark, StyleSheet, Tab};
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

/// Ce qu'on sait du livre (demandé avant l'export).
pub struct Livre<'a> {
    pub titre: &'a str,
    /// Auteur ; vide : pas d'auteur.
    pub auteur: &'a str,
    /// Code de langue, par exemple `fr`.
    pub langue: &'a str,
    /// Identifiant unique du livre (`urn:uuid:…`), voir [`identifiant`].
    pub identifiant: &'a str,
    /// Date de l'export, `AAAA-MM-JJTHH:MM:SSZ`, voir [`maintenant`].
    pub date: &'a str,
}

/// Langage de bloc de code des propriétés d'un fichier Markdown (« front
/// matter ») : elles ne vont pas dans le livre.
const FRONT_MATTER: &str = "front-matter";

/// Le livre, prêt à écrire dans un fichier .epub.
pub fn export(tabs: &[Tab], styles: &StyleSheet, livre: &Livre) -> Result<Vec<u8>, String> {
    let sections = sections(tabs);
    let cibles = cibles(&sections);
    let mut images = Images::default();
    let mut notes = 0;
    let mut pages = Vec::new();
    for (n, section) in sections.iter().enumerate() {
        let mut page = Page {
            cibles: &cibles,
            section: n,
            images: &mut images,
            notes: &mut notes,
            corps: String::new(),
            bas: String::new(),
            titres_vus: 0,
        };
        page.section(section);
        pages.push(xhtml(
            livre,
            &section_titre(section, livre),
            &page.corps,
            &page.bas,
        ));
    }

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stocke = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let comprime = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let erreur = |e: zip::result::ZipError| format!("EPUB : {e}");
    // Le type du fichier, en premier et non compressé (exigé par la norme).
    zip.start_file("mimetype", stocke).map_err(erreur)?;
    zip.write_all(b"application/epub+zip")
        .map_err(|e| e.to_string())?;
    let mut fichier = |nom: &str, contenu: &[u8]| -> Result<(), String> {
        zip.start_file(nom, comprime).map_err(erreur)?;
        zip.write_all(contenu).map_err(|e| e.to_string())
    };
    fichier("META-INF/container.xml", CONTAINER.as_bytes())?;
    fichier("OEBPS/style.css", feuille_de_style(styles).as_bytes())?;
    for (n, page) in pages.iter().enumerate() {
        fichier(&format!("OEBPS/{}", nom_de_page(n)), page.as_bytes())?;
    }
    for image in &images.liste {
        fichier(&format!("OEBPS/{}", image.nom), &image.octets)?;
    }
    let entrees = table_des_matieres(&cibles, livre);
    fichier("OEBPS/nav.xhtml", nav(livre, &entrees).as_bytes())?;
    fichier("OEBPS/toc.ncx", ncx(livre, &entrees).as_bytes())?;
    fichier(
        "OEBPS/content.opf",
        opf(livre, pages.len(), &images).as_bytes(),
    )?;
    drop(fichier);
    Ok(zip.finish().map_err(erreur)?.into_inner())
}

// --- Découpage en fichiers ------------------------------------------------

/// Un fichier du livre : le titre d'onglet qui l'ouvre (niveau, texte),
/// puis ses blocs.
struct Section<'a> {
    onglet: Option<(u8, &'a str)>,
    blocs: Vec<&'a Block>,
}

fn sections(tabs: &[Tab]) -> Vec<Section<'_>> {
    fn compter(tabs: &[Tab]) -> usize {
        tabs.iter().map(|t| 1 + compter(&t.children)).sum()
    }
    let plusieurs = compter(tabs) > 1;
    let mut out: Vec<Section> = Vec::new();
    fn parcourir<'a>(tabs: &'a [Tab], niveau: u8, plusieurs: bool, out: &mut Vec<Section<'a>>) {
        for tab in tabs {
            out.push(Section {
                onglet: plusieurs.then_some((niveau.min(3), tab.title.as_str())),
                blocs: Vec::new(),
            });
            for bloc in &tab.document.content {
                let coupe = match bloc {
                    Block::PageBreak => {
                        out.push(Section {
                            onglet: None,
                            blocs: Vec::new(),
                        });
                        continue;
                    }
                    Block::Heading { attrs, .. } => attrs.level <= 2,
                    _ => false,
                };
                let courante = out.last_mut().expect("une section");
                if coupe
                    && (courante.onglet.is_some() || courante.blocs.iter().any(|b| a_du_contenu(b)))
                {
                    // Sauf juste après le titre d'onglet : le titre reste avec lui.
                    let juste_apres_onglet = courante.onglet.is_some()
                        && !courante.blocs.iter().any(|b| a_du_contenu(b));
                    if !juste_apres_onglet {
                        out.push(Section {
                            onglet: None,
                            blocs: Vec::new(),
                        });
                    }
                }
                out.last_mut().expect("une section").blocs.push(bloc);
            }
            parcourir(&tab.children, niveau + 1, plusieurs, out);
        }
    }
    parcourir(tabs, 1, plusieurs, &mut out);
    // Les fichiers vides (deux sauts de page de suite…) ne servent à rien.
    out.retain(|s| s.onglet.is_some() || s.blocs.iter().any(|b| a_du_contenu(b)));
    if out.is_empty() {
        out.push(Section {
            onglet: None,
            blocs: Vec::new(),
        });
    }
    out
}

/// Le bloc montre-t-il quelque chose ? (Un paragraphe vide, non.)
fn a_du_contenu(bloc: &Block) -> bool {
    match bloc {
        Block::Paragraph { content, .. } => !content.is_empty(),
        Block::CodeBlock { attrs, .. } => attrs.language.as_deref() != Some(FRONT_MATTER),
        Block::TabTitle { .. } | Block::PageBreak => false,
        _ => true,
    }
}

fn nom_de_page(n: usize) -> String {
    format!("texte-{:03}.xhtml", n + 1)
}

/// Le titre d'un fichier (pour la barre de la liseuse) : l'onglet, sinon le
/// premier titre, sinon le titre du livre.
fn section_titre(section: &Section, livre: &Livre) -> String {
    if let Some((_, titre)) = section.onglet {
        return titre.to_string();
    }
    section
        .blocs
        .iter()
        .find_map(|b| match b {
            Block::Heading { content, .. } => Some(texte_simple(content)),
            _ => None,
        })
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| livre.titre.to_string())
}

// --- Titres, ancres et liens -------------------------------------------------

/// Un endroit où l'on peut arriver : un titre d'onglet ou de paragraphe.
struct Cible {
    section: usize,
    id: String,
    titre: String,
    /// Niveau dans la table des matières (1 = premier niveau).
    niveau: u8,
    /// Faut-il le montrer dans la table des matières ?
    sommaire: bool,
}

/// Tous les titres du livre, dans l'ordre (les identifiants `t1`, `t2`… sont
/// donnés dans le même ordre au moment d'écrire les pages).
fn cibles(sections: &[Section]) -> Vec<Cible> {
    let mut out = Vec::new();
    let mut niveau_onglet = 0;
    for (n, section) in sections.iter().enumerate() {
        if let Some((niveau, titre)) = section.onglet {
            niveau_onglet = niveau;
            out.push(Cible {
                section: n,
                id: format!("t{}", out.len() + 1),
                titre: titre.to_string(),
                niveau,
                sommaire: true,
            });
        }
        for bloc in &section.blocs {
            visiter_titres(bloc, &mut |niveau, contenu| {
                let titre = texte_simple(contenu).trim().to_string();
                out.push(Cible {
                    section: n,
                    id: format!("t{}", out.len() + 1),
                    sommaire: niveau <= 3 && !titre.is_empty(),
                    titre,
                    niveau: niveau_onglet + niveau,
                });
            });
        }
    }
    out
}

fn visiter_titres<'a>(bloc: &'a Block, f: &mut impl FnMut(u8, &'a [Inline])) {
    match bloc {
        Block::Heading { attrs, content } => f(attrs.level, content),
        // Même parcours que l'écriture des pages (Page::bloc).
        Block::Blockquote { content }
        | Block::BulletList { content }
        | Block::OrderedList { content, .. }
        | Block::ListItem { content }
        | Block::TaskList { content }
        | Block::TaskItem { content, .. }
        | Block::Table { content }
        | Block::TableRow { content }
        | Block::TableCell { content, .. }
        | Block::TableHeader { content, .. }
        | Block::PostitBoard { content } => content.iter().for_each(|b| visiter_titres(b, f)),
        _ => {}
    }
}

/// L'adresse d'un lien dans le livre, ou `None` s'il n'y mène nulle part
/// (fichier de l'ordinateur, titre introuvable) : il devient du texte simple.
fn adresse(href: &str, cibles: &[Cible], section: usize) -> Option<String> {
    let bas = href.to_ascii_lowercase();
    if bas.starts_with("http://") || bas.starts_with("https://") || bas.starts_with("mailto:") {
        return Some(href.to_string());
    }
    if href.starts_with('#') {
        let cible = cibles
            .iter()
            .find(|c| links::anchor_matches(href, &c.titre))?;
        return Some(if cible.section == section {
            format!("#{}", cible.id)
        } else {
            format!("{}#{}", nom_de_page(cible.section), cible.id)
        });
    }
    None
}

// --- Images -----------------------------------------------------------------

struct Image {
    nom: String,
    media: &'static str,
    octets: Vec<u8>,
}

#[derive(Default)]
struct Images {
    liste: Vec<Image>,
    deja: HashMap<String, usize>,
}

impl Images {
    /// L'image d'une adresse `data:` mise dans le livre ; `None` pour une
    /// image venue d'Internet ou illisible (un livre doit tout contenir).
    fn ajouter(&mut self, src: &str) -> Option<String> {
        if let Some(&n) = self.deja.get(src) {
            return Some(self.liste[n].nom.clone());
        }
        let reste = src.strip_prefix("data:")?;
        let (entete, donnees) = reste.split_once(',')?;
        let (media, ext) = match entete.split(';').next()? {
            "image/png" => ("image/png", "png"),
            "image/jpeg" | "image/jpg" => ("image/jpeg", "jpg"),
            "image/gif" => ("image/gif", "gif"),
            "image/webp" => ("image/webp", "webp"),
            "image/svg+xml" => ("image/svg+xml", "svg"),
            _ => return None,
        };
        let octets = if entete.ends_with(";base64") {
            base64::engine::general_purpose::STANDARD
                .decode(donnees.trim())
                .ok()?
        } else {
            links::percent_decode(donnees).into_bytes()
        };
        let nom = format!("images/image-{:03}.{ext}", self.liste.len() + 1);
        self.deja.insert(src.to_string(), self.liste.len());
        self.liste.push(Image {
            nom: nom.clone(),
            media,
            octets,
        });
        Some(nom)
    }
}

// --- Écriture d'une page ----------------------------------------------------

struct Page<'a> {
    cibles: &'a [Cible],
    section: usize,
    images: &'a mut Images,
    /// Notes déjà numérotées dans tout le livre.
    notes: &'a mut usize,
    corps: String,
    /// Les notes de bas de page de ce fichier.
    bas: String,
    titres_vus: usize,
}

impl Page<'_> {
    fn section(&mut self, section: &Section) {
        if let Some((niveau, titre)) = section.onglet {
            let id = self.prochain_id();
            let _ = writeln!(
                self.corps,
                "<h{niveau} class=\"onglet\" id=\"{id}\">{}</h{niveau}>",
                echapper(titre)
            );
        }
        for bloc in &section.blocs {
            self.bloc(bloc);
        }
    }

    /// L'identifiant du prochain titre (même ordre que [`cibles`]).
    fn prochain_id(&mut self) -> String {
        let premier = self
            .cibles
            .iter()
            .position(|c| c.section == self.section)
            .unwrap_or(0);
        let cible =
            &self.cibles[(premier + self.titres_vus).min(self.cibles.len().saturating_sub(1))];
        self.titres_vus += 1;
        cible.id.clone()
    }

    fn bloc(&mut self, bloc: &Block) {
        match bloc {
            Block::Paragraph { attrs, content } => {
                let mut classes = Vec::new();
                if let Some(id) = &attrs.custom_style {
                    classes.push(classe_de_style(id));
                }
                let mut style = String::new();
                if let Some(a) = alignement(attrs.text_align.as_deref()) {
                    let _ = write!(style, "text-align: {a};");
                }
                if let Some(n) = attrs.indent.filter(|n| *n > 0) {
                    let _ = write!(style, "margin-left: {}em;", u32::from(n) * 2);
                }
                self.corps.push_str("<p");
                if !classes.is_empty() {
                    let _ = write!(self.corps, " class=\"{}\"", classes.join(" "));
                }
                if !style.is_empty() {
                    let _ = write!(self.corps, " style=\"{style}\"");
                }
                self.corps.push('>');
                if content.is_empty() {
                    // Un paragraphe vide garde sa place (une ligne blanche).
                    self.corps.push_str("<br />");
                } else {
                    self.lignes(content);
                }
                self.corps.push_str("</p>\n");
            }
            Block::Heading { attrs, content } => {
                let niveau = attrs.level.clamp(1, 6);
                let id = self.prochain_id();
                let style = alignement(attrs.style.text_align.as_deref())
                    .map(|a| format!(" style=\"text-align: {a};\""))
                    .unwrap_or_default();
                let _ = write!(self.corps, "<h{niveau} id=\"{id}\"{style}>");
                self.lignes(content);
                let _ = writeln!(self.corps, "</h{niveau}>");
            }
            Block::Blockquote { content } => {
                self.enveloppe("<blockquote>", content, "</blockquote>")
            }
            Block::BulletList { content } => self.enveloppe("<ul>", content, "</ul>"),
            Block::OrderedList { attrs, content } => {
                let debut = if attrs.start != 1 {
                    format!("<ol start=\"{}\">", attrs.start)
                } else {
                    "<ol>".into()
                };
                self.enveloppe(&debut, content, "</ol>");
            }
            Block::ListItem { content } => self.enveloppe("<li>", content, "</li>"),
            Block::TaskList { content } => self.enveloppe("<ul class=\"cases\">", content, "</ul>"),
            Block::TaskItem { attrs, content } => {
                let case = if attrs.checked { "☑" } else { "☐" };
                let _ = write!(self.corps, "<li><span class=\"case\">{case}</span>");
                self.blocs(content);
                self.corps.push_str("</li>\n");
            }
            Block::CodeBlock { attrs, content } => {
                if attrs.language.as_deref() == Some(FRONT_MATTER) {
                    return;
                }
                self.corps.push_str("<pre><code>");
                for inline in content {
                    match inline {
                        Inline::Text { text, .. } => self.corps.push_str(&echapper(text)),
                        Inline::HardBreak => self.corps.push('\n'),
                        Inline::Footnote { .. } => {}
                    }
                }
                self.corps.push_str("</code></pre>\n");
            }
            Block::HorizontalRule => self.corps.push_str("<hr />\n"),
            Block::PageBreak | Block::TabTitle { .. } | Block::TableOfContents => {}
            Block::Table { content } => self.enveloppe("<table>", content, "</table>"),
            Block::TableRow { content } => self.enveloppe("<tr>", content, "</tr>"),
            Block::TableCell { attrs, content } | Block::TableHeader { attrs, content } => {
                let balise = if matches!(bloc, Block::TableHeader { .. }) {
                    "th"
                } else {
                    "td"
                };
                let mut ouverture = format!("<{balise}");
                if attrs.colspan > 1 {
                    let _ = write!(ouverture, " colspan=\"{}\"", attrs.colspan);
                }
                if attrs.rowspan > 1 {
                    let _ = write!(ouverture, " rowspan=\"{}\"", attrs.rowspan);
                }
                if let Some(a) = alignement(attrs.align.as_deref()) {
                    let _ = write!(ouverture, " style=\"text-align: {a};\"");
                }
                ouverture.push('>');
                self.enveloppe(&ouverture, content, &format!("</{balise}>"));
            }
            Block::Image { attrs } => {
                let Some(nom) = self.images.ajouter(&attrs.src) else {
                    return;
                };
                let alt = attrs.alt.as_deref().unwrap_or("");
                let largeur = attrs
                    .width
                    .filter(|w| *w > 0.0)
                    // Largeur à l'écran (en pixels, page d'environ 600 px) → part de la page.
                    .map(|w| {
                        format!(
                            " style=\"width: {}%;\"",
                            ((w / 6.0).round() as u32).clamp(5, 100)
                        )
                    })
                    .unwrap_or_default();
                let _ = writeln!(
                    self.corps,
                    "<div class=\"image\"><img src=\"{nom}\" alt=\"{}\"{largeur} /></div>",
                    echapper(alt)
                );
            }
            Block::PostitBoard { content } => {
                self.enveloppe("<div class=\"postits\">", content, "</div>")
            }
            Block::Postit { attrs, content } => {
                let _ = write!(
                    self.corps,
                    "<div class=\"postit\" style=\"background-color: {};\"><p>",
                    postits::postit_hex(&attrs.color)
                );
                self.lignes(content);
                self.corps.push_str("</p></div>\n");
            }
        }
    }

    fn blocs(&mut self, blocs: &[Block]) {
        for bloc in blocs {
            self.bloc(bloc);
        }
    }

    fn enveloppe(&mut self, debut: &str, blocs: &[Block], fin: &str) {
        self.corps.push_str(debut);
        self.corps.push('\n');
        self.blocs(blocs);
        self.corps.push_str(fin);
        self.corps.push('\n');
    }

    /// Le texte d'un paragraphe, avec sa mise en forme.
    fn lignes(&mut self, content: &[Inline]) {
        for inline in content {
            match inline {
                Inline::Text { text, marks } => self.texte(text, marks),
                Inline::HardBreak => self.corps.push_str("<br />"),
                Inline::Footnote { attrs } => {
                    *self.notes += 1;
                    let n = *self.notes;
                    let _ = write!(
                        self.corps,
                        "<a epub:type=\"noteref\" class=\"appel\" id=\"appel-{n}\" href=\"#note-{n}\"><sup>{n}</sup></a>"
                    );
                    let _ = write!(
                        self.bas,
                        "<aside epub:type=\"footnote\" class=\"note\" id=\"note-{n}\">"
                    );
                    for (i, para) in attrs.content.split('\n').enumerate() {
                        self.bas.push_str("<p>");
                        if i == 0 {
                            let _ = write!(self.bas, "<a href=\"#appel-{n}\">{n}.</a> ");
                        }
                        self.bas.push_str(&echapper(para));
                        self.bas.push_str("</p>");
                    }
                    self.bas.push_str("</aside>\n");
                }
            }
        }
    }

    fn texte(&mut self, text: &str, marks: &[Mark]) {
        // Suggestion de suppression : le livre montre le texte final.
        if marks.iter().any(|m| matches!(m, Mark::Deletion { .. })) {
            return;
        }
        let mut avant = String::new();
        let mut apres: Vec<&'static str> = Vec::new();
        let mut ouvrir = |debut: String, fin: &'static str| {
            avant.push_str(&debut);
            apres.push(fin);
        };
        for mark in marks {
            match mark {
                Mark::Link { attrs } => {
                    if let Some(href) = adresse(&attrs.href, self.cibles, self.section) {
                        let etiquette = links::chip_color(attrs.chip.as_deref())
                            .map(|c| format!(" class=\"etiquette\" style=\"background-color: {c}; color: {};\"", links::chip_ink(&c)))
                            .unwrap_or_default();
                        ouvrir(
                            format!("<a href=\"{}\"{etiquette}>", echapper(&href)),
                            "</a>",
                        );
                    }
                }
                Mark::Bold => ouvrir("<strong>".into(), "</strong>"),
                Mark::Italic => ouvrir("<em>".into(), "</em>"),
                Mark::Underline => ouvrir("<span class=\"souligne\">".into(), "</span>"),
                Mark::Strike => ouvrir("<s>".into(), "</s>"),
                Mark::Code => ouvrir("<code>".into(), "</code>"),
                Mark::Subscript => ouvrir("<sub>".into(), "</sub>"),
                Mark::Superscript => ouvrir("<sup>".into(), "</sup>"),
                Mark::CharStyle { attrs } => ouvrir(
                    format!("<span class=\"{}\">", classe_de_style(&attrs.id)),
                    "</span>",
                ),
                Mark::Highlight { attrs } => {
                    if let Some(c) = couleur(attrs.color.as_deref()) {
                        ouvrir(
                            format!("<span style=\"background-color: {c};\">"),
                            "</span>",
                        );
                    }
                }
                Mark::TextStyle { attrs } => {
                    let mut style = String::new();
                    if let Some(c) = couleur(attrs.color.as_deref()) {
                        let _ = write!(style, "color: {c};");
                    }
                    if let Some(c) = couleur(attrs.background_color.as_deref()) {
                        let _ = write!(style, "background-color: {c};");
                    }
                    if let Some(w) = attrs
                        .font_weight
                        .as_deref()
                        .and_then(|w| w.parse::<u16>().ok())
                    {
                        let _ = write!(style, "font-weight: {};", w.clamp(100, 900));
                    }
                    if !style.is_empty() {
                        ouvrir(format!("<span style=\"{style}\">"), "</span>");
                    }
                }
                Mark::Insertion { .. }
                | Mark::Deletion { .. }
                | Mark::Comment { .. }
                | Mark::Annotation => {}
            }
        }
        self.corps.push_str(&avant);
        self.corps.push_str(&echapper(text));
        for fin in apres.iter().rev() {
            self.corps.push_str(fin);
        }
    }
}

// --- Petits outils ----------------------------------------------------------

fn echapper(texte: &str) -> String {
    let mut out = String::with_capacity(texte.len());
    for c in texte.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Caractères interdits en XML (sauf tabulation et retours).
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

fn texte_simple(content: &[Inline]) -> String {
    content
        .iter()
        .map(|i| match i {
            Inline::Text { text, marks }
                if !marks.iter().any(|m| matches!(m, Mark::Deletion { .. })) =>
            {
                text.as_str()
            }
            Inline::HardBreak => " ",
            _ => "",
        })
        .collect()
}

fn alignement(valeur: Option<&str>) -> Option<&'static str> {
    match valeur? {
        "left" => Some("left"),
        "center" => Some("center"),
        "right" => Some("right"),
        "justify" => Some("justify"),
        _ => None,
    }
}

/// Une couleur `#rrggbb` (ou `#rgb`), seulement : rien d'autre ne va dans le CSS.
fn couleur(valeur: Option<&str>) -> Option<String> {
    let v = valeur?.trim();
    let hex = v.strip_prefix('#')?;
    (matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| v.to_lowercase())
}

/// Nom de classe CSS d'un style créé par l'utilisateur.
fn classe_de_style(id: &str) -> String {
    let propre: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("style-{propre}")
}

/// L'identifiant d'un nouveau livre (`urn:uuid:…`), différent à chaque export.
pub fn identifiant(graine: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let temps = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let morceau = |sel: u8| {
        let mut h = DefaultHasher::new();
        (graine, temps, sel).hash(&mut h);
        h.finish()
    };
    let (a, b) = (morceau(1), morceau(2));
    format!(
        "urn:uuid:{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0x0fff,
        0x8000 | (b >> 48) & 0x3fff,
        b & 0xffff_ffff_ffff
    )
}

/// La date et l'heure (UTC) au format des livres numériques.
pub fn maintenant() -> String {
    let secondes = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    date_iso(secondes)
}

fn date_iso(secondes: u64) -> String {
    let jours = (secondes / 86_400) as i64;
    let reste = secondes % 86_400;
    // Jour → date (algorithme de Howard Hinnant).
    let z = jours + 719_468;
    let ere = z.div_euclid(146_097);
    let doe = z - ere * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let jour = doy - (153 * mp + 2) / 5 + 1;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 };
    let annee = yoe + ere * 400 + i64::from(mois <= 2);
    format!(
        "{annee:04}-{mois:02}-{jour:02}T{:02}:{:02}:{:02}Z",
        reste / 3600,
        reste % 3600 / 60,
        reste % 60
    )
}

// --- Les fichiers qui décrivent le livre ------------------------------------

const CONTAINER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

fn xhtml(livre: &Livre, titre: &str, corps: &str, notes: &str) -> String {
    let langue = echapper(livre.langue);
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!("<section class=\"notes\" epub:type=\"footnotes\">\n<hr />\n{notes}</section>\n")
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"{langue}\" xml:lang=\"{langue}\">\n\
         <head>\n<meta charset=\"UTF-8\" />\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\" />\n</head>\n\
         <body>\n{corps}{notes}</body>\n</html>\n",
        echapper(titre)
    )
}

/// Une ligne de la table des matières.
struct Entree {
    niveau: u8,
    titre: String,
    href: String,
}

fn table_des_matieres(cibles: &[Cible], livre: &Livre) -> Vec<Entree> {
    let mut entrees: Vec<Entree> = cibles
        .iter()
        .filter(|c| c.sommaire)
        .map(|c| Entree {
            niveau: c.niveau.max(1),
            titre: c.titre.clone(),
            href: format!("{}#{}", nom_de_page(c.section), c.id),
        })
        .collect();
    // Pas un seul titre : une entrée vers le début du livre.
    if entrees.is_empty() {
        entrees.push(Entree {
            niveau: 1,
            titre: livre.titre.to_string(),
            href: nom_de_page(0),
        });
    }
    // Profondeur dans la table : le nombre de titres « au-dessus » encore
    // ouverts, plus un. Ainsi on ne saute jamais un niveau (un « Titre 1 »
    // sans « Titre » au-dessus reste au premier niveau).
    let mut ouverts: Vec<u8> = Vec::new();
    for e in &mut entrees {
        while ouverts.last().is_some_and(|&n| n >= e.niveau) {
            ouverts.pop();
        }
        ouverts.push(e.niveau);
        e.niveau = ouverts.len() as u8;
    }
    entrees
}

fn nav(livre: &Livre, entrees: &[Entree]) -> String {
    let mut liste = String::new();
    let mut profondeur = 0u8;
    for e in entrees {
        if e.niveau > profondeur {
            liste.push_str("\n<ol>");
            profondeur += 1;
        } else {
            liste.push_str("</li>");
            while profondeur > e.niveau {
                liste.push_str("</ol></li>");
                profondeur -= 1;
            }
        }
        let _ = write!(
            liste,
            "\n<li><a href=\"{}\">{}</a>",
            echapper(&e.href),
            echapper(&e.titre)
        );
    }
    while profondeur > 0 {
        liste.push_str("</li></ol>");
        profondeur -= 1;
    }
    let langue = echapper(livre.langue);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"{langue}\" xml:lang=\"{langue}\">\n\
         <head>\n<meta charset=\"UTF-8\" />\n<title>Table des matières</title>\n</head>\n<body>\n\
         <nav epub:type=\"toc\" id=\"toc\">\n<h1>Table des matières</h1>{liste}\n</nav>\n</body>\n</html>\n"
    )
}

fn ncx(livre: &Livre, entrees: &[Entree]) -> String {
    let mut points = String::new();
    let mut profondeur = 0u8;
    for (n, e) in entrees.iter().enumerate() {
        while profondeur >= e.niveau {
            points.push_str("</navPoint>\n");
            profondeur -= 1;
        }
        let _ = write!(
            points,
            "<navPoint id=\"p{0}\" playOrder=\"{0}\"><navLabel><text>{1}</text></navLabel><content src=\"{2}\"/>\n",
            n + 1,
            echapper(&e.titre),
            echapper(&e.href)
        );
        profondeur = e.niveau;
    }
    while profondeur > 0 {
        points.push_str("</navPoint>\n");
        profondeur -= 1;
    }
    let profondeur_max = entrees.iter().map(|e| e.niveau).max().unwrap_or(1);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\">\n\
         <head><meta name=\"dtb:uid\" content=\"{}\"/><meta name=\"dtb:depth\" content=\"{profondeur_max}\"/>\
         <meta name=\"dtb:totalPageCount\" content=\"0\"/><meta name=\"dtb:maxPageNumber\" content=\"0\"/></head>\n\
         <docTitle><text>{}</text></docTitle>\n<navMap>\n{points}</navMap>\n</ncx>\n",
        echapper(livre.identifiant),
        echapper(livre.titre)
    )
}

fn opf(livre: &Livre, pages: usize, images: &Images) -> String {
    let mut manifeste = String::from(
        "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n\
         <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n\
         <item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n",
    );
    let mut ordre = String::new();
    for n in 0..pages {
        let _ = writeln!(
            manifeste,
            "<item id=\"page{}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>",
            n + 1,
            nom_de_page(n)
        );
        let _ = writeln!(ordre, "<itemref idref=\"page{}\"/>", n + 1);
    }
    for (n, image) in images.liste.iter().enumerate() {
        let _ = writeln!(
            manifeste,
            "<item id=\"image{}\" href=\"{}\" media-type=\"{}\"/>",
            n + 1,
            image.nom,
            image.media
        );
    }
    let auteur = if livre.auteur.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<dc:creator>{}</dc:creator>\n",
            echapper(livre.auteur.trim())
        )
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"uid\" xml:lang=\"{langue}\">\n\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
         <dc:identifier id=\"uid\">{id}</dc:identifier>\n<dc:title>{titre}</dc:title>\n{auteur}\
         <dc:language>{langue}</dc:language>\n<meta property=\"dcterms:modified\">{date}</meta>\n\
         <meta name=\"generator\" content=\"Text Machine\"/>\n</metadata>\n\
         <manifest>\n{manifeste}</manifest>\n<spine toc=\"ncx\">\n{ordre}</spine>\n</package>\n",
        langue = echapper(livre.langue),
        id = echapper(livre.identifiant),
        titre = echapper(if livre.titre.trim().is_empty() { "Sans titre" } else { livre.titre.trim() }),
        date = echapper(livre.date),
    )
}

/// La feuille de style : discrète, pour laisser la liseuse choisir la police
/// et la taille. On garde des styles ce qui compte pour le lecteur : gras,
/// italique, couleur, alignement, retraits, espacements.
fn feuille_de_style(styles: &StyleSheet) -> String {
    let mut css = String::from(
        "body { margin: 0 4%; line-height: 1.5; }\n\
         p { margin: 0 0 0.5em; }\n\
         h1, h2, h3, h4, h5, h6 { line-height: 1.25; page-break-after: avoid; break-after: avoid; }\n\
         h1 { font-size: 1.8em; } h2 { font-size: 1.45em; } h3 { font-size: 1.2em; } h4 { font-size: 1.05em; } h5, h6 { font-size: 1em; }\n\
         h1.onglet { margin-top: 2em; text-align: center; }\n\
         blockquote { margin: 0.5em 1.5em; font-style: italic; }\n\
         pre { white-space: pre-wrap; font-size: 0.85em; }\n\
         table { border-collapse: collapse; margin: 0.5em 0; }\n\
         td, th { border: 1px solid #999; padding: 0.2em 0.4em; vertical-align: top; }\n\
         td p, th p { margin: 0; }\n\
         .souligne { text-decoration: underline; }\n\
         ul.cases { list-style: none; padding-left: 1em; }\n\
         ul.cases li > p { display: inline; }\n\
         .case { margin-right: 0.4em; }\n\
         .image { text-align: center; margin: 0.5em 0; }\n\
         .image img { max-width: 100%; }\n\
         .etiquette { border-radius: 0.6em; padding: 0 0.4em; text-decoration: none; }\n\
         .postits { margin: 0.5em 0; }\n\
         .postit { display: inline-block; vertical-align: top; width: 40%; margin: 0.3em; padding: 0.5em; color: #202124; }\n\
         .appel { text-decoration: none; }\n\
         .notes { font-size: 0.85em; margin-top: 2em; }\n\
         .notes p { margin: 0.2em 0; }\n",
    );
    let regle =
        |style: &tm_model::ParagraphStyle, normal: &tm_model::ParagraphStyle, titre: bool| {
            let mut r = String::new();
            if style.weight() != normal.weight() || titre {
                let _ = write!(r, "font-weight: {};", style.weight());
            }
            if style.italic {
                r.push_str("font-style: italic;");
            }
            if let Some(c) = couleur(style.color.as_deref()) {
                let _ = write!(r, "color: {c};");
            }
            if style.underline {
                r.push_str("text-decoration: underline;");
            }
            if style.small_caps {
                r.push_str("font-variant: small-caps;");
            }
            if let Some(t) = style
                .text_transform
                .as_deref()
                .filter(|t| ["uppercase", "lowercase", "capitalize"].contains(t))
            {
                let _ = write!(r, "text-transform: {t};");
            }
            if let Some(a) = alignement(style.text_align.as_deref()) {
                let _ = write!(r, "text-align: {a};");
            }
            if let Some(cm) = style.first_line_indent.filter(|v| *v != 0.0) {
                let _ = write!(r, "text-indent: {:.2}em;", cm / 0.42);
            }
            if let Some(cm) = style.indent_left.filter(|v| *v > 0.0) {
                let _ = write!(r, "margin-left: {:.2}em;", cm / 0.42);
            }
            if !titre {
                // Espacements, en multiples de la taille du texte normal.
                let _ = write!(
                    r,
                    "margin-top: {:.2}em; margin-bottom: {:.2}em;",
                    style.space_before / normal.font_size.max(1.0),
                    style.space_after / normal.font_size.max(1.0)
                );
            }
            r
        };
    let normal = &styles.normal;
    let corps = regle(normal, normal, false);
    if !corps.is_empty() {
        let _ = writeln!(css, "p {{ {corps} }}");
    }
    for niveau in 1..=6u8 {
        let r = regle(styles.heading(niveau), normal, true);
        let _ = writeln!(css, "h{niveau} {{ {r} }}");
    }
    // Citation et code : les styles du même nom.
    let r = regle(&styles.quote, normal, false);
    let _ = writeln!(css, "blockquote p {{ {r} }}");
    let r = regle(&styles.code, normal, false);
    let _ = writeln!(css, "pre {{ {r} }}");
    for perso in &styles.custom {
        let classe = classe_de_style(&perso.id);
        let mut r = regle(&perso.style, normal, false);
        if perso.kind == tm_model::StyleKind::Character {
            // Un style de caractère n'a pas de marges.
            r = r
                .split(';')
                .filter(|d| {
                    !d.trim_start().starts_with("margin")
                        && !d.trim_start().starts_with("text-align")
                        && !d.trim_start().starts_with("text-indent")
                })
                .collect::<Vec<_>>()
                .join(";");
        }
        let _ = writeln!(css, ".{classe} {{ {r} }}");
    }
    css
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use tm_model::{BlockStyle, Document, FootnoteAttrs, LinkAttrs};

    fn livre() -> Livre<'static> {
        Livre {
            titre: "Mon livre",
            auteur: "Camille",
            langue: "fr",
            identifiant: "urn:uuid:12345678-1234-4123-8123-123456789abc",
            date: "2026-12-15T10:00:00Z",
        }
    }

    fn lire(epub: &[u8]) -> HashMap<String, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
        let mut out = HashMap::new();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut s = Vec::new();
            f.read_to_end(&mut s).unwrap();
            out.insert(
                f.name().to_string(),
                String::from_utf8_lossy(&s).into_owned(),
            );
        }
        out
    }

    fn texte(t: &str, marks: Vec<Mark>) -> Inline {
        Inline::Text {
            text: t.into(),
            marks,
        }
    }

    #[test]
    fn mimetype_en_premier_et_non_compresse() {
        let tabs = vec![Tab::new(
            "Onglet 1",
            Document::new(vec![Block::paragraph("Bonjour")]),
        )];
        let epub = export(&tabs, &StyleSheet::default(), &livre()).unwrap();
        assert_eq!(&epub[30..38], b"mimetype");
        assert_eq!(&epub[38..58], b"application/epub+zip");
        let zip = zip::ZipArchive::new(Cursor::new(&epub)).unwrap();
        assert_eq!(zip.name_for_index(0), Some("mimetype"));
    }

    #[test]
    fn onglets_et_titres_font_les_chapitres() {
        let mut un = Tab::new(
            "Partie 1",
            Document::new(vec![
                Block::heading(2, "Chapitre A"),
                Block::paragraph("Texte A"),
                Block::heading(2, "Chapitre B"),
                Block::paragraph("Texte B & <c>"),
            ]),
        );
        un.children.push(Tab::new(
            "Annexe",
            Document::new(vec![Block::paragraph("Fin")]),
        ));
        let tabs = vec![
            un,
            Tab::new("Partie 2", Document::new(vec![Block::paragraph("Deux")])),
        ];
        let f = lire(&export(&tabs, &StyleSheet::default(), &livre()).unwrap());
        // Partie 1 + Chapitre A ; Chapitre B ; Annexe ; Partie 2.
        assert!(f.contains_key("OEBPS/texte-004.xhtml"));
        assert!(!f.contains_key("OEBPS/texte-005.xhtml"));
        let p1 = &f["OEBPS/texte-001.xhtml"];
        assert!(p1.contains("<h1 class=\"onglet\" id=\"t1\">Partie 1</h1>"));
        assert!(p1.contains("<h2 id=\"t2\">Chapitre A</h2>"));
        assert!(f["OEBPS/texte-002.xhtml"].contains("Texte B &amp; &lt;c&gt;"));
        let nav = &f["OEBPS/nav.xhtml"];
        assert!(nav.contains("<a href=\"texte-001.xhtml#t1\">Partie 1</a>\n<ol>\n<li><a href=\"texte-001.xhtml#t2\">Chapitre A</a>"));
        assert!(nav.contains("Annexe"));
        let opf = &f["OEBPS/content.opf"];
        assert!(opf.contains("<dc:creator>Camille</dc:creator>"));
        assert!(opf.contains("<itemref idref=\"page4\"/>"));
        assert!(f["OEBPS/toc.ncx"].contains("playOrder=\"5\""));
    }

    #[test]
    fn notes_liens_suggestions() {
        let doc = Document::new(vec![
            Block::heading(2, "Le port"),
            Block::Paragraph {
                attrs: BlockStyle::default(),
                content: vec![
                    texte("Voir ", vec![]),
                    texte(
                        "le port",
                        vec![Mark::Link {
                            attrs: LinkAttrs {
                                href: "#Le port".into(),
                                chip: None,
                            },
                        }],
                    ),
                    texte(", ", vec![]),
                    texte(
                        "ailleurs",
                        vec![Mark::Link {
                            attrs: LinkAttrs {
                                href: "autre.md".into(),
                                chip: None,
                            },
                        }],
                    ),
                    texte(" et ", vec![]),
                    texte(
                        "le site",
                        vec![Mark::Link {
                            attrs: LinkAttrs {
                                href: "https://exemple.org/?a=1&b=2".into(),
                                chip: None,
                            },
                        }],
                    ),
                    texte(
                        " ancien",
                        vec![Mark::Deletion {
                            attrs: Default::default(),
                        }],
                    ),
                    texte(
                        " nouveau",
                        vec![
                            Mark::Insertion {
                                attrs: Default::default(),
                            },
                            Mark::Bold,
                        ],
                    ),
                    Inline::Footnote {
                        attrs: FootnoteAttrs {
                            id: "n".into(),
                            content: "Une note.\nSuite.".into(),
                        },
                    },
                ],
            },
        ]);
        let tabs = vec![Tab::new("Onglet 1", doc)];
        let f = lire(&export(&tabs, &StyleSheet::default(), &livre()).unwrap());
        let page = &f["OEBPS/texte-001.xhtml"];
        assert!(page.contains("<a href=\"#t1\">le port</a>"), "{page}");
        assert!(page.contains(", ailleurs et "));
        assert!(page.contains("href=\"https://exemple.org/?a=1&amp;b=2\""));
        assert!(!page.contains("ancien"));
        assert!(page.contains("<strong> nouveau</strong>"));
        assert!(page.contains("href=\"#note-1\""));
        assert!(page.contains("<aside epub:type=\"footnote\" class=\"note\" id=\"note-1\"><p><a href=\"#appel-1\">1.</a> Une note.</p><p>Suite.</p></aside>"));
    }

    #[test]
    fn images_dans_le_livre() {
        let png = "data:image/png;base64,iVBORw0KGgo=";
        let doc = Document::new(vec![
            Block::Image {
                attrs: tm_model::ImageAttrs {
                    src: png.into(),
                    alt: Some("Carte".into()),
                    title: None,
                    width: None,
                    height: None,
                },
            },
            Block::Image {
                attrs: tm_model::ImageAttrs {
                    src: png.into(),
                    alt: None,
                    title: None,
                    width: None,
                    height: None,
                },
            },
            Block::Image {
                attrs: tm_model::ImageAttrs {
                    src: "https://exemple.org/a.png".into(),
                    alt: None,
                    title: None,
                    width: None,
                    height: None,
                },
            },
        ]);
        let f = lire(
            &export(
                &[Tab::new("Onglet 1", doc)],
                &StyleSheet::default(),
                &livre(),
            )
            .unwrap(),
        );
        assert!(f.contains_key("OEBPS/images/image-001.png"));
        assert!(!f.contains_key("OEBPS/images/image-002.png"));
        assert_eq!(f["OEBPS/texte-001.xhtml"].matches("<img").count(), 2);
        assert!(f["OEBPS/content.opf"].contains("media-type=\"image/png\""));
    }

    #[test]
    fn dates() {
        assert_eq!(date_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(date_iso(1_797_336_000), "2026-12-15T12:00:00Z");
        assert_eq!(date_iso(1_709_208_000), "2024-02-29T12:00:00Z");
        assert!(identifiant("x").starts_with("urn:uuid:"));
        assert_eq!(identifiant("x").len(), "urn:uuid:".len() + 36);
    }
}
