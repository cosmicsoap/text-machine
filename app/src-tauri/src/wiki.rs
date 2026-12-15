//! Dossier « wiki » : un dossier de pages Markdown (une page = un fichier
//! `.md`), ouvert dans le panneau de gauche.
//!
//! - `list_pages` : toutes les pages du dossier et de ses sous-dossiers,
//!   avec leur titre (le premier titre `# …` de la page, sinon le nom du
//!   fichier) ;
//! - `create_page` : une nouvelle page, au nom de fichier simple (sans
//!   accents ni espaces), qui commence par son titre.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Au-delà, on arrête de chercher (un dossier immense n'est pas un wiki).
const MAX_PAGES: usize = 5000;
const MAX_DEPTH: usize = 8;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WikiPage {
    /// Chemin complet du fichier.
    pub path: String,
    /// Chemin depuis le dossier du wiki, avec des `/` (« lieux/port.md »).
    pub relative: String,
    /// Titre de la page.
    pub title: String,
}

fn is_page(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// Dossiers qu'on ne parcourt pas : cachés (`.git`, `.obsidian`…), images
/// rangées par Text Machine, bibliothèques.
fn skipped_dir(name: &str) -> bool {
    name.starts_with('.') || name.ends_with("_images") || name == "node_modules"
}

/// Le premier titre `# …` du fichier (après le front matter), s'il y en a un
/// dans les premières lignes.
pub fn page_title(text: &str) -> Option<String> {
    let mut lines = text.lines().peekable();
    if lines.peek().map(|l| l.trim_end()) == Some("---") {
        lines.next();
        for line in lines.by_ref() {
            if matches!(line.trim_end(), "---" | "...") {
                break;
            }
        }
    }
    for line in lines.take(40) {
        if let Some(title) = line.strip_prefix("# ") {
            let title = title.trim().trim_end_matches('#').trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
}

/// Toutes les pages du dossier, triées par chemin.
pub fn list_pages(root: &Path) -> Vec<WikiPage> {
    let mut pages = Vec::new();
    let mut todo: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth < MAX_DEPTH && !skipped_dir(&name) {
                    todo.push((path, depth + 1));
                }
            } else if is_page(&path) && !name.starts_with('.') {
                // Quelques kilo-octets suffisent pour trouver le titre.
                let head = read_head(&path);
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let relative = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                pages.push(WikiPage {
                    path: path.to_string_lossy().into_owned(),
                    relative,
                    title: page_title(&head).unwrap_or(stem),
                });
                if pages.len() >= MAX_PAGES {
                    todo.clear();
                    break;
                }
            }
        }
    }
    pages.sort_by_key(|p| p.relative.to_lowercase());
    pages
}

fn read_head(path: &Path) -> String {
    use std::io::Read;
    let mut buf = vec![0u8; 8192];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .unwrap_or(0);
    buf.truncate(n);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Nom de fichier simple pour un titre : « Le Port de Sel » → « le-port-de-sel ».
pub fn file_stem_for(title: &str) -> String {
    let folded = tm_model::links::fold(title);
    let mut out = String::new();
    for c in folded.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "page".into() } else { out }
}

/// Crée la page « titre » dans `dir` et rend son chemin. Refuse d'écraser.
pub fn create_page(dir: &Path, title: &str) -> Result<String, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Donnez un titre à la page.".into());
    }
    let path = dir.join(format!("{}.md", file_stem_for(title)));
    if path.exists() {
        return Err(format!(
            "Une page « {} » existe déjà dans ce dossier.",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    std::fs::write(&path, format!("# {title}\n")).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// Crée la page `path` (lien vers une page pas encore écrite), avec ses
/// dossiers s'il le faut. Refuse d'écraser.
pub fn create_page_at(path: &Path, title: &str) -> Result<(), String> {
    if path.exists() {
        return Err("Cette page existe déjà.".into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let title = title.trim();
    let title = if title.is_empty() {
        path.file_stem()
            .map(|s| s.to_string_lossy().replace(['-', '_'], " "))
            .unwrap_or_default()
    } else {
        title.to_string()
    };
    std::fs::write(path, format!("# {title}\n")).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titre_de_la_page() {
        assert_eq!(page_title("---\ntype: lieu\n---\n\n# Le Port\n"), Some("Le Port".into()));
        assert_eq!(page_title("Texte\n\n## Pas un titre 1\n"), None);
        assert_eq!(page_title("# Titre #\n"), Some("Titre".into()));
    }

    #[test]
    fn nom_de_fichier_simple() {
        assert_eq!(file_stem_for("Le Port de Sel"), "le-port-de-sel");
        assert_eq!(file_stem_for("Œuvre d'Élise !"), "oeuvre-d-elise");
        assert_eq!(file_stem_for("???"), "page");
    }

    #[test]
    fn liste_et_cree_des_pages() {
        let root = std::env::temp_dir().join(format!("tm-wiki-liste-{}", std::process::id()));
        std::fs::create_dir_all(root.join("lieux")).unwrap();
        std::fs::create_dir_all(root.join(".obsidian")).unwrap();
        std::fs::write(root.join(".obsidian/cache.md"), "# caché").unwrap();
        std::fs::write(root.join("accueil.md"), "# Accueil\n").unwrap();
        std::fs::write(root.join("notes.txt"), "pas une page").unwrap();
        let port = create_page(&root.join("lieux"), "Le Port").unwrap();
        assert!(port.ends_with("le-port.md"));
        assert!(create_page(&root.join("lieux"), "le port").is_err());
        let ville = root.join("lieux/villes/capitale.md");
        create_page_at(&ville, "").unwrap();
        assert_eq!(std::fs::read_to_string(&ville).unwrap(), "# capitale\n");
        assert!(create_page_at(&ville, "x").is_err());
        let pages = list_pages(&root);
        std::fs::remove_dir_all(&root).ok();
        let found: Vec<(&str, &str)> = pages
            .iter()
            .map(|p| (p.relative.as_str(), p.title.as_str()))
            .collect();
        assert_eq!(
            found,
            vec![
                ("accueil.md", "Accueil"),
                ("lieux/le-port.md", "Le Port"),
                ("lieux/villes/capitale.md", "capitale")
            ]
        );
    }
}
