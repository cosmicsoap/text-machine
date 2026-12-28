//! Installation du module de dictée : téléchargement, vérification et
//! décompression du moteur et du modèle, dans le dossier de l'application.
//!
//! Le moteur et le détecteur de voix viennent des releases GitHub de
//! sherpa-onnx, le modèle du dépôt Hugging Face du même auteur, à un commit
//! fixe. Chaque fichier est vérifié par son empreinte SHA-256.
//!
//! Le dossier d'installation contient, une fois fini :
//! - `moteur/` : sherpa-onnx et onnxruntime (environ 35 Mo) ;
//! - `modele/` : Parakeet de NVIDIA (encoder, decoder, joiner, tokens.txt,
//!   environ 670 Mo) et un court enregistrement d'essai en français ;
//! - `silero_vad.onnx` : le détecteur de voix (moins de 1 Mo) ;
//! - `installe.txt` : écrit en dernier ; sans lui, l'installation est
//!   considérée comme inachevée.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Version du moteur. Elle doit rester celle des structures de `ffi.rs`.
pub const VERSION_MOTEUR: &str = "2.0.4";

/// Ce qui est écrit dans `installe.txt` : en cas de changement, le module
/// devra être réinstallé.
const MARQUE: &str = "sherpa-onnx 2.0.4 + parakeet-tdt-0.6b-v3-int8";

/// Un fichier à télécharger.
pub struct Piece {
    pub nom: &'static str,
    /// « du moteur », pour « Téléchargement du moteur… ».
    pub du: &'static str,
    pub adresse: &'static str,
    pub sha256: &'static str,
    pub taille: u64,
}

macro_rules! piece {
    ($nom:literal, $du:literal, $chemin:literal, $sha:literal, $taille:literal) => {
        Piece { nom: $nom, du: $du, adresse: concat!("https://github.com/k2-fsa/sherpa-onnx/releases/download/", $chemin), sha256: $sha, taille: $taille }
    };
}

/// Le moteur pour cet ordinateur (système et processeur).
pub fn moteur() -> Option<Piece> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(piece!("le moteur", "du moteur", "v2.0.4/sherpa-onnx-v2.0.4-osx-arm64-shared-lib.tar.bz2", "9a4eed2cc5315d1de1edd5bba8c826605f1c2e319410c50c900f1b5df172751c", 9616335))
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some(piece!("le moteur", "du moteur", "v2.0.4/sherpa-onnx-v2.0.4-osx-x64-shared-lib.tar.bz2", "eeec93f462987619adfa83799fecf81c7a919566909948f2bbfc241fba706397", 11005587))
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some(piece!("le moteur", "du moteur", "v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-lib.tar.bz2", "895a0160132486804490370626028fc97eac9c2fa3fcf6284b838ebbe4d15050", 8720908))
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        Some(piece!("le moteur", "du moteur", "v2.0.4/sherpa-onnx-v2.0.4-win-arm64-shared-MT-Release-lib.tar.bz2", "e8da283ed187faa322fe2037822e1cb91f37a78d83e31adb1d1961b8ab52a528", 8283983))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(piece!("le moteur", "du moteur", "v2.0.4/sherpa-onnx-v2.0.4-linux-x64-shared-lib.tar.bz2", "aa6c181dc00285bb56ad0c9d7dcce77e536d44e265f96cb87da29cc8761ab242", 10803890))
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some(piece!("le moteur", "du moteur", "v2.0.4/sherpa-onnx-v2.0.4-linux-aarch64-shared-cpu-lib.tar.bz2", "1d2aa0aa974438cca101bb7cbf54995bf305ac0f6992d058f2b3fe29b5c2008c", 13572156))
    } else {
        None
    }
}

macro_rules! fichier_modele {
    ($chemin:literal, $sha:literal, $taille:literal) => {
        Piece {
            nom: "le modèle de reconnaissance",
            du: "du modèle de reconnaissance",
            adresse: concat!(
                "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/",
                "47ae16ffe8296c615b38407145d645adf5f9e8c0/",
                $chemin
            ),
            sha256: $sha,
            taille: $taille,
        }
    };
}

/// Modèle Parakeet TDT 0.6B v3 de NVIDIA (CC-BY-4.0), quantifié en int8 par
/// sherpa-onnx : fichiers et noms sous lesquels les ranger dans `modele/`.
///
/// Les adresses contiennent l'identifiant d'un commit : leur contenu ne change
/// pas, contrairement à l'archive de la release `asr-models`, republiée sous
/// le même nom. Depuis le 25 décembre 2026, cette archive sépare aussi les
/// poids de l'encodeur (`encoder.int8.weights`).
pub const MODELE: [(Piece, &str); 5] = [
    (fichier_modele!("encoder.int8.onnx", "269c3819b33395c9a85b68afa6378d76cb52ccb2f38cb9e657285c23e0a1ebe8", 653312901), "encoder.int8.onnx"),
    (fichier_modele!("decoder.int8.onnx", "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5", 11845274), "decoder.int8.onnx"),
    (fichier_modele!("joiner.int8.onnx", "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98", 6355277), "joiner.int8.onnx"),
    (fichier_modele!("tokens.txt", "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d", 93939), "tokens.txt"),
    (fichier_modele!("test_wavs/fr.wav", "b59be4349b92d344fb903677165eaf4694025d1ab119c608726ecbcb3164b528", 219180), "essai-fr.wav"),
];

