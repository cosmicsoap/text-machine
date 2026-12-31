//! Lecture et écriture selon l'extension du fichier.
//!
//! Word, Markdown et le texte brut n'ont pas d'onglets : ceux-ci sont écrits à
//! la suite, chacun précédé de son titre (style Word « TM Onglet », commentaire
//! Markdown), et redécoupés à l'ouverture. Le plan (descriptions, objectifs) est
//! enregistré à part du texte, sauf dans le texte brut ; les exports
//! (`NativeFile::for_output`) ne le contiennent pas.
//!
//! - `.docx` : format par défaut (`tm_io_docx`).
//! - `.odt` : OpenDocument (`tm_io_odt`).
//! - `.md` / `.markdown` : sans couleurs ni polices. Images enregistrées dans
//!   « <nom>_images ». Les blocs inchangés sont réécrits à l'identique (voir
//!   `SOURCES`).
//! - `.txt` : texte brut.
//! - `.tmd` : format interne sans perte, utilisé pour les brouillons.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;

use tm_io_native::NativeFile;
use tm_model::plan::{apply_plan, plan_to_json};
use tm_model::{PageSetup, StyleSheet};

/// Texte d'origine des fichiers Markdown ouverts, par chemin : à
/// l'enregistrement, les blocs inchangés reprennent leur texte exact.
static SOURCES: Mutex<BTreeMap<String, tm_io_markdown::Source>> = Mutex::new(BTreeMap::new());

fn remember_source(path: &str, source: tm_io_markdown::Source) {
    if let Ok(mut sources) = SOURCES.lock() {
        sources.insert(path.to_string(), source);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Docx,
    Odt,
    Markdown,
    Text,
    Native,
}

impl Format {
    pub fn of(path: &str) -> Format {
        let ext = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_lowercase();
        match ext.as_str() {
            "md" | "markdown" => Format::Markdown,
            "txt" | "text" => Format::Text,
            "tmd" => Format::Native,
            "odt" => Format::Odt,
            _ => Format::Docx,
        }
    }
}

/// Lit un fichier au format donné par son extension. `from_flat` redécoupe le
/// document en onglets.
pub fn read(path: &str) -> Result<NativeFile, String> {
    // Une panique d'un lecteur sur un fichier abîmé est convertie en erreur.
    std::panic::catch_unwind(|| read_unchecked(path)).unwrap_or_else(|_| {
        Err(format!(
            "Ce fichier semble abîmé : Typing Machine n'a pas pu le lire ({}).",
            Path::new(path).file_name().unwrap_or_default().to_string_lossy()
        ))
    })
}

/// Lit un fichier sans en faire le document ouvert (comparaison…) : `SOURCES`
/// n'est pas modifié.
pub fn read_aside(path: &str) -> Result<NativeFile, String> {
    let before = SOURCES.lock().ok().and_then(|s| s.get(path).cloned());
    let file = read(path);
    if let Ok(mut sources) = SOURCES.lock() {
        match before {
            Some(source) => sources.insert(path.to_string(), source),
            None => sources.remove(path),
        };
    }
    file
}

fn read_unchecked(path: &str) -> Result<NativeFile, String> {
    match Format::of(path) {
        Format::Docx => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let (document, page, styles) = tm_io_docx::import(&bytes).map_err(|e| e.to_string())?;
            let plan = tm_io_docx::read_plan(&bytes);
            Ok(with_plan(NativeFile::from_flat(document, page, styles), plan.as_deref()))
        }
        Format::Odt => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let (document, page, styles) = tm_io_odt::import(&bytes).map_err(|e| e.to_string())?;
            let plan = tm_io_odt::read_plan(&bytes);
            Ok(with_plan(NativeFile::from_flat(document, page, styles), plan.as_deref()))
        }
        Format::Markdown | Format::Text => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            // UTF-8, sinon Windows-1252.
            let text = crate::wiki::decode(&bytes).0;
            let mut plan = None;
            let document = if Format::of(path) == Format::Markdown {
                let (text, found) = tm_io_markdown::split_plan(&text);
                plan = found;
                let (mut doc, source) = tm_io_markdown::import_with_source(text);
                remember_source(path, source);
                load_images(path, &mut doc);
                doc
            } else {
                tm_io_markdown::import_plain_text(&text)
            };
            let file = NativeFile::from_flat(document, PageSetup::default(), StyleSheet::default());
            Ok(with_plan(file, plan))
        }
        Format::Native => tm_io_native::open(path).map_err(|e| e.to_string()),
    }
}

