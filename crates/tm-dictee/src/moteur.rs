//! Reconnaissance de la parole.
//!
//! - [`Moteur`] : transcrit un segment de voix (modèle Parakeet).
//! - [`Detecteur`] : délimite les phrases dans le son du micro (modèle Silero).
//!   Le silence n'est pas transcrit, car le modèle peut y produire du texte
//!   parasite.
//!
//! Format du son : mono, 16 000 échantillons par seconde, valeurs entre -1 et
//! 1.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::sync::Arc;

use crate::ffi::{self, Api, Opaque};
use crate::installation::Dossier;
use crate::vocabulaire::{self, Vocabulaire};

pub const FREQUENCE: i32 = 16_000;

/// Taille des blocs transmis au détecteur (imposée par Silero).
const FENETRE: usize = 512;

/// Marge conservée avant et après chaque phrase (0,25 s) : le détecteur coupe
/// parfois le début ou la fin d'un mot.
const MARGE: usize = 4_000;

/// Durée de son conservée pour ces marges (30 s).
const HISTORIQUE: usize = 30 * 16_000;

/// Seuil de durée (0,4 s) : un segment plus court ou trop faible est du bruit
/// et produirait des mots parasites.
const DUREE_MIN: usize = 6_400;
const VOLUME_MIN: f32 = 0.006;

fn c(texte: &str) -> CString {
    CString::new(texte).unwrap_or_default()
}

fn chemin(p: &Path) -> CString {
    c(&p.to_string_lossy())
}

fn coeurs() -> i32 {
    std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4) as i32)
}

pub struct Moteur {
    api: Arc<Api>,
    reconnaissance: *const Opaque,
    remplacements: Vec<vocabulaire::Remplacement>,
    commandes: bool,
}

// Le moteur n'est utilisé que par un thread à la fois.
unsafe impl Send for Moteur {}

impl Moteur {
    /// Charge le moteur et le modèle (quelques secondes), avec le vocabulaire
    /// personnel.
    pub fn charger(dossier: &Dossier, vocabulaire: &Vocabulaire) -> Result<Moteur, String> {
        if !dossier.installe() {
            return Err("le module de dictée n'est pas installé".into());
        }
        let api = Arc::new(Api::charger(&dossier.moteur())?);
        let modele = dossier.modele();
        let tokens = modele.join("tokens.txt");

        // Mots favoris : pris en compte seulement par la recherche en faisceau
        // (beam search).
        let favoris = std::fs::read_to_string(&tokens)
            .map(|t| vocabulaire::mots_favoris(&vocabulaire.mots, &t))
            .unwrap_or_default();
        let fichier_favoris = dossier.0.join("mots-favoris.txt");
        let avec_favoris = !favoris.is_empty() && std::fs::write(&fichier_favoris, &favoris).is_ok();

        let encoder = chemin(&modele.join("encoder.int8.onnx"));
        let decoder = chemin(&modele.join("decoder.int8.onnx"));
        let joiner = chemin(&modele.join("joiner.int8.onnx"));
        let tokens = chemin(&tokens);
        let type_modele = c("nemo_transducer");
        let processeur = c("cpu");
        let greedy = c("greedy_search");
        let beam = c("modified_beam_search");
        let favoris_c = chemin(&fichier_favoris);

        // Champs à zéro : valeurs par défaut du moteur.
        let mut config: ffi::OfflineRecognizerConfig = unsafe { std::mem::zeroed() };
        config.feat_config = ffi::FeatureConfig { sample_rate: FREQUENCE, feature_dim: 80 };
        config.model_config.transducer = ffi::OfflineTransducerModelConfig {
            encoder: encoder.as_ptr(),
            decoder: decoder.as_ptr(),
            joiner: joiner.as_ptr(),
        };
        config.model_config.tokens = tokens.as_ptr();
        config.model_config.num_threads = coeurs();
        config.model_config.provider = processeur.as_ptr();
        config.model_config.model_type = type_modele.as_ptr();
        if avec_favoris {
            config.decoding_method = beam.as_ptr();
            config.max_active_paths = 4;
            config.hotwords_file = favoris_c.as_ptr();
            config.hotwords_score = 1.5;
        } else {
            config.decoding_method = greedy.as_ptr();
        }
        let reconnaissance = unsafe { (api.CreateOfflineRecognizer)(&config) };
        if reconnaissance.is_null() {
            return Err("le modèle de reconnaissance n'a pas pu être chargé (réinstallez la dictée)".into());
        }
        Ok(Moteur { api, reconnaissance, remplacements: vocabulaire.remplacements.clone(), commandes: vocabulaire.commandes })
    }

    /// Version du moteur, pour vérifier son chargement.
    pub fn version(&self) -> String {
        unsafe { CStr::from_ptr((self.api.GetVersionStr)()).to_string_lossy().into_owned() }
    }

