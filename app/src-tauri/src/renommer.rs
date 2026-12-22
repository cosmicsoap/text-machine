//! Fichier > Renommer… : le fichier change de nom sur place, et tout ce que
//! Text Machine range à son sujet le suit (historique des versions,
//! sauvegardes de sécurité, fichiers récents, empreinte).
//!
//! Rien n'est jamais remplacé : si le nouveau nom est déjà pris, on refuse.

use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::{empreinte, sauvegardes, session, un_a_la_fois, versions};

/// Le chemin après renommage : même dossier, même extension. Refuse les noms
/// que Windows, Mac ou Linux n'acceptent pas (le fichier peut voyager).
pub fn nouveau_chemin(ancien: &Path, nom: &str) -> Result<PathBuf, String> {
    let ext = ancien.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let mut nom = nom.trim();
    // « Roman.docx » tapé en entier : l'extension n'est pas doublée.
    if !ext.is_empty() {
        let fin = nom.len().saturating_sub(ext.len() + 1);
        if nom.is_char_boundary(fin) && nom[fin..].eq_ignore_ascii_case(&format!(".{ext}")) {
            nom = &nom[..fin];
        }
    }
    let nom = nom.trim_end_matches(['.', ' ']);
    if nom.is_empty() {
        return Err("Le nom du fichier est vide.".into());
    }
    if nom.starts_with('.') || nom.chars().any(|c| "/\\:*?\"<>|".contains(c) || c.is_control()) {
        return Err("Un nom de fichier ne peut pas commencer par un point, ni contenir / \\ : * ? \" < > |".into());
    }
    let complet = if ext.is_empty() { nom.to_string() } else { format!("{nom}.{ext}") };
    Ok(ancien.with_file_name(complet))
}

/// Renomme le fichier, sans jamais en remplacer un autre.
fn renommer(ancien: &Path, nom: &str) -> Result<PathBuf, String> {
    let nouveau = nouveau_chemin(ancien, nom)?;
    if nouveau == ancien {
        return Ok(nouveau);
    }
    if !ancien.is_file() {
        return Err(format!("Fichier introuvable : {}", ancien.display()));
    }
    // « roman » → « Roman » : sur Mac et Windows, c'est le même fichier.
    let meme = || matches!((ancien.canonicalize(), nouveau.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if nouveau.symlink_metadata().is_ok() && !meme() {
        return Err(format!(
            "Un fichier « {} » existe déjà dans ce dossier.",
            nouveau.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    std::fs::rename(ancien, &nouveau).map_err(|e| format!("Impossible de renommer le fichier : {e}"))?;
    Ok(nouveau)
}

/// Renomme le document ouvert et renvoie son nouveau chemin. `folder` : le
/// dossier des sauvegardes de sécurité, s'il a été choisi.
#[tauri::command(async)]
pub fn renommer_document(
    app: AppHandle,
    path: String,
    name: String,
    folder: Option<String>,
) -> Result<String, String> {
    let _verrou = un_a_la_fois();
    // Notés avant : ils dépendent du chemin réel de l'ancien fichier.
    let cle = versions::cle(&path);
    let copies = sauvegardes::dossier_du_document(&app, folder.clone(), &path);
    let nouveau = renommer(Path::new(&path), &name)?.to_string_lossy().into_owned();
    if nouveau == path {
        return Ok(nouveau);
    }
    empreinte::deplacer(&path, &nouveau);
    // Le fichier a son nouveau nom : la suite ne doit plus rien empêcher.
    if let Err(e) = versions::deplacer(&app, &cle, &nouveau) {
        eprintln!("Versions non déplacées : {e}");
    }
    if let (Ok(de), Ok(vers)) = (copies, sauvegardes::dossier_du_document(&app, folder, &nouveau)) {
        sauvegardes::deplacer(&de, &vers, &path, &nouveau);
    }
    let mut s = session::load_raw(&app);
    s.rename(&path, &nouveau);
    let _ = session::store(&app, &s);
    Ok(nouveau)
}

/// Fichier > Montrer dans le Finder (l'Explorateur, le gestionnaire de fichiers).
#[tauri::command(async)]
pub fn montrer_fichier(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !Path::new(&path).exists() {
        return Err(format!("Fichier introuvable : {path}"));
    }
    app.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_acceptes_et_refuses() {
        let chemin = |nom: &str| nouveau_chemin(Path::new("/d/Roman.docx"), nom).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(chemin(" Été ").unwrap(), "/d/Été.docx");
        assert_eq!(chemin("Suite.DOCX").unwrap(), "/d/Suite.docx");
        assert_eq!(chemin("Roman v1.2").unwrap(), "/d/Roman v1.2.docx");
        assert_eq!(chemin("é").unwrap(), "/d/é.docx");
        for refuse in ["", "  ", "...", ".docx", "a/b", "a\\b", "a:b", "../x", ".cache"] {
            assert!(chemin(refuse).is_err(), "{refuse}");
        }
    }

    #[test]
    fn ne_remplace_jamais_un_autre_fichier() {
        let dir = std::env::temp_dir().join(format!("tm-renommer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.md"), dir.join("b.md"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(renommer(&a, "b").unwrap_err().contains("existe déjà"));
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        assert_eq!(renommer(&a, "c").unwrap(), dir.join("c.md"));
        assert!(!a.exists());
        assert!(renommer(&a, "d").unwrap_err().contains("introuvable"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
