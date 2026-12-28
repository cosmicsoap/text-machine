//! Commandes du correcteur français Grammalecte, appelées par
//! `app/src/grammar.ts`.
//!
//! Grammalecte est téléchargé à la demande (crate `tm-correcteur`), puis
//! s'exécute dans l'éditeur, hors ligne, à partir du code renvoyé par
//! `correcteur_code`.
//!
//! Événement émis pendant l'installation : « correcteur-progression ».

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tm_correcteur::{Dossier, Erreur};

/// Signal d'annulation de l'installation en cours.
#[derive(Default)]
pub struct Correcteur {
    installation: Mutex<Option<Arc<AtomicBool>>>,
}

fn dossier(app: &AppHandle) -> Result<Dossier, String> {
    let base = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(Dossier(base.join("correcteur")))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Etat {
    installe: bool,
    version: &'static str,
    installation_en_cours: bool,
}

#[tauri::command]
pub fn correcteur_etat(app: AppHandle, etat: tauri::State<Correcteur>) -> Result<Etat, String> {
    Ok(Etat {
        installe: dossier(&app)?.installe(),
        version: tm_correcteur::VERSION,
        installation_en_cours: etat.installation.lock().unwrap().is_some(),
    })
}

/// Télécharge et installe Grammalecte. Se termine à la fin de l'installation ou
/// à son annulation.
#[tauri::command]
pub async fn correcteur_installer(app: AppHandle) -> Result<(), String> {
    let etat = app.state::<Correcteur>();
    let annule = Arc::new(AtomicBool::new(false));
    {
        let mut en_cours = etat.installation.lock().unwrap();
        if en_cours.is_some() {
            return Err("l'installation est déjà en cours".into());
        }
        *en_cours = Some(annule.clone());
    }
    let d = dossier(&app)?;
    let app2 = app.clone();
    let resultat = tauri::async_runtime::spawn_blocking(move || {
        tm_correcteur::installer(&d, &annule, |p| {
            let _ = app2.emit("correcteur-progression", p);
        })
    })
    .await
    .map_err(|e| e.to_string());
    *etat.installation.lock().unwrap() = None;
    match resultat? {
        Ok(()) => Ok(()),
        Err(Erreur::Annule) => Err("annulé".into()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub fn correcteur_annuler_installation(etat: tauri::State<Correcteur>) {
    if let Some(annule) = etat.installation.lock().unwrap().as_ref() {
        annule.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn correcteur_desinstaller(app: AppHandle) -> Result<(), String> {
    tm_correcteur::desinstaller(&dossier(&app)?).map_err(|e| e.to_string())
}

/// Code du correcteur et de ses dictionnaires (une vingtaine de Mo), lu une
/// fois à son démarrage.
#[tauri::command]
pub async fn correcteur_code(app: AppHandle) -> Result<String, String> {
    let d = dossier(&app)?;
    if !d.installe() {
        return Err("le correcteur n'est pas installé".into());
    }
    tauri::async_runtime::spawn_blocking(move || tm_correcteur::code_du_correcteur(&d))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
