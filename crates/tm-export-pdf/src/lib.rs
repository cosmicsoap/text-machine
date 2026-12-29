//! Export PDF sans moteur web : le document est traduit en source Typst (voir
//! [`source`]), puis compilé en PDF par la bibliothèque Typst (Apache 2.0).
//! Hors ligne, résultat identique sur Mac, Windows et Linux.
//!
//! - [`Fonts`] : polices du système, polices importées et polices fournies ;
//! - [`export`] : traduit le document et renvoie le PDF ;
//! - `MemoryWorld` : environnement fourni à Typst (source, images, polices,
//!   date), entièrement en mémoire.

pub mod source;

use std::collections::HashMap;
use std::path::Path;

use tm_model::{PageSetup, StyleSheet, Tab};
use typst::diag::{FileError, FileResult, Severity};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook, FontInfo};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World, WorldExt};
use typst_kit::fonts::{FontPath, FontStore};
use typst_layout::PagedDocument;

/// Polices fournies (licence OFL, voir `polices/OFL*.txt`) : Lexend remplace
/// une police absente, Libertinus Serif couvre les caractères absents de
/// Lexend.
const BUNDLED_FONTS: &[&[u8]] = &[
    include_bytes!("../polices/Lexend-Light.ttf"),
    include_bytes!("../polices/Lexend-Regular.ttf"),
    include_bytes!("../polices/Lexend-Medium.ttf"),
    include_bytes!("../polices/Lexend-SemiBold.ttf"),
    include_bytes!("../polices/Lexend-Bold.ttf"),
    include_bytes!("../polices/LibertinusSerif-Regular.otf"),
    include_bytes!("../polices/LibertinusSerif-Italic.otf"),
    include_bytes!("../polices/LibertinusSerif-Bold.otf"),
    include_bytes!("../polices/LibertinusSerif-BoldItalic.otf"),
];

/// Licences à afficher (guide, onglet « Licences ») : Typst (Apache 2.0) et
/// polices fournies (OFL).
pub const LICENCES: &[(&str, &str, &str)] = &[
    (
        "Typst",
        "Mise en pages des PDF. Copyright © The Typst Project Developers, licence Apache 2.0 (https://typst.app, https://github.com/typst/typst).",
        include_str!("../LICENCE-TYPST.txt"),
    ),
    (
        "Lexend",
        "Police par défaut de Typing Machine (texte et PDF). Copyright 2019 The Lexend Project Authors (https://github.com/googlefonts/lexend), licence SIL Open Font License 1.1.",
        include_str!("../polices/OFL-Lexend.txt"),
    ),
    (
        "Libertinus Serif",
        "Police de secours des PDF. Copyright © 2012-2024 The Libertinus Project Authors, licence SIL Open Font License 1.1.",
        include_str!("../polices/OFL.txt"),
    ),
];

/// Polices disponibles pour l'export.
pub struct Fonts {
    /// Polices du système : emplacements seulement, lues à la demande.
    system: Vec<(FontPath, FontInfo)>,
}

impl Fonts {
    /// Cherche les polices du système. Résultat à conserver entre deux exports.
    pub fn system() -> Self {
        Self {
            system: typst_kit::fonts::system().collect(),
        }
    }

    /// Sans les polices du système (tests).
    pub fn bundled_only() -> Self {
        Self { system: Vec::new() }
    }

    /// Polices d'un export, par priorité : importées (dossier `imported`),
    /// système, polices fournies.
    fn store(&self, imported: Option<&Path>) -> FontStore {
        let mut store = FontStore::new();
        if let Some(dir) = imported.filter(|d| d.is_dir()) {
            store.extend(typst_kit::fonts::scan(dir));
        }
        store.extend(self.system.iter().map(|(p, info)| {
            (
                FontPath {
                    path: p.path.clone(),
                    index: p.index,
                },
                info.clone(),
            )
        }));
        for data in BUNDLED_FONTS {
            for font in Font::iter(Bytes::new(*data)) {
                let info = font.info().clone();
                store.push((font, info));
            }
        }
        store
    }
}

/// Erreurs d'export.
#[derive(Debug)]
pub struct ExportError(pub String);

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ExportError {}

/// Exporte `tabs` en PDF. Avec plusieurs onglets, chacun commence sur une
/// nouvelle page, avec son titre. `title` : titre du PDF.
pub fn export(
    tabs: &[Tab],
    page: &PageSetup,
    styles: &StyleSheet,
    title: &str,
    fonts: &Fonts,
    imported_fonts: Option<&Path>,
) -> Result<Vec<u8>, ExportError> {
    let src = source::build(tabs, page, styles, title);
    compile(src, fonts.store(imported_fonts))
}

fn compile(src: source::TypstSource, fonts: FontStore) -> Result<Vec<u8>, ExportError> {
    let world = MemoryWorld::new(src, fonts);
    let result = typst::compile::<PagedDocument>(&world);
    let document = result.output.map_err(|errors| {
        let messages: Vec<String> = errors
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| {
                // Ligne de la source Typst en cause, pour le débogage.
                let line = world
                    .range(d.span)
                    .and_then(|r| world.main.lines().byte_to_line(r.start))
                    .map(|l| format!(" (ligne {})", l + 1))
                    .unwrap_or_default();
                format!("{}{line}", d.message)
            })
            .collect();
        ExportError(format!(
            "mise en pages impossible : {}",
            messages.join(" ; ")
        ))
    })?;
    typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default()).map_err(|errors| {
        let messages: Vec<String> = errors.iter().map(|d| d.message.to_string()).collect();
        ExportError(format!(
            "écriture du PDF impossible : {}",
            messages.join(" ; ")
        ))
    })
}

/// Environnement Typst : source et images en mémoire.
struct MemoryWorld {
    library: LazyHash<Library>,
    fonts: FontStore,
    main: Source,
    files: HashMap<FileId, Bytes>,
}

fn file_id(path: &str) -> FileId {
    let vpath = VirtualPath::new(path).expect("chemin interne valide");
    RootedPath::new(VirtualRoot::Project, vpath).intern()
}

impl MemoryWorld {
    fn new(src: source::TypstSource, fonts: FontStore) -> Self {
        let main_id = file_id("/main.typ");
        let files = src
            .files
            .into_iter()
            .map(|(path, data)| (file_id(&format!("/{path}")), Bytes::new(data)))
            .collect();
        Self {
            library: LazyHash::new(Library::builder().build()),
            fonts,
            main: Source::new(main_id, src.main),
            files,
        }
    }
}

impl World for MemoryWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::NotSource)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.main.id() {
            return Ok(Bytes::from_string(self.main.clone()));
        }
        self.files
            .get(&id)
            .cloned()
            .ok_or_else(|| FileError::NotFound(id.get().vpath().get_without_slash().into()))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}
