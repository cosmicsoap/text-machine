//! Reconnaissance de la parole avec le moteur téléchargé.
//!
//! - [`Moteur`] : transforme un morceau de voix en texte (modèle Parakeet).
//! - [`Detecteur`] : repère, dans le son du micro, où commence et où finit
//!   chaque phrase prononcée (modèle Silero). On ne transcrit que ces
//!   morceaux : le silence n'est jamais envoyé au modèle, ce qui évite qu'il
//!   « invente » du texte quand on ne parle pas.
//!
//! Le son attendu partout : une seule voie (mono), 16 000 échantillons par
//! seconde, valeurs entre -1 et 1.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::sync::Arc;

use crate::ffi::{self, Api, Opaque};
use crate::installation::Dossier;
use crate::vocabulaire::{self, Vocabulaire};

pub const FREQUENCE: i32 = 16_000;

/// Taille des paquets donnés au détecteur de voix (exigée par Silero).
const FENETRE: usize = 512;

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
}

// Le moteur n'est utilisé que par un fil à la fois (celui de la dictée).
unsafe impl Send for Moteur {}

impl Moteur {
    /// Charge le moteur et le modèle (quelques secondes). Le vocabulaire
    /// personnel est pris en compte dès maintenant.
    pub fn charger(dossier: &Dossier, vocabulaire: &Vocabulaire) -> Result<Moteur, String> {
        if !dossier.installe() {
            return Err("le module de dictée n'est pas installé".into());
        }
        let api = Arc::new(Api::charger(&dossier.moteur())?);
        let modele = dossier.modele();
        let tokens = modele.join("tokens.txt");

        // Mots favoris : un fichier lu par le moteur, et une recherche plus
        // large (« beam search ») qui seule sait en tenir compte.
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

        // Tout à zéro : valeurs par défaut du moteur pour ce qu'on ne remplit pas.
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
        Ok(Moteur { api, reconnaissance, remplacements: vocabulaire.remplacements.clone() })
    }

    /// Version du moteur (pour vérifier qu'il est bien chargé).
    pub fn version(&self) -> String {
        unsafe { CStr::from_ptr((self.api.GetVersionStr)()).to_string_lossy().into_owned() }
    }

    /// Le texte prononcé dans `voix` (16 kHz, mono), remplacements appliqués.
    pub fn transcrire(&self, voix: &[f32]) -> String {
        if voix.is_empty() {
            return String::new();
        }
        let api = &self.api;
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
        vocabulaire::remplacer(texte.trim(), &self.remplacements)
    }

    /// Un détecteur de voix, rattaché au même moteur.
    pub fn detecteur(&self, dossier: &Dossier) -> Result<Detecteur, String> {
        let modele = chemin(&dossier.detecteur());
        let processeur = c("cpu");
        let mut config: ffi::VadModelConfig = unsafe { std::mem::zeroed() };
        config.silero_vad = ffi::SileroVadModelConfig {
            model: modele.as_ptr(),
            threshold: 0.5,
            // Une pause de 0,6 s termine une phrase : le texte s'écrit alors.
            min_silence_duration: 0.6,
            min_speech_duration: 0.25,
            window_size: FENETRE as i32,
            // Au-delà de 20 s sans pause, on coupe quand même.
            max_speech_duration: 20.0,
        };
        config.sample_rate = FREQUENCE;
        config.num_threads = 1;
        config.provider = processeur.as_ptr();
        let vad = unsafe { (self.api.CreateVoiceActivityDetector)(&config, 30.0) };
        if vad.is_null() {
            return Err("le détecteur de voix n'a pas pu être chargé (réinstallez la dictée)".into());
        }
        Ok(Detecteur { api: self.api.clone(), vad, attente: Vec::new() })
    }
}

impl Drop for Moteur {
    fn drop(&mut self) {
        unsafe { (self.api.DestroyOfflineRecognizer)(self.reconnaissance) }
    }
}

pub struct Detecteur {
    api: Arc<Api>,
    vad: *const Opaque,
    /// Son reçu qui ne remplit pas encore un paquet entier.
    attente: Vec<f32>,
}

unsafe impl Send for Detecteur {}

impl Detecteur {
    /// Donne du son au détecteur ; renvoie les phrases terminées.
    pub fn ecouter(&mut self, son: &[f32]) -> Vec<Vec<f32>> {
        self.attente.extend_from_slice(son);
        let paquets = self.attente.len() / FENETRE;
        for i in 0..paquets {
            let p = &self.attente[i * FENETRE..(i + 1) * FENETRE];
            unsafe { (self.api.VoiceActivityDetectorAcceptWaveform)(self.vad, p.as_ptr(), FENETRE as i32) };
        }
        self.attente.drain(..paquets * FENETRE);
        self.phrases()
    }

    /// Fin de la dictée : la phrase en cours est rendue, même sans pause.
    pub fn terminer(&mut self) -> Vec<Vec<f32>> {
        if !self.attente.is_empty() {
            let mut p = std::mem::take(&mut self.attente);
            p.resize(FENETRE, 0.0);
            unsafe { (self.api.VoiceActivityDetectorAcceptWaveform)(self.vad, p.as_ptr(), FENETRE as i32) };
        }
        unsafe { (self.api.VoiceActivityDetectorFlush)(self.vad) };
        let phrases = self.phrases();
        unsafe { (self.api.VoiceActivityDetectorReset)(self.vad) };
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
                        phrases.push(std::slice::from_raw_parts(seg.samples, seg.n as usize).to_vec());
                    }
                    (api.DestroySpeechSegment)(s);
                }
                (api.VoiceActivityDetectorPop)(self.vad);
            }
        }
        phrases
    }
}

impl Drop for Detecteur {
    fn drop(&mut self) {
        unsafe { (self.api.DestroyVoiceActivityDetector)(self.vad) }
    }
}

/// Lit un fichier .wav simple (16 bits, comme l'enregistrement d'essai) et
/// le ramène en mono à 16 kHz.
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
