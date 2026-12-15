//! Correcteur français de Text Machine : Grammalecte, installé à la demande.
//!
//! Grammalecte (https://grammalecte.net, d'Olivier R.) est un correcteur
//! grammatical libre, sous licence GPL 3. Text Machine ne le contient pas :
//! quand on choisit de l'installer, l'application télécharge l'extension
//! officielle de Grammalecte pour Firefox (un fichier .xpi, c'est-à-dire un
//! .zip), depuis le site des extensions de Mozilla, et en garde les fichiers
//! JavaScript et les dictionnaires dans son dossier.
//!
//! Ensuite, `code_du_correcteur` assemble ces fichiers en un seul
//! programme JavaScript, que l'éditeur fait tourner à part (un « worker »,
//! voir app/src/grammar.ts), sans bloquer la frappe.
//!
//! Le dossier d'installation contient les fichiers listés dans `SCRIPTS` et `DONNEES`,
//! et `installe.txt`, écrit en dernier (sans lui, l'installation est
//! considérée comme inachevée).

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Mention de licence à afficher (guide > Licences) : nom, résumé, texte.
pub const LICENCES: &[(&str, &str, &str)] = &[(
    "Grammalecte",
    "correcteur grammatical français, © Olivier R., licence GPL 3. Il n'est pas inclus dans Text Machine : il est téléchargé (extension officielle pour Firefox) seulement si vous installez le correcteur.",
    "Grammalecte, © Olivier R.\nhttps://grammalecte.net\n\nLicence publique générale GNU, version 3 (GPL-3.0) :\nhttps://www.gnu.org/licenses/gpl-3.0.html\n\nText Machine télécharge l'extension officielle de Grammalecte pour Firefox, version 2.3.0, depuis addons.mozilla.org, et utilise ses fichiers sans les modifier. Le code source de Grammalecte est disponible sur https://grammalecte.net.",
)];

/// Version de Grammalecte installée.
pub const VERSION: &str = "2.3.0";

/// L'extension officielle pour Firefox, version 2.3.0 (fichier fixe : il ne
/// change jamais à cette adresse).
pub const ADRESSE: &str = "https://addons.mozilla.org/firefox/downloads/file/4643560/grammalecte_fr-2.3.0.xpi";
/// Empreinte SHA-256 de ce fichier : un fichier différent est refusé.
pub const SHA256: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// Taille approximative (pour la barre de progression si le serveur ne la donne pas).
const TAILLE: u64 = 7_200_000;

/// Ce qui est écrit dans `installe.txt`.
const MARQUE: &str = "grammalecte-fr 2.3.0";

/// Fichiers gardés, dans l'ordre où le programme doit les charger.
const SCRIPTS: [&str; 18] = [
    "grammalecte/graphspell/helpers.js",
    "grammalecte/graphspell/str_transform.js",
    "grammalecte/graphspell/char_player.js",
    "grammalecte/graphspell/lexgraph_fr.js",
    "grammalecte/graphspell/ibdawg.js",
    "grammalecte/graphspell/spellchecker.js",
    "grammalecte/text.js",
    "grammalecte/graphspell/tokenizer.js",
    "grammalecte/fr/conj.js",
    "grammalecte/fr/mfsp.js",
    "grammalecte/fr/phonet.js",
    "grammalecte/fr/thesaurus.js",
    "grammalecte/fr/cregex.js",
    "grammalecte/fr/gc_options.js",
    "grammalecte/fr/gc_functions.js",
    "grammalecte/fr/gc_rules.js",
    "grammalecte/fr/gc_rules_graph.js",
    "grammalecte/fr/gc_engine.js",
];

/// Les données lues par le programme au démarrage (`helpers.loadFile`).
const DONNEES: [&str; 6] = [
    "grammalecte/fr/conj_data.json",
    "grammalecte/fr/phonet_data.json",
    "grammalecte/fr/mfsp_data.json",
    "grammalecte/fr/thesaurus1_data.json",
    "grammalecte/fr/thesaurus2_data.json",
    "grammalecte/graphspell/_dictionaries/fr-allvars.json",
];