/// Le détecteur de voix Silero (licence MIT).
pub const DETECTEUR: Piece = piece!(
    "le détecteur de voix",
    "du détecteur de voix",
    "asr-models/silero_vad.onnx",
    "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
    643854
);

/// Taille totale des téléchargements, en octets.
pub fn taille_totale(moteur: &Piece) -> u64 {
    moteur.taille + DETECTEUR.taille + MODELE.iter().map(|(p, _)| p.taille).sum::<u64>()
}

/// Les chemins d'une installation.
#[derive(Clone, Debug)]
pub struct Dossier(pub PathBuf);

impl Dossier {
    pub fn moteur(&self) -> PathBuf {
        self.0.join("moteur")
    }
    pub fn modele(&self) -> PathBuf {
        self.0.join("modele")
    }
    pub fn detecteur(&self) -> PathBuf {
        self.0.join("silero_vad.onnx")
    }
    pub fn essai(&self) -> PathBuf {
        self.modele().join("essai-fr.wav")
    }
    fn marque(&self) -> PathBuf {
        self.0.join("installe.txt")
    }
    /// Le module est-il complètement installé (dans la bonne version) ?
    pub fn installe(&self) -> bool {
        fs::read_to_string(self.marque()).is_ok_and(|m| m.trim() == MARQUE)
    }
    /// Place occupée sur le disque, en octets.
    pub fn taille(&self) -> u64 {
        fn somme(p: &Path) -> u64 {
            match fs::read_dir(p) {
                Ok(entrees) => entrees
                    .flatten()
                    .map(|e| match e.metadata() {
                        Ok(m) if m.is_dir() => somme(&e.path()),
                        Ok(m) => m.len(),
                        Err(_) => 0,
                    })
                    .sum(),
                Err(_) => 0,
            }
        }
        somme(&self.0)
    }
}

/// Où en est l'installation (envoyé à l'interface pour la barre de progression).
#[derive(Clone, Debug, serde::Serialize)]
pub struct Progression {
    /// Ce qui se passe, en clair (« Téléchargement du modèle… »).
    pub etape: String,
    /// Octets déjà reçus, sur l'ensemble des téléchargements.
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

/// Télécharge et installe le module dans `dossier`. `progres` est appelé
/// régulièrement ; `annule` arrête tout dès qu'il passe à vrai. En cas
/// d'échec ou d'annulation, rien d'inachevé ne reste sur le disque.
pub fn installer(dossier: &Dossier, annule: &AtomicBool, mut progres: impl FnMut(Progression)) -> Result<(), Erreur> {
    let moteur = moteur().ok_or_else(|| Erreur::Message("la dictée n'est pas disponible sur ce type d'ordinateur".into()))?;
    let resultat = (|| {
        // On repart de zéro (une ancienne version peut être là).
        if dossier.0.exists() {
            fs::remove_dir_all(&dossier.0)?;
        }
        fs::create_dir_all(&dossier.0)?;
        let total = taille_totale(&moteur);
        let mut deja = 0;
        let client = client()?;

        let mut etape = |piece: &Piece, cible: &Path, deja: &mut u64| -> Result<(), Erreur> {
            let debut = *deja;
            telecharger(&client, piece, cible, annule, |recu| {
                progres(Progression { etape: format!("Téléchargement {}…", piece.du), fait: debut + recu, total })
            })?;
            *deja = debut + piece.taille;
            Ok(())
        };

        // 1. Le détecteur de voix : un seul fichier, gardé tel quel.
        etape(&DETECTEUR, &dossier.detecteur(), &mut deja)?;

        // 2. Le moteur : on garde les bibliothèques du dossier lib/.
        let archive = dossier.0.join("moteur.tar.bz2");
        etape(&moteur, &archive, &mut deja)?;
        extraire(&archive, &dossier.moteur(), |chemin| {
            let nom = chemin.strip_prefix("lib/")?;
            let utile = nom.ends_with(".so") || nom.ends_with(".dylib") || nom.ends_with(".dll");
            (utile && !nom.contains('/')).then(|| nom.to_string())
        })?;
        fs::remove_file(&archive)?;

        // 3. Le modèle (le plus long).
        fs::create_dir_all(dossier.modele())?;
        for (piece, nom) in &MODELE {
            etape(piece, &dossier.modele().join(nom), &mut deja)?;
        }

        fs::write(dossier.marque(), MARQUE)?;
        Ok(())
    })();
    if resultat.is_err() {
        let _ = fs::remove_dir_all(&dossier.0);
    }
    resultat
}

/// Supprime le module (moteur, modèle et tout le reste du dossier).
pub fn desinstaller(dossier: &Dossier) -> io::Result<()> {
    if dossier.0.exists() {
        fs::remove_dir_all(&dossier.0)?;
    }
    Ok(())
}

fn client() -> Result<reqwest::blocking::Client, Erreur> {
    // Le chiffrement « ring » (le même que pour les mises à jour).
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        // Ici, la limite vaut pour chaque lecture (et non pour l'ensemble,
        // le modèle est gros) : une connexion muette 2 minutes est abandonnée.
        .timeout(Duration::from_secs(120))
        .user_agent("Text Machine")
        .build()
        .map_err(|e| Erreur::Message(format!("connexion impossible : {e}")))
}

/// Télécharge `piece` dans `cible`, en vérifiant son empreinte au passage.
fn telecharger(
    client: &reqwest::blocking::Client,
    piece: &Piece,
    cible: &Path,
    annule: &AtomicBool,
    mut recu: impl FnMut(u64),
) -> Result<(), Erreur> {
    let echec = |e: &dyn std::fmt::Display| Erreur::Message(format!("téléchargement de {} impossible : {e}", piece.nom));
    let mut reponse = client.get(piece.adresse).send().map_err(|e| echec(&e))?;
    if !reponse.status().is_success() {
        return Err(echec(&reponse.status()));
    }
    let mut fichier = io::BufWriter::new(fs::File::create(cible)?);
    let mut empreinte = Sha256::new();
    let mut tampon = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    let mut dernier = 0u64;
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
        total += n as u64;
        // Pas plus d'une nouvelle tous les 512 Ko : l'interface suit sans peine.
        if total - dernier >= 512 * 1024 {
            dernier = total;
            recu(total);
        }
    }
    fichier.flush()?;
    recu(total);
    let obtenu = hex(&empreinte.finalize());
    if obtenu != piece.sha256 {
        return Err(Erreur::Message(format!(
            "le fichier {} téléchargé ne correspond pas à l'original (empreinte {obtenu}) : réessayez plus tard",
            piece.du.trim_start_matches("du ")
        )));
    }
    Ok(())
}

