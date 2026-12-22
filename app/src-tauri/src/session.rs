//! Ce dont l'application se souvient d'une fois sur l'autre : fichiers
//! récents, dernier fichier ouvert, et brouillon du document sans titre.
//!
//! Tout est rangé dans le dossier de configuration de l'application
//! (sur Mac : ~/Library/Application Support/<identifiant>/).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tm_io_native::NativeFile;

const MAX_RECENT: usize = 10;
const SESSION_FILE: &str = "session.json";
const DRAFT_FILE: &str = "brouillon.tmd";

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    /// Fichiers récents, le plus récent en premier.
    pub recent: Vec<String>,
    /// Fichier ouvert à la fermeture (aucun : on reprend le brouillon).
    pub last_file: Option<String>,
    /// Styles de paragraphe choisis pour les nouveaux documents.
    pub default_styles: Option<tm_model::StyleSheet>,
    /// Le dernier fichier, s'il est introuvable au lancement (déplacé, supprimé,
    /// disque débranché) : l'éditeur le dit. Jamais relu depuis le disque.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub missing_file: Option<String>,
}

impl Session {
    /// Note qu'un fichier vient d'être ouvert ou enregistré.
    pub fn remember(&mut self, path: &str) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_string());
        self.recent.truncate(MAX_RECENT);
        self.last_file = Some(path.to_string());
    }

    /// Un fichier a changé de nom : il garde sa place dans la liste.
    pub fn rename(&mut self, from: &str, to: &str) {
        self.recent.retain(|p| p != to);
        for p in self.recent.iter_mut().filter(|p| *p == from) {
            *p = to.to_string();
        }
        if self.last_file.as_deref() == Some(from) {
            self.last_file = Some(to.to_string());
        }
    }

    /// Retire les fichiers qui n'existent plus.
    pub fn prune(&mut self) {
        self.recent.retain(|p| Path::new(p).exists());
        if self
            .last_file
            .as_deref()
            .is_some_and(|p| !Path::new(p).exists())
        {
            self.missing_file = self.last_file.take();
        }
    }
}

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn load(app: &AppHandle) -> Session {
    let mut session = load_raw(app);
    session.prune();
    session
}

/// Comme `load`, sans retirer les fichiers disparus : un fichier qu'on vient
/// de renommer porte encore son ancien nom dans la liste.
pub fn load_raw(app: &AppHandle) -> Session {
    dir(app)
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(SESSION_FILE)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn store(app: &AppHandle, session: &Session) -> Result<(), String> {
    let json = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
    std::fs::write(dir(app)?.join(SESSION_FILE), json).map_err(|e| e.to_string())
}

pub fn draft_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(dir(app)?.join(DRAFT_FILE))
}

pub fn load_draft(app: &AppHandle) -> Option<NativeFile> {
    tm_io_native::open(draft_path(app).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dernier_fichier_introuvable() {
        let mut s = Session { last_file: Some("/nulle/part/Roman.docx".into()), ..Default::default() };
        s.prune();
        assert_eq!(s.last_file, None);
        assert_eq!(s.missing_file.as_deref(), Some("/nulle/part/Roman.docx"));
    }

    #[test]
    fn un_fichier_renomme_garde_sa_place() {
        let mut s = Session { recent: vec!["/x".into(), "/a".into(), "/b".into()], last_file: Some("/a".into()), ..Default::default() };
        s.rename("/a", "/b");
        assert_eq!(s.recent, ["/x", "/b"]);
        assert_eq!(s.last_file.as_deref(), Some("/b"));
    }

    #[test]
    fn fichiers_recents_sans_doublon_et_limites() {
        let mut s = Session::default();
        for i in 0..12 {
            s.remember(&format!("/tmp/{i}.tmd"));
        }
        s.remember("/tmp/5.tmd");
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], "/tmp/5.tmd");
        assert_eq!(s.recent.iter().filter(|p| *p == "/tmp/5.tmd").count(), 1);
        assert_eq!(s.last_file.as_deref(), Some("/tmp/5.tmd"));
    }
}