    /// Transcrit `voix` (16 kHz, mono) et applique les remplacements.
    pub fn transcrire(&self, voix: &[f32]) -> String {
        if voix.is_empty() {
            return String::new();
        }
        let api = &self.api;
        // Du silence autour de la voix améliore la transcription de la dernière
        // syllabe.
        let mut entoure = vec![0.0f32; 3_200];
        entoure.extend_from_slice(voix);
        entoure.extend(std::iter::repeat_n(0.0, 6_400));
        let voix = &entoure[..];
        let texte = unsafe {
            let flux = (api.CreateOfflineStream)(self.reconnaissance);
            if flux.is_null() {
                return String::new();
            }
            (api.AcceptWaveformOffline)(flux, FREQUENCE, voix.as_ptr(), voix.len() as i32);
            (api.DecodeOfflineStream)(self.reconnaissance, flux);
            let json = (api.GetOfflineStreamResultAsJson)(flux);
            let texte = if json.is_null() {
                String::new()
            } else {
                let brut = CStr::from_ptr(json).to_string_lossy().into_owned();
                (api.DestroyOfflineStreamResultJson)(json);
                serde_json::from_str::<serde_json::Value>(&brut)
                    .ok()
                    .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(String::from))
                    .unwrap_or_default()
            };
            (api.DestroyOfflineStream)(flux);
            texte
        };
        let texte = texte.trim();
        if crate::filtre::parasite(texte) {
            return String::new();
        }
        let texte = if self.commandes { crate::commandes::appliquer(texte) } else { texte.to_string() };
        vocabulaire::remplacer(&texte, &self.remplacements)
    }

    /// Convertisseur vers 16 kHz : celui du moteur, au filtrage plus précis,
    /// sinon `Reechantillonneur`.
    pub fn convertisseur(&self, frequence: u32) -> Convertisseur {
        let r = if frequence as i32 == FREQUENCE {
            std::ptr::null()
        } else {
            unsafe { (self.api.CreateLinearResampler)(frequence as i32, FREQUENCE, 0.0, 0) }
        };
        Convertisseur { api: self.api.clone(), r, simple: crate::son::Reechantillonneur::new(frequence), frequence }
    }

    /// Crée un détecteur de voix lié à ce moteur.
    pub fn detecteur(&self, dossier: &Dossier) -> Result<Detecteur, String> {
        let modele = chemin(&dossier.detecteur());
        let processeur = c("cpu");
        let mut config: ffi::VadModelConfig = unsafe { std::mem::zeroed() };
        config.silero_vad = ffi::SileroVadModelConfig {
            model: modele.as_ptr(),
            threshold: 0.5,
            // Une pause de 0,8 s termine une phrase. Des phrases plus longues
            // donnent plus de contexte au modèle.
            min_silence_duration: 0.8,
            min_speech_duration: 0.3,
            window_size: FENETRE as i32,
            // Coupure forcée après 20 s sans pause.
            max_speech_duration: 20.0,
        };
        config.sample_rate = FREQUENCE;
        config.num_threads = 1;
        config.provider = processeur.as_ptr();
        let vad = unsafe { (self.api.CreateVoiceActivityDetector)(&config, 30.0) };
        if vad.is_null() {
            return Err("le détecteur de voix n'a pas pu être chargé (réinstallez la dictée)".into());
        }
        Ok(Detecteur { api: self.api.clone(), vad, attente: Vec::new(), historique: Vec::new(), debut: 0, nourri: 0 })
    }
}

impl Drop for Moteur {
    fn drop(&mut self) {
        unsafe { (self.api.DestroyOfflineRecognizer)(self.reconnaissance) }
    }
}

pub struct Convertisseur {
    api: Arc<Api>,
    r: *const Opaque,
    simple: crate::son::Reechantillonneur,
    frequence: u32,
}

unsafe impl Send for Convertisseur {}

impl Convertisseur {
    pub fn convertir(&mut self, son: &[f32]) -> Vec<f32> {
        if self.frequence as i32 == FREQUENCE || son.is_empty() {
            return son.to_vec();
        }
        if self.r.is_null() {
            return self.simple.convertir(son);
        }
        unsafe {
            let sortie = (self.api.LinearResamplerResample)(self.r, son.as_ptr(), son.len() as i32, 0);
            if sortie.is_null() {
                return Vec::new();
            }
            let o = &*sortie;
            let v = if o.samples.is_null() || o.n <= 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(o.samples, o.n as usize).to_vec()
            };
            (self.api.LinearResamplerResampleFree)(sortie);
            v
        }
    }
}

impl Drop for Convertisseur {
    fn drop(&mut self) {
        if !self.r.is_null() {
            unsafe { (self.api.DestroyLinearResampler)(self.r) }
        }
    }
}

pub struct Detecteur {
    api: Arc<Api>,
    vad: *const Opaque,
    /// Son reçu, en attente d'un bloc complet.
    attente: Vec<f32>,
    /// Dernières secondes transmises au détecteur.
    historique: Vec<f32>,
    /// Numéro du premier échantillon de `historique`.
    debut: i64,
    /// Nombre total d'échantillons transmis au détecteur.
    nourri: i64,
}

unsafe impl Send for Detecteur {}

