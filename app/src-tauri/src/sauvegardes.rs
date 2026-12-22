//! Sauvegardes de sécurité : une copie du fichier lui-même (Word, Markdown…),
//! une par jour, dans un dossier à part. Si le document s'abîme ou disparaît,
//! on retrouve celui de la veille (ou d'avant).
//!
//! Ce n'est ni l'enregistrement automatique (qui écrit dans le fichier), ni
//! les versions (instantanés gardés par Text Machine) : c'est une copie du
//! fichier tel qu'il est sur le disque, qu'on peut ouvrir avec n'importe
//! quelle application, même sans Text Machine.
//!
//! Rangement :
//!
//! ```text
//! <dossier des sauvegardes>/
//!   Roman (1a2b3c4d)/          un dossier par document (nom + code du chemin)
//!     origine.txt              où était le document
//!     2026-12-17/Roman.docx    la copie du jour (remplacée au fil de la journée)
//!     2026-12-16/Roman.docx
//! ```
//!
//! Une copie n'est faite que si le fichier enregistré se relit correctement
//! (un fichier abîmé n'écrase pas la bonne copie du jour), et au plus toutes
//! les 10 minutes pour un même document. On garde les 14 derniers jours, puis
//! un jour par mois (le dernier) pendant un an.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tm_io_native::NativeFile;

/// Jours gardés en entier.
const KEEP_DAYS: usize = 14;
/// Mois gardés ensuite (un jour par mois).
const KEEP_MONTHS: usize = 12;
/// Délai entre deux copies d'un même document.
const EVERY: Duration = Duration::from_secs(10 * 60);

/// Dernière copie de chaque document (chemin → moment).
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

/// Le dossier des sauvegardes d'un document.
pub fn document_dir(root: &Path, path: &str) -> PathBuf {
    let stem = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Document".into());
    // Pas de caractères gênants dans un nom de dossier.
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

/// Un nom de jour valable (AAAA-MM-JJ) : rien d'autre n'est écrit ni effacé.
fn is_day(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Copie `path` dans le dossier du jour `today`, si le fichier se relit.
/// `force` : sans attendre les 10 minutes. Renvoie la copie faite, ou None
/// si ce n'était pas encore le moment.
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
    // Un fichier qui ne se relit pas n'est pas copié : la bonne copie reste.
    crate::formats::read(path)
        .map_err(|e| format!("Pas de sauvegarde, le fichier ne se relit pas : {e}"))?;

    std::fs::create_dir_all(&day).map_err(|e| e.to_string())?;
    let _ = std::fs::write(
        dir.join("origine.txt"),
        format!("Sauvegardes de sécurité de Text Machine pour :\n{path}\n"),
    );
    // Copie dans un fichier temporaire, puis renommage : jamais de copie à moitié écrite.
    let dest = day.join(name);
    let tmp = day.join(".copie-en-cours");
    std::fs::copy(src, &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    // Markdown : les images sont à côté, dans « <nom>_images ».
    if let (Some(stem), Some(parent)) = (src.file_stem(), src.parent()) {
        let images = parent.join(format!("{}_images", stem.to_string_lossy()));
        if images.is_dir() {
            let _ = copy_dir(&images, &day.join(images.file_name().unwrap()));
        }
    }
    prune(&dir);
    Ok(Some(dest))
}

/// Sous-dossier de la copie d'origine : le fichier tel qu'il était la
/// première fois que Text Machine l'a ouvert, avant tout enregistrement.
/// Un fichier fait avec Word ou LibreOffice peut contenir des choses que
/// Text Machine ne sait pas garder : cette copie-là n'est jamais effacée.
pub const ORIGINAL: &str = "original";

/// Copie `path` tel quel dans le dossier « original » du document, s'il
/// n'y en a pas déjà une. Renvoie la copie faite, ou None.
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

/// Jours à garder parmi `days` (triés du plus ancien au plus récent) : les
/// 14 derniers, puis le dernier jour de chacun des 12 mois d'avant.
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

/// Efface les jours qu'on ne garde plus (seulement des dossiers AAAA-MM-JJ).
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

/// Les copies d'un document, de la plus récente à la plus ancienne.
pub fn list(root: &Path, path: &str) -> Vec<Backup> {
    let Some(name) = Path::new(path).file_name() else {
        return Vec::new();
    };
    let dir = document_dir(root, path);
    let mut days = days_in(&dir);
    days.sort();
    // Les jours, du plus récent au plus ancien, puis la copie d'origine.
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

/// Le dossier choisi, ou à défaut « Documents/Text Machine/Sauvegardes ».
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

/// Le dossier des copies d'un document (à demander avant de le renommer).
pub fn dossier_du_document(app: &AppHandle, folder: Option<String>, path: &str) -> Result<PathBuf, String> {
    Ok(document_dir(&root(app, folder)?, path))
}

/// Le document a changé de nom : le dossier de ses copies le suit, et les
/// copies prennent le nouveau nom (sinon la liste ne les trouverait plus).
/// Les images d'un Markdown gardent le leur : le texte copié les cite.
/// En cas de souci, les anciennes copies restent où elles étaient.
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

/// Le dossier des sauvegardes (créé s'il n'existe pas encore).
#[tauri::command]
pub fn sauvegardes_dossier(app: AppHandle, folder: Option<String>) -> Result<String, String> {
    let dir = root(&app, folder)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Copie du document qui vient d'être enregistré (au plus toutes les 10 min).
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

/// Copie d'origine d'un fichier qu'on vient d'ouvrir (une seule fois par
/// fichier). Pas `async` : elle passe avant tout enregistrement qui suit.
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

/// Ouvre une copie sans l'ajouter aux fichiers récents : elle s'affiche
/// comme un document sans nom, à enregistrer ailleurs pour la garder.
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
        // Puis le dernier jour de chaque mois d'avant (décembre compris, pour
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
        // Moins de 10 minutes après, et la copie du jour existe : rien.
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

        // La copie d'origine : faite une seule fois, jamais remplacée, en
        // dernier dans la liste, et jamais effacée par le ménage.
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
