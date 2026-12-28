//! Sauvegardes de sécurité : une copie quotidienne du fichier (Word, Markdown…)
//! dans un dossier à part, lisible sans Text Machine. Distinct de
//! l'enregistrement automatique et des versions.
//!
//! ```text
//! <dossier des sauvegardes>/
//!   Roman (1a2b3c4d)/          un dossier par document (nom + hachage du chemin)
//!     origine.txt              chemin du document
//!     2026-12-17/Roman.docx    copie du jour, remplacée au fil de la journée
//!     2026-12-16/Roman.docx
//! ```
//!
//! Une copie n'est faite que si le fichier est lisible, et au plus toutes les
//! 10 minutes par document. Conservation : les 14 derniers jours, puis le
//! dernier jour de chaque mois pendant un an.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tm_io_native::NativeFile;

/// Nombre de jours conservés.
const KEEP_DAYS: usize = 14;
/// Nombre de mois conservés ensuite (un jour par mois).
const KEEP_MONTHS: usize = 12;
/// Délai entre deux copies d'un même document.
const EVERY: Duration = Duration::from_secs(10 * 60);

/// Dernière copie de chaque document (chemin → instant).
static LAST: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Backup {
    /// Jour de la copie (AAAA-MM-JJ).
    pub date: String,
    /// Chemin complet de la copie.
    pub path: String,
    /// Taille en octets.
    pub size: u64,
}

/// Dossier des sauvegardes d'un document.
pub fn document_dir(root: &Path, path: &str) -> PathBuf {
    let stem = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Document".into());
    // Remplace les caractères interdits dans un nom de dossier.
    let stem: String = stem
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .take(60)
        .collect();
    let key = std::fs::canonicalize(path)
        .map(|c| c.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string());
    let code = &crate::versions::hash(&key)[..8];
    root.join(format!("{} ({code})", stem.trim()))
}

/// Vérifie le format AAAA-MM-JJ, seul autorisé pour écrire ou supprimer.
fn is_day(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Copie `path` dans le dossier du jour `today`, s'il est lisible. `force` :
/// ignore le délai de 10 minutes. Renvoie la copie, ou `None` si le délai n'est
/// pas écoulé.
pub fn backup(
    root: &Path,
    path: &str,
    today: &str,
    force: bool,
) -> Result<Option<PathBuf>, String> {
    if !is_day(today) {
        return Err(format!("Date invalide : {today}"));
    }
    let src = Path::new(path);
    let name = src.file_name().ok_or("Fichier sans nom")?;
    let dir = document_dir(root, path);
    let day = dir.join(today);
    {
        let mut last = LAST.lock().map_err(|e| e.to_string())?;
        let last = last.get_or_insert_with(HashMap::new);
        let recent = last.get(path).is_some_and(|t| t.elapsed() < EVERY);
        if recent && !force && day.join(name).exists() {
            return Ok(None);
        }
        last.insert(path.to_string(), Instant::now());
    }
    // Fichier illisible : la copie existante est conservée.
    crate::formats::read(path)
        .map_err(|e| format!("Pas de sauvegarde, le fichier ne se relit pas : {e}"))?;

    std::fs::create_dir_all(&day).map_err(|e| e.to_string())?;
    let _ = std::fs::write(
        dir.join("origine.txt"),
        format!("Sauvegardes de sécurité de Text Machine pour :\n{path}\n"),
    );
    // Fichier temporaire puis renommage : évite une copie partielle.
    let dest = day.join(name);
    let tmp = day.join(".copie-en-cours");
    std::fs::copy(src, &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    // Markdown : images voisines, dans « <nom>_images ».
    if let (Some(stem), Some(parent)) = (src.file_stem(), src.parent()) {
        let images = parent.join(format!("{}_images", stem.to_string_lossy()));
        if images.is_dir() {
            let _ = copy_dir(&images, &day.join(images.file_name().unwrap()));
        }
    }
    prune(&dir);
    Ok(Some(dest))
}

/// Sous-dossier de la copie d'origine : le fichier avant tout enregistrement
/// par Text Machine, qui peut ne pas conserver certains contenus de Word ou
/// LibreOffice. Jamais supprimée.
pub const ORIGINAL: &str = "original";

/// Copie `path` dans le sous-dossier « original » s'il n'en contient pas.
/// Renvoie la copie, ou `None`.
pub fn backup_original(root: &Path, path: &str) -> Result<Option<PathBuf>, String> {
    let src = Path::new(path);
    let name = src.file_name().ok_or("Fichier sans nom")?;
    if !src.is_file() {
        return Ok(None);
    }
    let dir = document_dir(root, path);
    let keep = dir.join(ORIGINAL);
    let dest = keep.join(name);
    if dest.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(&keep).map_err(|e| e.to_string())?;
    let _ = std::fs::write(
        dir.join("origine.txt"),
        format!("Sauvegardes de sécurité de Text Machine pour :\n{path}\n"),
    );
    let tmp = keep.join(".copie-en-cours");
    std::fs::copy(src, &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    if let (Some(stem), Some(parent)) = (src.file_stem(), src.parent()) {
        let images = parent.join(format!("{}_images", stem.to_string_lossy()));
        if images.is_dir() {
            let _ = copy_dir(&images, &keep.join(images.file_name().unwrap()));
        }
    }
    Ok(Some(dest))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Jours à conserver parmi `days` (ordre chronologique) : les 14 derniers, puis
/// le dernier de chacun des 12 mois précédents.
fn kept(days: &[String]) -> BTreeSet<String> {
    let mut keep: BTreeSet<String> = days.iter().rev().take(KEEP_DAYS).cloned().collect();
    let mut months = BTreeSet::new();
    for day in days.iter().rev().skip(KEEP_DAYS) {
        let month = day[..7].to_string();
        if months.len() < KEEP_MONTHS && months.insert(month) {
            keep.insert(day.clone());
        }
    }
    keep
}

/// Supprime les jours à ne plus conserver (dossiers AAAA-MM-JJ uniquement).
fn prune(dir: &Path) {
    let mut days = days_in(dir);
    days.sort();
    let keep = kept(&days);
    for day in days {
        if !keep.contains(&day) {
            let _ = std::fs::remove_dir_all(dir.join(&day));
        }
    }
}

fn days_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().to_str().map(str::to_string))
                .filter(|n| is_day(n))
                .collect()
        })
        .unwrap_or_default()
}