impl Detecteur {
    /// Transmet du son au détecteur et renvoie les phrases terminées.
    pub fn ecouter(&mut self, son: &[f32]) -> Vec<Vec<f32>> {
        self.attente.extend_from_slice(son);
        let paquets = self.attente.len() / FENETRE;
        for i in 0..paquets {
            let p = &self.attente[i * FENETRE..(i + 1) * FENETRE];
            unsafe { (self.api.VoiceActivityDetectorAcceptWaveform)(self.vad, p.as_ptr(), FENETRE as i32) };
        }
        let donne: Vec<f32> = self.attente.drain(..paquets * FENETRE).collect();
        self.retenir(&donne);
        self.phrases()
    }

    fn retenir(&mut self, son: &[f32]) {
        self.historique.extend_from_slice(son);
        self.nourri += son.len() as i64;
        if self.historique.len() > HISTORIQUE {
            let trop = self.historique.len() - HISTORIQUE;
            self.historique.drain(..trop);
            self.debut += trop as i64;
        }
    }

    /// Phrase de `n` échantillons commençant à `debut`, avec ses marges si
    /// elles sont encore en mémoire.
    fn avec_marges(&self, debut: i64, n: usize, seule: &[f32]) -> Vec<f32> {
        let a = (debut - MARGE as i64).max(self.debut);
        let b = (debut + n as i64 + MARGE as i64).min(self.nourri);
        if debut < self.debut || b <= a {
            return seule.to_vec();
        }
        self.historique[(a - self.debut) as usize..(b - self.debut) as usize].to_vec()
    }

    /// Fin de la dictée : renvoie la phrase en cours.
    pub fn terminer(&mut self) -> Vec<Vec<f32>> {
        if !self.attente.is_empty() {
            let mut p = std::mem::take(&mut self.attente);
            p.resize(FENETRE, 0.0);
            unsafe { (self.api.VoiceActivityDetectorAcceptWaveform)(self.vad, p.as_ptr(), FENETRE as i32) };
            self.retenir(&p);
        }
        unsafe { (self.api.VoiceActivityDetectorFlush)(self.vad) };
        let phrases = self.phrases();
        unsafe { (self.api.VoiceActivityDetectorReset)(self.vad) };
        self.historique.clear();
        self.debut = 0;
        self.nourri = 0;
        phrases
    }

    fn phrases(&mut self) -> Vec<Vec<f32>> {
        let api = &self.api;
        let mut phrases = Vec::new();
        unsafe {
            while (api.VoiceActivityDetectorEmpty)(self.vad) == 0 {
                let s = (api.VoiceActivityDetectorFront)(self.vad);
                if !s.is_null() {
                    let seg = &*s;
                    if !seg.samples.is_null() && seg.n > 0 {
                        let seule = std::slice::from_raw_parts(seg.samples, seg.n as usize);
                        if voix_nette(seule) {
                            phrases.push(self.avec_marges(seg.start, seule.len(), seule));
                        }
                    }
                    (api.DestroySpeechSegment)(s);
                }
                (api.VoiceActivityDetectorPop)(self.vad);
            }
        }
        phrases
    }
}

/// Vérifie la durée et le volume minimaux d'un segment.
fn voix_nette(son: &[f32]) -> bool {
    if son.len() < DUREE_MIN {
        return false;
    }
    let energie = son.iter().map(|x| x * x).sum::<f32>() / son.len() as f32;
    energie.sqrt() >= VOLUME_MIN
}

impl Drop for Detecteur {
    fn drop(&mut self) {
        unsafe { (self.api.DestroyVoiceActivityDetector)(self.vad) }
    }
}

/// Lit un fichier .wav 16 bits et le convertit en mono 16 kHz.
pub fn lire_wav(chemin: &Path) -> Result<Vec<f32>, String> {
    let octets = std::fs::read(chemin).map_err(|e| e.to_string())?;
    if octets.len() < 12 || &octets[0..4] != b"RIFF" || &octets[8..12] != b"WAVE" {
        return Err("fichier .wav illisible".into());
    }
    let (mut voies, mut frequence, mut bits) = (1usize, FREQUENCE as u32, 16u16);
    let mut i = 12;
    while i + 8 <= octets.len() {
        let id = &octets[i..i + 4];
        let taille = u32::from_le_bytes(octets[i + 4..i + 8].try_into().unwrap()) as usize;
        let corps = &octets[i + 8..(i + 8 + taille).min(octets.len())];
        if id == b"fmt " && corps.len() >= 16 {
            voies = u16::from_le_bytes([corps[2], corps[3]]).max(1) as usize;
            frequence = u32::from_le_bytes(corps[4..8].try_into().unwrap());
            bits = u16::from_le_bytes([corps[14], corps[15]]);
        } else if id == b"data" {
            if bits != 16 {
                return Err("seuls les .wav 16 bits sont lus".into());
            }
            let ech: Vec<f32> = corps
                .chunks_exact(2 * voies)
                .map(|t| {
                    t.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).sum::<f32>()
                        / voies as f32
                })
                .collect();
            return Ok(crate::son::reechantillonner(&ech, frequence));
        }
        i += 8 + taille + (taille & 1);
    }
    Err("fichier .wav sans son".into())
}