fn hex(octets: &[u8]) -> String {
    octets.iter().map(|o| format!("{o:02x}")).collect()
}

/// Décompresse une archive .tar.bz2 dans `vers`. Le premier dossier de
/// chaque chemin (le nom de l'archive) est retiré ; `garder` dit sous quel
/// nom ranger chaque fichier, ou `None` pour l'ignorer.
fn extraire(archive: &Path, vers: &Path, garder: impl Fn(&str) -> Option<String>) -> Result<(), Erreur> {
    fs::create_dir_all(vers)?;
    let lecteur = bzip2::read::BzDecoder::new(io::BufReader::new(fs::File::open(archive)?));
    let mut tar = tar::Archive::new(lecteur);
    for entree in tar.entries()? {
        let mut entree = entree?;
        if !entree.header().entry_type().is_file() {
            continue;
        }
        let chemin = entree.path()?.to_string_lossy().replace('\\', "/");
        let Some((_, reste)) = chemin.split_once('/') else { continue };
        let Some(nom) = garder(reste) else { continue };
        // Jamais de chemin qui sortirait du dossier.
        if nom.is_empty() || nom.contains("..") || nom.contains('/') || nom.contains('\\') {
            continue;
        }
        let mut sortie = io::BufWriter::new(fs::File::create(vers.join(&nom))?);
        io::copy(&mut entree, &mut sortie)?;
        sortie.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_ne_garde_que_le_necessaire() {
        let tmp = std::env::temp_dir().join(format!("tm-dictee-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        // Une petite archive .tar.bz2 comme celles de sherpa-onnx.
        let archive = tmp.join("a.tar.bz2");
        {
            let f = fs::File::create(&archive).unwrap();
            let bz = bzip2::write::BzEncoder::new(f, bzip2::Compression::fast());
            let mut t = tar::Builder::new(bz);
            for (chemin, contenu) in [("x/lib/libonnxruntime.so", "a"), ("x/lib/libfoo.a", "b"), ("x/README.md", "c")] {
                let mut h = tar::Header::new_gnu();
                h.set_size(contenu.len() as u64);
                h.set_mode(0o644);
                h.set_cksum();
                t.append_data(&mut h, chemin, contenu.as_bytes()).unwrap();
            }
            t.into_inner().unwrap().finish().unwrap();
        }
        let vers = tmp.join("moteur");
        extraire(&archive, &vers, |c| c.strip_prefix("lib/").filter(|n| n.ends_with(".so")).map(String::from)).unwrap();
        let noms: Vec<_> = fs::read_dir(&vers).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(noms, ["libonnxruntime.so"]);
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn moteur_connu_pour_cet_ordinateur() {
        assert!(moteur().is_some());
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
    }
}