/// Copies d'un document, de la plus récente à la plus ancienne.
pub fn list(root: &Path, path: &str) -> Vec<Backup> {
    let Some(name) = Path::new(path).file_name() else {
        return Vec::new();
    };
    let dir = document_dir(root, path);
    let mut days = days_in(&dir);
    days.sort();
    // Jours par ordre antichronologique, puis copie d'origine.
    days.into_iter()
        .rev()
        .chain(std::iter::once(ORIGINAL.to_string()))
        .filter_map(|date| {
            let file = dir.join(&date).join(name);
            let size = std::fs::metadata(&file).ok()?.len();
            Some(Backup {
                date,
                path: file.to_string_lossy().into_owned(),
                size,
            })
        })
        .collect()
}

/// Dossier choisi, sinon « Documents/Text Machine/Sauvegardes ».
fn root(app: &AppHandle, folder: Option<String>) -> Result<PathBuf, String> {
    if let Some(f) = folder.filter(|f| !f.trim().is_empty()) {
        return Ok(PathBuf::from(f));
    }
    let base = app
        .path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| e.to_string())?;
    Ok(base.join("Text Machine").join("Sauvegardes"))
}

/// Dossier des copies d'un document (à lire avant de le renommer).
pub fn dossier_du_document(app: &AppHandle, folder: Option<String>, path: &str) -> Result<PathBuf, String> {
    Ok(document_dir(&root(app, folder)?, path))
}

/// Renomme le dossier des copies et les copies d'un document renommé. Les
/// images d'un Markdown gardent leur nom, cité par le texte. En cas d'erreur,
/// les anciennes copies restent en place.
pub fn deplacer(de: &Path, vers: &Path, ancien: &str, nouveau: &str) {
    if de == vers || !de.is_dir() || vers.exists() || std::fs::rename(de, vers).is_err() {
        return;
    }
    let (Some(avant), Some(apres)) = (Path::new(ancien).file_name(), Path::new(nouveau).file_name()) else {
        return;
    };
    for jour in days_in(vers).into_iter().chain([ORIGINAL.to_string()]) {
        let (a, b) = (vers.join(&jour).join(avant), vers.join(&jour).join(apres));
        if a.is_file() && !b.exists() {
            let _ = std::fs::rename(a, b);
        }
    }
    let _ = std::fs::write(
        vers.join("origine.txt"),
        format!("Sauvegardes de sécurité de Text Machine pour :\n{nouveau}\n"),
    );
    if let Ok(mut last) = LAST.lock() {
        if let Some(moment) = last.as_mut().and_then(|l| l.remove(ancien)) {
            last.as_mut().unwrap().insert(nouveau.to_string(), moment);
        }
    }
}

