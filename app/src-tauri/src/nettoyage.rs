//! Aide > Préparer la désinstallation… : ce que Text Machine range sur
//! l'ordinateur en dehors de vos documents, et le moyen de tout effacer
//! avant de supprimer l'application.
//!
//! Ces dossiers portent tous le nom de l'identifiant de l'application
//! (`fr.textmachine.app`) :
//! - Mac : ~/Library/Application Support/… et ~/Library/Caches/… ;
//! - Windows : %APPDATA%\… et %LOCALAPPDATA%\… ;
//! - Linux : ~/.local/share/…, ~/.config/… et ~/.cache/….
//!
//! On n'efface jamais vos documents ni le dossier des sauvegardes de
//! sécurité (Documents/Text Machine/Sauvegardes) : ils sont ailleurs.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager};

/// Les dossiers de l'application (sans doublon : sur Windows, données et
/// réglages sont au même endroit). Un dossier qui ne porte pas le nom de
/// l'identifiant est écarté, par prudence.
fn dossiers(app: &AppHandle) -> Vec<PathBuf> {
    let id = &app.config().identifier;
    let p = app.path();
    let tous = [
        p.app_data_dir(),
        p.app_config_dir(),
        p.app_local_data_dir(),
        p.app_cache_dir(),
    ];
    tous.into_iter()
        .flatten()
        .filter(|d| d.file_name().is_some_and(|n| n == id.as_str()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Taille d'un dossier (ou d'un fichier), en octets. Les liens ne sont pas suivis.
fn taille(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .map(|it| it.flatten().map(|e| taille(&e.path())).sum())
        .unwrap_or(0)
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Etat {
    /// Modèle de la dictée vocale.
    pub dictee: u64,
    /// Correcteur Grammalecte.
    pub correcteur: u64,
    /// Polices importées.
    pub polices: u64,
    /// Historique des versions.
    pub versions: u64,
    /// Tout le reste (réglages, brouillon, fichiers récents, cache…).
    pub reste: u64,
    /// Les dossiers, pour les montrer.
    pub dossiers: Vec<String>,
}

fn etat(dossiers: &[PathBuf], donnees: &Path) -> Etat {
    let dictee = taille(&donnees.join("dictee"));
    let correcteur = taille(&donnees.join("correcteur"));
    let polices = taille(&donnees.join("fonts"));
    let versions = taille(&donnees.join("versions"));
    let total: u64 = dossiers.iter().map(|d| taille(d)).sum();
    Etat {
        dictee,
        correcteur,
        polices,
        versions,
        reste: total.saturating_sub(dictee + correcteur + polices + versions),
        dossiers: dossiers
            .iter()
            .filter(|d| d.exists())
            .map(|d| d.to_string_lossy().into_owned())
            .collect(),
    }
}

#[tauri::command]
pub fn nettoyage_etat(app: AppHandle) -> Result<Etat, String> {
    let donnees = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(etat(&dossiers(&app), &donnees))
}

/// Efface le contenu des dossiers. Sur Windows, le sous-dossier `EBWebView`
/// (le moteur de la fenêtre) est utilisé tant que l'application tourne : on
/// le laisse, l'installeur l'efface (case « Supprimer les données »).
/// Renvoie ce qui n'a pas pu être effacé.
fn effacer(dossiers: &[PathBuf]) -> Vec<String> {
    let mut restes = Vec::new();
    for d in dossiers {
        let Ok(entrees) = std::fs::read_dir(d) else {
            continue;
        };
        for e in entrees.flatten() {
            let path = e.path();
            if cfg!(windows) && e.file_name() == "EBWebView" {
                continue;
            }
            let fait = if path.is_dir() && !path.is_symlink() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if fait.is_err() && path.exists() {
                restes.push(path.to_string_lossy().into_owned());
            }
        }
        // Le dossier lui-même, s'il est vide.
        let _ = std::fs::remove_dir(d);
    }
    restes
}

/// Efface réglages, modules téléchargés, polices importées, historique des
/// versions et brouillon, puis quitte (sinon l'application recréerait ses
/// réglages). Si quelque chose n'a pas pu être effacé, on ne quitte pas et
/// on renvoie la liste.
#[tauri::command]
pub fn nettoyage_tout_effacer(
    app: AppHandle,
    dictee: tauri::State<crate::dictee::Dictee>,
) -> Result<(), String> {
    dictee.liberer();
    let restes = effacer(&dossiers(&app));
    if !restes.is_empty() {
        return Err(restes.join("\n"));
    }
    // Arrêt direct : une sortie ordinaire réécrirait la taille de la fenêtre
    // dans le dossier qu'on vient d'effacer.
    app.cleanup_before_exit();
    std::process::exit(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compte_et_efface_sans_toucher_au_reste() {
        let tmp = std::env::temp_dir().join(format!("tm-nettoyage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let donnees = tmp.join("fr.textmachine.app");
        std::fs::create_dir_all(donnees.join("dictee/modele")).unwrap();
        std::fs::create_dir_all(donnees.join("versions")).unwrap();
        std::fs::write(donnees.join("dictee/modele/a.bin"), vec![0u8; 100]).unwrap();
        std::fs::write(donnees.join("versions/v.json"), vec![0u8; 10]).unwrap();
        std::fs::write(donnees.join("session.json"), vec![0u8; 5]).unwrap();
        // Un document à côté : il ne doit pas être touché.
        std::fs::write(tmp.join("Roman.md"), "texte").unwrap();

        let dossiers = vec![donnees.clone()];
        let e = etat(&dossiers, &donnees);
        assert_eq!((e.dictee, e.versions, e.reste, e.correcteur), (100, 10, 5, 0));

        assert!(effacer(&dossiers).is_empty());
        assert!(!donnees.exists());
        assert!(tmp.join("Roman.md").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
