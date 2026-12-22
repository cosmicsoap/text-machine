//! Ce dont l'application se souvient d'une fois sur l'autre : fichiers
//! récents, documents ouverts, et brouillons des documents sans titre.
//!
//! Tout est rangé dans le dossier de configuration de l'application
//! (sur Mac : ~/Library/Application Support/<identifiant>/).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tm_io_native::NativeFile;

const MAX_RECENT: usize = 10;
const SESSION_FILE: &str = "session.json";
/// Le brouillon des versions d'avant les documents multiples (identifiant vide).
const DRAFT_FILE: &str = "brouillon.tmd";
const DRAFT_PREFIX: &str = "brouillon-";

/// Plusieurs commandes modifient la session en même temps (un enregistrement,
/// un onglet qui s'ouvre) : chacune lit et réécrit le fichier à son tour.
static VERROU: Mutex<()> = Mutex::new(());

fn verrou() -> MutexGuard<'static, ()> {
    VERROU.lock().unwrap_or_else(|e| e.into_inner())
}

/// Un document ouvert : un fichier, ou un brouillon (document sans titre).
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenDoc {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Identifiant du brouillon ("" : l'ancien brouillon unique).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
}

/// Les documents ouverts dans une fenêtre, dans l'ordre des onglets.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenDocs {
    pub docs: Vec<OpenDoc>,
    /// Rang du document affiché.
    pub active: usize,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    /// Fichiers récents, le plus récent en premier.
    pub recent: Vec<String>,
    /// Fichier ouvert à la fermeture (aucun : on reprend le brouillon).
    pub last_file: Option<String>,
    /// Documents ouverts, par fenêtre (la principale s'appelle « main »).
    /// Un fichier disparu y reste : l'éditeur le dit quand on veut le voir.
    pub windows: BTreeMap<String, OpenDocs>,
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
        for doc in self.windows.values_mut().flat_map(|w| w.docs.iter_mut()) {
            if doc.path.as_deref() == Some(from) {
                doc.path = Some(to.to_string());
            }
        }
    }

    /// Ajoute les brouillons présents sur le disque mais dans aucune fenêtre
    /// (session abîmée ou perdue) : un texte n'est jamais oublié en silence.
    fn adopt_drafts(&mut self, drafts: Vec<String>) {
        for id in drafts {
            let known = self.windows.values().flat_map(|w| &w.docs).any(|d| d.draft.as_deref() == Some(id.as_str()));
            if !known {
                self.windows.entry("main".into()).or_default().docs.push(OpenDoc { path: None, draft: Some(id) });
            }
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

/// La session telle qu'au lancement : sans les fichiers récents disparus, et
/// avec tous les brouillons.
pub fn load(app: &AppHandle) -> Session {
    let _verrou = verrou();
    let mut session = read(app);
    session.prune();
    session.adopt_drafts(dir(app).map(|d| drafts_in(&d)).unwrap_or_default());
    session
}

/// Les documents ouverts, fenêtre par fenêtre.
pub fn windows(app: &AppHandle) -> BTreeMap<String, OpenDocs> {
    let _verrou = verrou();
    read(app).windows
}

/// Modifie la session enregistrée. Les fichiers disparus n'en sont pas
/// retirés ici : un fichier qu'on renomme porte encore son ancien nom.
pub fn update(app: &AppHandle, change: impl FnOnce(&mut Session)) -> Result<(), String> {
    let _verrou = verrou();
    let mut session = read(app);
    change(&mut session);
    let json = serde_json::to_string_pretty(&session).map_err(|e| e.to_string())?;
    // À côté puis à la place : une coupure de courant ne laisse pas un
    // fichier à moitié écrit.
    let file = dir(app)?.join(SESSION_FILE);
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, file).map_err(|e| e.to_string())
}

fn read(app: &AppHandle) -> Session {
    dir(app)
        .ok()
        .and_then(|d| std::fs::read_to_string(d.join(SESSION_FILE)).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Le nom du fichier d'un brouillon. L'identifiant vient de l'éditeur :
/// lettres et chiffres seulement, il ne peut pas désigner un autre dossier.
fn draft_name(id: &str) -> Result<String, String> {
    if id.is_empty() {
        return Ok(DRAFT_FILE.into());
    }
    if id.len() > 40 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Identifiant de brouillon invalide.".into());
    }
    Ok(format!("{DRAFT_PREFIX}{id}.tmd"))
}

/// Les identifiants des brouillons d'un dossier (sauf l'ancien brouillon
/// unique, qui a pu rester là alors qu'il ne servait plus).
fn drafts_in(dir: &Path) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_prefix(DRAFT_PREFIX)?.strip_suffix(".tmd")?.to_string();
            (!id.is_empty() && draft_name(&id).is_ok()).then_some(id)
        })
        .collect();
    ids.sort();
    ids
}

pub fn draft_path(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    Ok(dir(app)?.join(draft_name(id)?))
}

pub fn load_draft(app: &AppHandle, id: &str) -> Option<NativeFile> {
    tm_io_native::open(draft_path(app, id).ok()?).ok()
}

/// Efface un brouillon qui ne sert plus.
pub fn delete_draft(app: &AppHandle, id: &str) -> Result<(), String> {
    match std::fs::remove_file(draft_path(app, id)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// `path` est-il le même fichier qu'un de ceux de la liste, même écrit
/// autrement (majuscules, raccourci vers un dossier…) ? Rend son rang.
pub fn same_file(path: &str, others: &[String]) -> Option<usize> {
    let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    let path = real(path);
    others.iter().position(|o| real(o) == path)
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

    #[test]
    fn brouillons_noms_et_oublies() {
        assert_eq!(draft_name("").unwrap(), "brouillon.tmd");
        assert_eq!(draft_name("ab12").unwrap(), "brouillon-ab12.tmd");
        assert!(draft_name("../x").is_err());

        let dir = std::env::temp_dir().join(format!("tm-brouillons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for nom in ["brouillon.tmd", "brouillon-a1.tmd", "brouillon-b2.tmd", "session.json"] {
            std::fs::write(dir.join(nom), "x").unwrap();
        }
        assert_eq!(drafts_in(&dir), ["a1", "b2"]);
        let mut s = Session::default();
        s.windows.insert("main".into(), OpenDocs { docs: vec![OpenDoc { path: None, draft: Some("a1".into()) }], active: 0 });
        s.adopt_drafts(drafts_in(&dir));
        let ids: Vec<_> = s.windows["main"].docs.iter().map(|d| d.draft.clone().unwrap()).collect();
        assert_eq!(ids, ["a1", "b2"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn meme_fichier_ecrit_autrement() {
        let dir = std::env::temp_dir().join(format!("tm-meme-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join("a.md"), "a").unwrap();
        let p = |s: &str| dir.join(s).to_string_lossy().into_owned();
        assert_eq!(same_file(&p("sous/../a.md"), &[p("b.md"), p("a.md")]), Some(1));
        assert_eq!(same_file(&p("b.md"), &[p("a.md")]), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn une_ancienne_session_se_lit_encore() {
        let s: Session = serde_json::from_str(r#"{"recent":["/a"],"lastFile":"/a","defaultStyles":null}"#).unwrap();
        assert!(s.windows.is_empty());
        assert_eq!(s.last_file.as_deref(), Some("/a"));
    }
}