/// Dossier des sauvegardes, créé au besoin.
#[tauri::command]
pub fn sauvegardes_dossier(app: AppHandle, folder: Option<String>) -> Result<String, String> {
    let dir = root(&app, folder)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Copie du document après un enregistrement (au plus toutes les 10 min).
#[tauri::command]
pub async fn sauvegarder(
    app: AppHandle,
    path: String,
    today: String,
    folder: Option<String>,
    force: Option<bool>,
) -> Result<Option<String>, String> {
    let dir = root(&app, folder)?;
    Ok(backup(&dir, &path, &today, force.unwrap_or(false))?
        .map(|p| p.to_string_lossy().into_owned()))
}

/// Copie d'origine d'un fichier à l'ouverture (une fois par fichier). Pas
/// `async` : doit précéder tout enregistrement.
#[tauri::command]
pub fn sauvegarder_original(
    app: AppHandle,
    path: String,
    folder: Option<String>,
) -> Result<Option<String>, String> {
    let dir = root(&app, folder)?;
    Ok(backup_original(&dir, &path)?.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
pub fn lister_sauvegardes(
    app: AppHandle,
    path: String,
    folder: Option<String>,
) -> Result<Vec<Backup>, String> {
    Ok(list(&root(&app, folder)?, &path))
}

/// Ouvre une copie comme un document sans nom, sans l'ajouter aux fichiers
/// récents.
#[tauri::command]
pub fn ouvrir_sauvegarde(path: String) -> Result<NativeFile, String> {
    crate::formats::read(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_copies_suivent_un_fichier_renomme() {
        let root = std::env::temp_dir().join(format!("tm-copies-renommer-{}", std::process::id()));
        let (avant, apres) = ("/nulle/a.docx", "/nulle/b.docx");
        for jour in ["2026-12-20", "2026-12-21", ORIGINAL] {
            let dir = document_dir(&root, avant).join(jour);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("a.docx"), jour).unwrap();
        }
        deplacer(&document_dir(&root, avant), &document_dir(&root, apres), avant, apres);
        assert!(list(&root, avant).is_empty());
        let dates: Vec<_> = list(&root, apres).into_iter().map(|b| b.date).collect();
        assert_eq!(dates, ["2026-12-21", "2026-12-20", ORIGINAL]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn garde_quatorze_jours_puis_un_par_mois() {
        // Tous les jours du 1er janvier au 17 décembre 2026.
        let mut all = Vec::new();
        for m in 1..=12 {
            for d in 1..=28 {
                if m == 12 && d > 17 {
                    break;
                }
                all.push(format!("2026-{m:02}-{d:02}"));
            }
        }
        let keep = kept(&all);
        // Les 14 derniers jours : du 4 au 17 décembre.
        assert!(keep.contains("2026-12-17") && keep.contains("2026-12-04"));
        assert!(keep.contains("2026-12-03") && !keep.contains("2026-12-02"));
        // Puis le dernier jour de chaque mois précédent (décembre compris, pour
        // le 3 décembre), sur 12 mois.
        assert!(keep.contains("2026-11-28") && keep.contains("2026-01-28"));
        assert!(!keep.contains("2026-11-27"));
        assert_eq!(keep.len(), 14 + 12);
        assert!(is_day("2026-12-17") && !is_day("origine.txt") && !is_day("2026-12-1x"));
    }

    #[test]
    fn copie_relit_liste_et_ne_garde_pas_un_fichier_abime() {
        let tmp = std::env::temp_dir().join(format!("tm-sauvegardes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let doc = tmp.join("Roman.md");
        std::fs::write(&doc, "# Chapitre 1\n\nIl était une fois.\n").unwrap();
        let root = tmp.join("sauvegardes");
        let p = doc.to_string_lossy().into_owned();

        let first = backup(&root, &p, "2026-12-16", false).unwrap().unwrap();
        assert!(std::fs::read_to_string(&first)
            .unwrap()
            .contains("Il était une fois"));
        // Moins de 10 minutes après, avec une copie du jour : aucune copie.
        assert!(backup(&root, &p, "2026-12-16", false).unwrap().is_none());
        // Un autre jour : nouvelle copie.
        std::fs::write(&doc, "# Chapitre 1\n\nIl était deux fois.\n").unwrap();
        backup(&root, &p, "2026-12-17", false).unwrap().unwrap();
        let found = list(&root, &p);
        assert_eq!(
            found.iter().map(|b| b.date.as_str()).collect::<Vec<_>>(),
            ["2026-12-17", "2026-12-16"]
        );
        assert!(document_dir(&root, &p).join("origine.txt").exists());

        // Copie d'origine : faite une fois, jamais remplacée ni supprimée, en
        // fin de liste.
        let original = backup_original(&root, &p).unwrap().unwrap();
        assert!(std::fs::read_to_string(&original).unwrap().contains("deux fois"));
        std::fs::write(&doc, "# Réécrit\n").unwrap();
        assert!(backup_original(&root, &p).unwrap().is_none());
        assert!(std::fs::read_to_string(&original).unwrap().contains("deux fois"));
        assert_eq!(list(&root, &p).last().unwrap().date, ORIGINAL);
        prune(&document_dir(&root, &p));
        assert!(original.exists());

        // Un .docx abîmé ne remplace pas la copie du jour.
        let word = tmp.join("Lettre.docx");
        std::fs::write(&word, b"pas un vrai docx").unwrap();
        let w = word.to_string_lossy().into_owned();
        assert!(backup(&root, &w, "2026-12-17", true).is_err());
        assert!(list(&root, &w).is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
