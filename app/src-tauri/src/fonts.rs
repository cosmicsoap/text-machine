//! Polices du système et polices importées (fichiers .ttf, .otf, .ttc ou
//! dossier). Les polices importées sont copiées dans le dossier de
//! l'application et chargées par l'éditeur au lancement.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];
const MAX_DEPTH: usize = 6;

/// Fichier de police importé (une graisse, un style).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportedFont {
    /// Nom de la famille.
    pub family: String,
    /// Nom du fichier dans le dossier des polices de l'application.
    pub file: String,
    /// Index dans un fichier qui contient plusieurs polices (.ttc).
    pub index: u32,
    /// Graisse CSS (400 = normal, 700 = gras).
    pub weight: u16,
    /// Graisse maximale d'une police variable (sinon égale à `weight`).
    pub weight_max: u16,
    pub italic: bool,
}

/// Variante d'une famille : graisse (ou plage de graisses) et style.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct FontFace {
    pub weight: u16,
    pub weight_max: u16,
    pub italic: bool,
}

/// Famille de polices et ses variantes.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FontFamily {
    pub family: String,
    pub faces: Vec<FontFace>,
}

/// Police lue dans un fichier.
#[derive(Debug, Clone, PartialEq)]
pub struct Described {
    pub index: u32,
    pub family: String,
    pub face: FontFace,
}

pub fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| FONT_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// Fichiers de police d'un dossier et de ses sous-dossiers.
fn font_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < MAX_DEPTH {
                font_files(&path, depth + 1, out);
            }
        } else if is_font_file(&path) {
            out.push(path);
        }
    }
}

/// Polices contenues dans un fichier (plusieurs pour un .ttc).
pub fn describe(data: &[u8]) -> Vec<Described> {
    let count = ttf_parser::fonts_in_collection(data).unwrap_or(1);
    (0..count)
        .filter_map(|index| {
            let face = ttf_parser::Face::parse(data, index).ok()?;
            let family = family_name(&face)?;
            let mut weight = face.weight().to_number();
            let mut weight_max = weight;
            // Police variable : plage de graisses dans un seul fichier.
            let wght = ttf_parser::Tag::from_bytes(b"wght");
            if let Some(axis) = face.variation_axes().into_iter().find(|a| a.tag == wght) {
                weight = axis.min_value.round().clamp(1.0, 1000.0) as u16;
                weight_max = axis.max_value.round().clamp(1.0, 1000.0) as u16;
            }
            Some(Described {
                index,
                family,
                face: FontFace {
                    weight,
                    weight_max,
                    italic: face.is_italic(),
                },
            })
        })
        .collect()
}

fn family_name(face: &ttf_parser::Face) -> Option<String> {
    use ttf_parser::name_id::{FAMILY, TYPOGRAPHIC_FAMILY};
    let find = |id: u16| {
        face.names()
            .into_iter()
            .filter(|n| n.name_id == id)
            .find_map(|n| n.to_string())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    find(TYPOGRAPHIC_FAMILY).or_else(|| find(FAMILY))
}

/// Cache de lecture d'un fichier de police, valable tant que sa taille et sa
/// date ne changent pas. Évite de relire des centaines de Mo de polices système
/// à chaque lancement.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Known {
    size: u64,
    modified: u128,
    faces: Vec<(String, FontFace)>,
}

type Cache = std::collections::HashMap<PathBuf, Known>;

/// Taille et date de modification d'un fichier (en nanosecondes).
fn stamp(path: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some((meta.len(), modified))
}

/// Familles installées sur le système et leurs variantes. `cache` : fichier de
/// cache (voir `Known`).
pub fn system_families(cache: Option<&Path>) -> Vec<FontFamily> {
    let mut dirs = vec![
        PathBuf::from("/System/Library/Fonts"),
        PathBuf::from("/Library/Fonts"),
        PathBuf::from("/usr/share/fonts"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join("Library/Fonts"));
        dirs.push(Path::new(&home).join(".local/share/fonts"));
    }
    // Windows : polices système, puis polices de l'utilisateur (Windows 10 et
    // suivants).
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    dirs.push(Path::new(&windir).join("Fonts"));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(Path::new(&local).join("Microsoft").join("Windows").join("Fonts"));
    }
    let mut files = Vec::new();
    for dir in dirs {
        font_files(&dir, 0, &mut files);
    }
    let old: Cache = cache
        .and_then(|c| std::fs::read(c).ok())
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    let mut new = Cache::with_capacity(files.len());
    let mut families: std::collections::BTreeMap<String, BTreeSet<FontFace>> = Default::default();
    for file in files {
        let Some((size, modified)) = stamp(&file) else {
            continue;
        };
        let known = match old.get(&file) {
            Some(k) if k.size == size && k.modified == modified => k.clone(),
            _ => {
                let Ok(data) = std::fs::read(&file) else {
                    continue;
                };
                let faces = describe(&data).into_iter().map(|d| (d.family, d.face)).collect();
                Known { size, modified, faces }
            }
        };
        for (family, face) in &known.faces {
            // Les noms commençant par un point sont réservés au système.
            if !family.starts_with('.') {
                families.entry(family.clone()).or_default().insert(*face);
            }
        }
        new.insert(file, known);
    }
    if let Some(cache) = cache {
        if new != old {
            if let Ok(json) = serde_json::to_vec(&new) {
                let _ = cache.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(cache, json);
            }
        }
    }
    families
        .into_iter()
        .map(|(family, faces)| FontFamily {
            family,
            faces: faces.into_iter().collect(),
        })
        .collect()
}