fn with_plan(mut file: NativeFile, plan: Option<&str>) -> NativeFile {
    if let Some(plan) = plan {
        apply_plan(&mut file.tabs, plan);
    }
    file
}

/// Écrit le document dans `path`, au format donné par son extension.
/// `flattened()` réunit les onglets pour les formats qui n'en ont pas.
pub fn write(path: &str, file: &NativeFile) -> Result<(), String> {
    std::panic::catch_unwind(|| write_unchecked(path, file))
        .unwrap_or_else(|_| Err("Erreur inattendue pendant l'enregistrement : le fichier n'a pas été modifié.".into()))
}

fn write_unchecked(path: &str, file: &NativeFile) -> Result<(), String> {
    let bytes = match Format::of(path) {
        Format::Docx => {
            let bytes = tm_io_docx::export(&file.flattened(), &file.page, &file.styles).map_err(|e| e.to_string())?;
            match plan_to_json(&file.tabs) {
                Some(plan) => tm_io_docx::write_plan(&bytes, &plan).map_err(|e| e.to_string())?,
                None => bytes,
            }
        }
        Format::Odt => {
            let bytes = tm_io_odt::export(&file.flattened(), &file.page, &file.styles).map_err(|e| e.to_string())?;
            match plan_to_json(&file.tabs) {
                Some(plan) => tm_io_odt::write_plan(&bytes, &plan).map_err(|e| e.to_string())?,
                None => bytes,
            }
        }
        Format::Markdown => {
            let mut doc = file.flattened();
            save_images(path, &mut doc)?;
            let source = SOURCES
                .lock()
                .ok()
                .and_then(|s| s.get(path).cloned())
                .unwrap_or_default();
            let text = tm_io_markdown::export_with_source(&doc, &source);
            // Le texte écrit devient le nouveau texte d'origine.
            remember_source(path, tm_io_markdown::import_with_source(&text).1);
            match plan_to_json(&file.tabs) {
                Some(plan) => tm_io_markdown::write_plan(&text, &plan).into_bytes(),
                None => text.into_bytes(),
            }
        }
        Format::Text => tm_io_markdown::export_plain_text(&file.flattened()).into_bytes(),
        Format::Native => return tm_io_native::save(path, file).map_err(|e| e.to_string()),
    };
    // Fichier temporaire puis renommage : évite un fichier partiellement écrit.
    let tmp = format!("{path}.tm-tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

// --- Images d'un fichier Markdown --------------------------------------------

const BASE64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// Dossier des images d'un fichier Markdown : « notes.md » → « notes_images ».
fn images_dir(md_path: &str) -> (PathBuf, String) {
    let path = Path::new(md_path);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let name = format!("{stem}_images");
    (path.with_file_name(&name), name)
}

/// Écrit les images `data:` du document dans des fichiers à côté du Markdown,
/// cités par un chemin relatif.
fn save_images(md_path: &str, doc: &mut tm_model::Document) -> Result<(), String> {
    let (dir, dir_name) = images_dir(md_path);
    let mut count = 0;
    let mut error = None;
    doc.for_each_image_mut(|image| {
        let Some((mime, bytes)) = tm_model::images::decode_data_url(&image.src) else {
            return;
        };
        count += 1;
        let ext = match mime.as_str() {
            "image/jpeg" | "image/jpg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/svg+xml" => "svg",
            _ => "png",
        };
        let file = format!("image{count}.{ext}");
        let written =
            std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&file), bytes));
        match written {
            Ok(()) => image.src = format!("{}/{file}", dir_name.replace(' ', "%20")),
            Err(e) => error = Some(e.to_string()),
        }
    });
    error.map_or(Ok(()), Err)
}