/// Nom sous lequel un fichier de l'extension est rangé (tous dans le même dossier).
fn nom_range(chemin: &str) -> &str {
    chemin.rsplit('/').next().unwrap_or(chemin)
}

/// Dossier d'installation du correcteur.
pub struct Dossier(pub PathBuf);

impl Dossier {
    fn marque(&self) -> PathBuf {
        self.0.join("installe.txt")
    }

    pub fn installe(&self) -> bool {
        fs::read_to_string(self.marque()).is_ok_and(|m| m.trim() == MARQUE)
    }
}

/// Où en est l'installation (pour la barre de progression).
#[derive(Clone, Debug, serde::Serialize)]
pub struct Progression {
    pub etape: String,
    pub fait: u64,
    pub total: u64,
}

#[derive(Debug)]
pub enum Erreur {
    /// L'utilisateur a cliqué sur « Annuler ».
    Annule,
    Message(String),
}

impl std::fmt::Display for Erreur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Erreur::Annule => write!(f, "installation annulée"),
            Erreur::Message(m) => write!(f, "{m}"),
        }
    }
}

impl From<io::Error> for Erreur {
    fn from(e: io::Error) -> Self {
        Erreur::Message(e.to_string())
    }
}

/// Télécharge et installe le correcteur dans `dossier`. En cas d'échec ou
/// d'annulation, rien d'inachevé ne reste sur le disque.
pub fn installer(dossier: &Dossier, annule: &AtomicBool, mut progres: impl FnMut(Progression)) -> Result<(), Erreur> {
    let resultat = (|| {
        if dossier.0.exists() {
            fs::remove_dir_all(&dossier.0)?;
        }
        fs::create_dir_all(&dossier.0)?;
        let archive = dossier.0.join("grammalecte.xpi");
        telecharger(&archive, annule, |fait, total| {
            progres(Progression { etape: "Téléchargement de Grammalecte…".into(), fait, total })
        })?;
        progres(Progression { etape: "Installation…".into(), fait: 1, total: 1 });
        extraire(&archive, &dossier.0)?;
        fs::remove_file(&archive)?;
        fs::write(dossier.marque(), MARQUE)?;
        Ok(())
    })();
    if resultat.is_err() {
        let _ = fs::remove_dir_all(&dossier.0);
    }
    resultat
}

/// Supprime le correcteur.
pub fn desinstaller(dossier: &Dossier) -> io::Result<()> {
    if dossier.0.exists() {
        fs::remove_dir_all(&dossier.0)?;
    }
    Ok(())
}

fn client() -> Result<reqwest::blocking::Client, Erreur> {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(120))
        .user_agent("Text Machine")
        .build()
        .map_err(|e| Erreur::Message(format!("connexion impossible : {e}")))
}

/// Télécharge l'extension dans `cible`, en vérifiant son empreinte.
fn telecharger(cible: &Path, annule: &AtomicBool, mut recu: impl FnMut(u64, u64)) -> Result<(), Erreur> {
    let echec = |e: &dyn std::fmt::Display| Erreur::Message(format!("téléchargement de Grammalecte impossible : {e}"));
    let mut reponse = client()?.get(ADRESSE).send().map_err(|e| echec(&e))?;
    if !reponse.status().is_success() {
        return Err(echec(&reponse.status()));
    }
    let total = reponse.content_length().unwrap_or(TAILLE);
    let mut fichier = io::BufWriter::new(fs::File::create(cible)?);
    let mut empreinte = Sha256::new();
    let mut tampon = vec![0u8; 128 * 1024];
    let mut fait = 0u64;
    loop {
        if annule.load(Ordering::Relaxed) {
            return Err(Erreur::Annule);
        }
        let n = match reponse.read(&mut tampon) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(echec(&e)),
        };
        empreinte.update(&tampon[..n]);
        fichier.write_all(&tampon[..n])?;
        fait += n as u64;
        recu(fait, total.max(fait));
    }
    fichier.flush()?;
    let obtenu: String = empreinte.finalize().iter().map(|o| format!("{o:02x}")).collect();
    if obtenu != SHA256 {
        return Err(Erreur::Message(format!(
            "le fichier de Grammalecte téléchargé ne correspond pas à l'original (empreinte {obtenu}) : réessayez plus tard"
        )));
    }
    Ok(())
}