pub fn fonts_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("fonts");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Polices importées dans l'application.
pub fn imported(dir: &Path) -> Vec<ImportedFont> {
    let mut files = Vec::new();
    font_files(dir, MAX_DEPTH, &mut files);
    let mut out = Vec::new();
    for path in files {
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        let file = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        for d in describe(&data) {
            out.push(ImportedFont {
                family: d.family,
                file: file.clone(),
                index: d.index,
                weight: d.face.weight,
                weight_max: d.face.weight_max,
                italic: d.face.italic,
            });
        }
    }
    out.sort_by(|a, b| (&a.family, a.weight, a.italic).cmp(&(&b.family, b.weight, b.italic)));
    out
}

/// Copie des fichiers de police, ou ceux d'un dossier, dans le dossier de
/// l'application. Renvoie les familles ajoutées.
pub fn import(dir: &Path, paths: &[String]) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.is_dir() {
            font_files(path, 0, &mut files);
        } else if is_font_file(path) {
            files.push(path.to_path_buf());
        }
    }
    if files.is_empty() {
        return Err("Aucune police trouvée (fichiers .ttf, .otf ou .ttc).".into());
    }
    let mut families = BTreeSet::new();
    for path in files {
        let data = std::fs::read(&path).map_err(|e| e.to_string())?;
        let described = describe(&data);
        if described.is_empty() {
            continue; // fichier abîmé ou autre format
        }
        let name = path.file_name().unwrap_or_default();
        std::fs::write(dir.join(name), &data).map_err(|e| e.to_string())?;
        families.extend(described.into_iter().map(|d| d.family));
    }
    if families.is_empty() {
        return Err("Ces fichiers ne sont pas des polices lisibles.".into());
    }
    Ok(families.into_iter().collect())
}

/// Supprime les fichiers d'une famille importée.
pub fn remove(dir: &Path, family: &str) -> Result<(), String> {
    let mut files: BTreeSet<String> = BTreeSet::new();
    for font in imported(dir) {
        if font.family == family {
            files.insert(font.file);
        }
    }
    for file in files {
        std::fs::remove_file(dir.join(file)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Valide un nom de fichier du dossier des polices (refuse tout chemin
/// extérieur).
pub fn safe_file(dir: &Path, file: &str) -> Option<PathBuf> {
    let name = Path::new(file).file_name()?;
    (name == file).then(|| dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnait_les_fichiers_de_police() {
        assert!(is_font_file(Path::new("/a/Inter-Bold.TTF")));
        assert!(is_font_file(Path::new("x.otf")));
        assert!(!is_font_file(Path::new("x.txt")));
    }

    #[test]
    fn refuse_les_chemins_hors_du_dossier() {
        let dir = Path::new("/polices");
        assert_eq!(safe_file(dir, "a.ttf"), Some(dir.join("a.ttf")));
        assert_eq!(safe_file(dir, "../secret"), None);
        assert_eq!(safe_file(dir, "/etc/passwd"), None);
    }

    #[test]
    fn lit_le_nom_d_une_police_du_systeme() {
        // Sans police installée, rien à vérifier.
        let mut files = Vec::new();
        font_files(Path::new("/usr/share/fonts"), 0, &mut files);
        font_files(Path::new("/System/Library/Fonts"), 0, &mut files);
        if let Some(file) = files
            .iter()
            .find(|f| f.extension().is_some_and(|e| e == "ttf"))
        {
            let data = std::fs::read(file).unwrap();
            assert!(!describe(&data).is_empty(), "{file:?}");
        }
    }

    #[test]
    fn garde_la_liste_des_polices_d_un_lancement_a_l_autre() {
        let cache = std::env::temp_dir().join(format!("tm-polices-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&cache);
        let sans = system_families(None);
        let premier = system_families(Some(&cache));
        assert_eq!(premier, sans);
        if sans.is_empty() {
            return; // aucune police installée
        }
        // Une famille ajoutée au seul cache apparaît dans la liste : les
        // fichiers n'ont pas été relus.
        let mut gardé: Cache = serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
        let known = gardé.values_mut().next().unwrap();
        known.faces = vec![("Police du test".into(), FontFace { weight: 400, weight_max: 400, italic: false })];
        std::fs::write(&cache, serde_json::to_vec(&gardé).unwrap()).unwrap();
        let second = system_families(Some(&cache));
        assert!(second.iter().any(|f| f.family == "Police du test"));
        let _ = std::fs::remove_file(&cache);
    }

    #[test]
    fn importe_un_dossier_et_retire_une_famille() {
        let mut files = Vec::new();
        font_files(Path::new("/usr/share/fonts"), 0, &mut files);
        font_files(Path::new("/System/Library/Fonts"), 0, &mut files);
        let Some(src) = files
            .iter()
            .find(|f| f.extension().is_some_and(|e| e == "ttf"))
        else {
            return;
        };
        let base = std::env::temp_dir().join(format!("tm-fonts-{}", std::process::id()));
        let (from, to) = (base.join("source/sous-dossier"), base.join("app"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::copy(src, from.join("police.ttf")).unwrap();
        let families = import(&to, &[base.join("source").to_string_lossy().into_owned()]).unwrap();
        assert_eq!(imported(&to).len(), 1);
        remove(&to, &families[0]).unwrap();
        assert!(imported(&to).is_empty());
        std::fs::remove_dir_all(&base).ok();
    }
}