/// Recharge en `data:` les images citées par un chemin relatif.
fn load_images(md_path: &str, doc: &mut tm_model::Document) {
    let base = Path::new(md_path).parent().unwrap_or(Path::new("."));
    doc.for_each_image_mut(|image| {
        let src = image.src.replace("%20", " ");
        if src.contains(':') || src.starts_with('/') {
            return; // adresse web, data: ou chemin absolu : inchangé
        }
        let file = base.join(&src);
        let Ok(bytes) = std::fs::read(&file) else {
            return;
        };
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let mime = match ext.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            _ => "image/png",
        };
        image.src = format!("data:{mime};base64,{}", BASE64.encode(bytes));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tm_model::{Block, Document};

    #[test]
    fn choisit_le_format_selon_l_extension() {
        assert_eq!(Format::of("/a/b.DOCX"), Format::Docx);
        assert_eq!(Format::of("notes.md"), Format::Markdown);
        assert_eq!(Format::of("x.txt"), Format::Text);
        assert_eq!(Format::of("ancien.tmd"), Format::Native);
        assert_eq!(Format::of("libre.odt"), Format::Odt);
    }

    #[test]
    fn enregistre_et_rouvre_dans_chaque_format() {
        let doc = Document::new(vec![Block::heading(1, "Titre"), Block::paragraph("Texte")]);
        let file = NativeFile::new(doc.clone());
        for ext in ["docx", "odt", "md", "txt", "tmd"] {
            let path = std::env::temp_dir()
                .join(format!("tm-format-{}.{ext}", std::process::id()))
                .to_string_lossy()
                .into_owned();
            write(&path, &file).unwrap();
            let back = read(&path).unwrap();
            std::fs::remove_file(&path).ok();
            assert_eq!(
                back.flattened().plain_text(),
                doc.plain_text(),
                "format {ext}"
            );
        }
    }

    #[test]
    fn onglets_dans_chaque_format() {
        use tm_model::Tab;
        let mut first = Tab::new("Un", Document::new(vec![Block::paragraph("a")]));
        first.goal = Some(1500);
        first.description = "Elle dit : « a -- b --> c » & <fin>\nsuite".into();
        let mut second = Tab::new("Deux", Document::new(vec![Block::paragraph("b")]));
        second.goal = Some(100);
        second.goal_signs = Some(600);
        second.unnumbered = true;
        second.outside_plan = true;
        first.children.push(second);
        let file = NativeFile {
            tabs: vec![
                first,
                Tab::new("Trois", Document::new(vec![Block::paragraph("c")])),
            ],
            page: PageSetup::default(),
            styles: StyleSheet::default(),
        };
        for ext in ["docx", "odt", "md", "tmd"] {
            let path = std::env::temp_dir()
                .join(format!("tm-onglets-{}.{ext}", std::process::id()))
                .to_string_lossy()
                .into_owned();
            write(&path, &file).unwrap();
            let back = read(&path).unwrap();
            std::fs::remove_file(&path).ok();
            assert_eq!(back.tabs, file.tabs, "format {ext}");
            // Un export ne contient pas le plan.
            write(&path, &file.for_output(false)).unwrap();
            let exported = read(&path).unwrap();
            std::fs::remove_file(&path).ok();
            assert!(exported.tabs[0].description.is_empty() && exported.tabs[0].goal.is_none(), "format {ext}");
        }
    }

    #[test]
    fn markdown_reecrit_a_l_identique() {
        let original = "---\ntitre: Essai\n---\n\n# Page\n\n* un\n* deux\n\n| A | B |\n|:--|--:|\n| 1 | 2 |\n\n> [!note] Titre\n> suite\n";
        let dir = std::env::temp_dir().join(format!("tm-wiki-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("page.md").to_string_lossy().into_owned();
        std::fs::write(&path, original).unwrap();
        let mut file = read(&path).unwrap();
        write(&path, &file).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        // Ajout d'un paragraphe : le reste est inchangé.
        file.tabs[0].document.content.push(Block::paragraph("Fin"));
        write(&path, &file).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(text, format!("{original}\nFin\n"));
    }

    #[test]
    fn markdown_range_les_images_a_cote() {
        use tm_model::ImageAttrs;
        let src = "data:image/png;base64,iVBORw0KGgo=".to_string();
        let doc = Document::new(vec![Block::Image {
            attrs: ImageAttrs {
                src: src.clone(),
                alt: Some("logo".into()),
                title: None,
                width: None,
                height: None,
            },
        }]);
        let dir = std::env::temp_dir().join(format!("tm-md-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Mon doc.md").to_string_lossy().into_owned();
        write(&path, &NativeFile::new(doc.clone())).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "![logo](Mon%20doc_images/image1.png)\n");
        assert!(dir.join("Mon doc_images/image1.png").exists());
        let back = read(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(back.flattened(), doc);
    }
}
