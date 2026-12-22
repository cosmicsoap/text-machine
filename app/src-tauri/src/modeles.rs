//! Les modèles de l'utilisateur (Fichier > Nouveau à partir d'un modèle…) :
//! de simples documents rangés dans « Documents/Text Machine/Modèles ». On
//! peut en ajouter ou en retirer à la main, depuis le Finder. Ceux que
//! Text Machine propose d'office sont dans l'éditeur (`templates.ts`).

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tm_io_native::NativeFile;

use crate::{empreinte, formats, renommer, un_a_la_fois};

/// Erreur attendue par l'éditeur, qui demande s'il faut remplacer le modèle.
const EXISTE: &str = "TM_MODELE_EXISTE";
/// Les documents que Text Machine sait ouvrir.
const EXTENSIONS: &[&str] = &["docx", "odt", "md", "markdown", "txt", "tmd"];

#[derive(Debug, Serialize, PartialEq)]
pub struct Modele {
    pub name: String,
    pub path: String,
}

fn dossier(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| e.to_string())?;
    Ok(base.join("Text Machine").join("Modèles"))
}

/// Les documents du dossier, par ordre alphabétique (vide s'il n'existe pas).
/// Les fichiers cachés et ceux que Word crée à l'ouverture (« ~$… ») sont ignorés.
fn lister(dir: &Path) -> Vec<Modele> {
    let mut modeles: Vec<Modele> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entree| entree.path())
        .filter(|p| p.is_file())
        .filter_map(|p| {
            let ext = p.extension()?.to_str()?.to_lowercase();
            let name = p.file_stem()?.to_string_lossy().into_owned();
            if !EXTENSIONS.contains(&ext.as_str()) || name.starts_with(['.', '~']) {
                return None;
            }
            Some(Modele { name, path: p.to_string_lossy().into_owned() })
        })
        .collect();
    modeles.sort_by_key(|m| (m.name.to_lowercase(), m.path.clone()));
    modeles
}

/// Écrit le modèle « nom.docx ». Sans `replace`, n'en remplace jamais un autre.
fn enregistrer(dir: &Path, nom: &str, file: &NativeFile, replace: bool) -> Result<PathBuf, String> {
    let chemin = renommer::nouveau_chemin(&dir.join("modele.docx"), nom)?;
    if !replace && chemin.exists() {
        return Err(EXISTE.into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = chemin.to_string_lossy();
    formats::write(&path, file)?;
    // Si ce modèle est aussi le document ouvert, ce n'est pas un autre
    // programme qui l'a modifié.
    empreinte::noter(&path, empreinte::lire(&path));
    Ok(chemin)
}

#[tauri::command(async)]
pub fn modeles_liste(app: AppHandle) -> Result<Vec<Modele>, String> {
    Ok(lister(&dossier(&app)?))
}

/// Le dossier des modèles (créé s'il n'existe pas encore).
#[tauri::command(async)]
pub fn modeles_dossier(app: AppHandle) -> Result<String, String> {
    let dir = dossier(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn modeles_enregistrer(app: AppHandle, name: String, file: NativeFile, replace: bool) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    enregistrer(&dossier(&app)?, &name, &file, replace).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fichier(texte: &str) -> NativeFile {
        serde_json::from_value(serde_json::json!({
            "tabs": [
                { "title": "Un", "document": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": texte }] }] } },
                { "title": "Deux", "document": { "type": "doc", "content": [{ "type": "paragraph" }] } }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn enregistrer_lister_et_relire() {
        let dir = std::env::temp_dir().join(format!("tm-modeles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(lister(&dir).is_empty());

        let chemin = enregistrer(&dir, "Zoé", &fichier("un"), false).unwrap();
        enregistrer(&dir, "article", &fichier("a"), false).unwrap();
        for ignore in [".cache.docx", "~$Zoé.docx", "photo.png"] {
            std::fs::write(dir.join(ignore), "x").unwrap();
        }
        let noms: Vec<String> = lister(&dir).into_iter().map(|m| m.name).collect();
        assert_eq!(noms, ["article", "Zoé"]);

        // Le même nom : refusé, sauf si l'utilisateur a dit oui.
        let texte = || serde_json::to_string(&formats::read_aside(&chemin.to_string_lossy()).unwrap().tabs).unwrap();
        assert_eq!(enregistrer(&dir, "Zoé", &fichier("deux"), false).unwrap_err(), EXISTE);
        assert!(texte().contains("\"un\"") && texte().contains("Deux"));
        enregistrer(&dir, "Zoé", &fichier("deux"), true).unwrap();
        assert!(texte().contains("\"deux\""));
        assert!(enregistrer(&dir, "../dehors", &fichier("x"), true).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
