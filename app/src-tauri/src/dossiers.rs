//! Dossiers visibles de l'application, dans Documents.

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const NOM: &str = "Typing Machine";
/// Nom de l'application jusqu'au 29 décembre 2026.
const ANCIEN_NOM: &str = "Text Machine";

/// « Documents/Typing Machine/<sous_dossier> ». Un dossier créé sous l'ancien
/// nom reste utilisé tant que le nouveau n'existe pas : rien n'est déplacé,
/// donc les liens et les fichiers récents restent valables.
pub fn dans_documents(app: &AppHandle, sous_dossier: &str) -> Result<PathBuf, String> {
    let base = app
        .path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| e.to_string())?;
    Ok(choisir(&base, sous_dossier))
}

fn choisir(base: &Path, sous_dossier: &str) -> PathBuf {
    let nouveau = base.join(NOM).join(sous_dossier);
    let ancien = base.join(ANCIEN_NOM).join(sous_dossier);
    if !nouveau.exists() && ancien.is_dir() {
        ancien
    } else {
        nouveau
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garde_le_dossier_de_l_ancien_nom() {
        let base = std::env::temp_dir().join(format!("tm-dossiers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let nouveau = base.join("Typing Machine/Modèles");
        let ancien = base.join("Text Machine/Modèles");
        assert_eq!(choisir(&base, "Modèles"), nouveau);
        std::fs::create_dir_all(&ancien).unwrap();
        assert_eq!(choisir(&base, "Modèles"), ancien);
        assert_eq!(choisir(&base, "Sauvegardes"), base.join("Typing Machine/Sauvegardes"));
        std::fs::create_dir_all(&nouveau).unwrap();
        assert_eq!(choisir(&base, "Modèles"), nouveau);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