/// Garde, de l'extension, les scripts et les données du correcteur.
fn extraire(archive: &Path, vers: &Path) -> Result<(), Erreur> {
    let mut zip = zip::ZipArchive::new(io::BufReader::new(fs::File::open(archive)?))
        .map_err(|e| Erreur::Message(format!("archive de Grammalecte illisible : {e}")))?;
    for chemin in SCRIPTS.iter().chain(DONNEES.iter()) {
        let mut entree = zip
            .by_name(chemin)
            .map_err(|_| Erreur::Message(format!("fichier {chemin} absent de l'extension Grammalecte")))?;
        let mut sortie = io::BufWriter::new(fs::File::create(vers.join(nom_range(chemin)))?);
        io::copy(&mut entree, &mut sortie)?;
        sortie.flush()?;
    }
    Ok(())
}

/// Le programme du correcteur, prêt à tourner dans un « worker » : les
/// données (en tête, dans `GRAMMALECTE_FICHIERS`), puis les scripts de
/// Grammalecte dans l'ordre. L'éditeur y ajoute sa propre partie (les
/// messages échangés avec la page).
pub fn code_du_correcteur(dossier: &Dossier) -> io::Result<String> {
    let mut donnees = serde_json::Map::new();
    for chemin in DONNEES {
        let texte = fs::read_to_string(dossier.0.join(nom_range(chemin)))?;
        donnees.insert(chemin.to_string(), serde_json::Value::String(texte));
    }
    let mut code = String::from("\"use strict\";\nconst GRAMMALECTE_FICHIERS = ");
    code.push_str(&serde_json::Value::Object(donnees).to_string());
    code.push_str(";\n");
    for chemin in SCRIPTS {
        code.push_str(&format!("\n// --- {chemin}\n"));
        code.push_str(&fs::read_to_string(dossier.0.join(nom_range(chemin)))?);
        code.push_str("\n;\n");
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_ranges_uniques() {
        let mut noms: Vec<&str> = SCRIPTS.iter().chain(DONNEES.iter()).map(|c| nom_range(c)).collect();
        let n = noms.len();
        noms.sort();
        noms.dedup();
        assert_eq!(noms.len(), n);
    }

    #[test]
    fn extrait_et_assemble() {
        let tmp = std::env::temp_dir().join(format!("tm-correcteur-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        // Une petite extension factice avec tous les fichiers attendus.
        let archive = tmp.join("x.xpi");
        {
            let mut z = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            for chemin in SCRIPTS.iter().chain(DONNEES.iter()) {
                z.start_file(*chemin, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(if chemin.ends_with(".json") { b"{\"a\":1}" } else { b"var x = 1;" }).unwrap();
            }
            z.start_file("autre.txt", zip::write::SimpleFileOptions::default()).unwrap();
            z.finish().unwrap();
        }
        let dossier = Dossier(tmp.join("correcteur"));
        fs::create_dir_all(&dossier.0).unwrap();
        extraire(&archive, &dossier.0).unwrap();
        assert!(!dossier.0.join("autre.txt").exists());
        let code = code_du_correcteur(&dossier).unwrap();
        assert!(code.contains("\"grammalecte/fr/conj_data.json\":\"{\\\"a\\\":1}\""));
        assert_eq!(code.matches("var x = 1;").count(), SCRIPTS.len());
        fs::remove_dir_all(&tmp).unwrap();
    }
}
