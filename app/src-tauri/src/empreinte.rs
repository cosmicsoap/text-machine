//! Détecte la modification d'un fichier ouvert par un autre programme, pour ne
//! pas l'écraser.
//!
//! L'empreinte (date, taille, hachage du contenu) est notée à chaque ouverture
//! et à chaque enregistrement, puis comparée avant d'écrire. Un changement de
//! date seul (copie, synchronisation) est ignoré.

use std::collections::HashMap;
use std::hash::Hasher;
use std::sync::Mutex;
use std::time::SystemTime;

/// Erreur renvoyée à l'éditeur à la place d'un enregistrement (voir main.ts).
pub const FICHIER_MODIFIE: &str = "TM_FICHIER_MODIFIE_AILLEURS";

#[derive(Debug, Clone, PartialEq)]
pub struct Empreinte {
    date: Option<SystemTime>,
    taille: u64,
    contenu: u64,
}

static CONNUES: Mutex<Option<HashMap<String, Empreinte>>> = Mutex::new(None);

/// Empreinte du fichier sur le disque (`None` : illisible ou absent).
pub fn lire(path: &str) -> Option<Empreinte> {
    // Date lue avant le contenu : si le fichier change pendant la lecture, elle
    // ne correspondra plus et le contenu sera revérifié.
    let meta = std::fs::metadata(path).ok()?;
    let octets = std::fs::read(path).ok()?;
    let mut resume = std::collections::hash_map::DefaultHasher::new();
    resume.write(&octets);
    Some(Empreinte {
        date: meta.modified().ok(),
        taille: octets.len() as u64,
        contenu: resume.finish(),
    })
}

/// Note l'empreinte d'un fichier ouvert ou écrit.
pub fn noter(path: &str, empreinte: Option<Empreinte>) {
    let mut connues = CONNUES.lock().unwrap_or_else(|e| e.into_inner());
    let connues = connues.get_or_insert_with(HashMap::new);
    match empreinte {
        Some(e) => connues.insert(path.to_string(), e),
        None => connues.remove(path),
    };
}

/// Reporte l'empreinte d'un fichier renommé.
pub fn deplacer(ancien: &str, nouveau: &str) {
    let connue = {
        let mut connues = CONNUES.lock().unwrap_or_else(|e| e.into_inner());
        connues.as_mut().and_then(|c| c.remove(ancien))
    };
    noter(nouveau, connue);
}

/// Indique si le fichier a changé depuis la dernière empreinte notée. Faux s'il
/// n'a jamais été ouvert ou s'il n'existe plus (l'enregistrement le recrée).
pub fn modifie_ailleurs(path: &str) -> bool {
    let connue = {
        let connues = CONNUES.lock().unwrap_or_else(|e| e.into_inner());
        connues.as_ref().and_then(|c| c.get(path).cloned())
    };
    let Some(connue) = connue else { return false };
    let Ok(meta) = std::fs::metadata(path) else { return false };
    // Même date et même taille : pas de relecture.
    if meta.len() == connue.taille && meta.modified().ok() == connue.date {
        return false;
    }
    let Some(actuelle) = lire(path) else { return false };
    if actuelle.contenu == connue.contenu && actuelle.taille == connue.taille {
        // Seule la date a changé : nouvelle empreinte notée, pour éviter une
        // relecture.
        noter(path, Some(actuelle));
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repere_un_contenu_change_mais_pas_une_simple_date() {
        let fichier = std::env::temp_dir().join(format!("tm-empreinte-{}.md", std::process::id()));
        let path = fichier.to_str().unwrap();
        std::fs::write(path, "un").unwrap();
        assert!(!modifie_ailleurs(path), "fichier jamais ouvert");
        noter(path, lire(path));
        assert!(!modifie_ailleurs(path));

        // Réécrit à l'identique, avec une autre date.
        let plus_tard = SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(plus_tard).unwrap();
        assert!(!modifie_ailleurs(path));

        // Même taille, autre contenu.
        std::fs::write(path, "de").unwrap();
        assert!(modifie_ailleurs(path));
        assert!(modifie_ailleurs(path), "toujours vrai tant que rien n'est noté");
        noter(path, lire(path));
        assert!(!modifie_ailleurs(path));

        std::fs::remove_file(path).unwrap();
        assert!(!modifie_ailleurs(path), "fichier supprimé : on le recrée");
    }
}
