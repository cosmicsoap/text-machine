//! Passerelle vers le moteur sherpa-onnx (bibliothèque écrite en C++).
//!
//! Le moteur n'est pas inclus dans Text Machine : il est téléchargé avec le
//! module de dictée, puis chargé ici pendant que l'application tourne
//! (« chargement dynamique », avec la bibliothèque `libloading`). Ainsi,
//! l'application reste légère pour ceux qui n'utilisent pas la dictée.
//!
//! Les structures ci-dessous recopient exactement celles du fichier
//! `c-api.h` de sherpa-onnx **version 2.0.4** (la version téléchargée, voir
//! `installation.rs`). Elles viennent du crate `sherpa-onnx-sys` 2.0.4
//! (licence Apache 2.0, © Xiaomi Corporation et les auteurs de sherpa-onnx).
//! Si l'on change de version du moteur, il faut les comparer de nouveau :
//! un seul champ en trop ou en moins, et le moteur lirait n'importe quoi.
//!
//! Tout ce qui n'est pas rempli reste à zéro (pointeur nul ou 0) : le moteur
//! prend alors sa valeur par défaut.

#![allow(non_snake_case, dead_code)]

use std::os::raw::{c_char, c_float};
use std::path::Path;

use libloading::Library;

// --- Reconnaissance (modèle Parakeet) -------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Paire {
    pub a: *const c_char,
    pub b: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Un {
    pub a: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineTransducerModelConfig {
    pub encoder: *const c_char,
    pub decoder: *const c_char,
    pub joiner: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineWhisperModelConfig {
    pub encoder: *const c_char,
    pub decoder: *const c_char,
    pub language: *const c_char,
    pub task: *const c_char,
    pub tail_paddings: i32,
    pub enable_token_timestamps: i32,
    pub enable_segment_timestamps: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineCanaryModelConfig {
    pub encoder: *const c_char,
    pub decoder: *const c_char,
    pub src_lang: *const c_char,
    pub tgt_lang: *const c_char,
    pub use_pnc: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineMoonshineModelConfig {
    pub preprocessor: *const c_char,
    pub encoder: *const c_char,
    pub uncached_decoder: *const c_char,
    pub cached_decoder: *const c_char,
    pub merged_decoder: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineLMConfig {
    pub model: *const c_char,
    pub scale: c_float,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineSenseVoiceModelConfig {
    pub model: *const c_char,
    pub language: *const c_char,
    pub use_itn: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineFunASRNanoModelConfig {
    pub encoder_adaptor: *const c_char,
    pub llm: *const c_char,
    pub embedding: *const c_char,
    pub tokenizer: *const c_char,
    pub system_prompt: *const c_char,
    pub user_prompt: *const c_char,
    pub max_new_tokens: i32,
    pub temperature: c_float,
    pub top_p: c_float,
    pub seed: i32,
    pub language: *const c_char,
    pub itn: i32,
    pub hotwords: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineQwen3ASRModelConfig {
    pub conv_frontend: *const c_char,
    pub encoder: *const c_char,
    pub decoder: *const c_char,
    pub tokenizer: *const c_char,
    pub max_total_len: i32,
    pub max_new_tokens: i32,
    pub temperature: c_float,
    pub top_p: c_float,
    pub seed: i32,
    pub hotwords: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineCohereTranscribeModelConfig {
    pub encoder: *const c_char,
    pub decoder: *const c_char,
    pub language: *const c_char,
    pub use_punct: i32,
    pub use_itn: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineModelConfig {
    pub transducer: OfflineTransducerModelConfig,
    pub paraformer: Un,
    pub nemo_ctc: Un,
    pub whisper: OfflineWhisperModelConfig,
    pub tdnn: Un,

    pub tokens: *const c_char,
    pub num_threads: i32,
    pub debug: i32,
    pub provider: *const c_char,
    pub model_type: *const c_char,
    pub modeling_unit: *const c_char,
    pub bpe_vocab: *const c_char,
    pub telespeech_ctc: *const c_char,

    pub sense_voice: OfflineSenseVoiceModelConfig,
    pub moonshine: OfflineMoonshineModelConfig,
    /// FireRedAsr : encoder, decoder.
    pub fire_red_asr: Paire,
    pub dolphin: Un,
    pub zipformer_ctc: Un,
    pub canary: OfflineCanaryModelConfig,
    pub wenet_ctc: Un,
    pub omnilingual: Un,
    pub medasr: Un,
    pub funasr_nano: OfflineFunASRNanoModelConfig,
    pub fire_red_asr_ctc: Un,
    pub qwen3_asr: OfflineQwen3ASRModelConfig,
    pub cohere_transcribe: OfflineCohereTranscribeModelConfig,
    pub w2v_bert_ctc: Un,
    /// Kaldi : model_dir.
    pub kaldi: Un,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FeatureConfig {
    pub sample_rate: i32,
    pub feature_dim: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HomophoneReplacerConfig {
    pub dict_dir: *const c_char,
    pub lexicon: *const c_char,
    pub rule_fsts: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineCtcFstDecoderConfig {
    pub graph: *const c_char,
    pub max_active: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OfflineRecognizerConfig {
    pub feat_config: FeatureConfig,
    pub model_config: OfflineModelConfig,
    pub lm_config: OfflineLMConfig,

    pub decoding_method: *const c_char,
    pub max_active_paths: i32,
    pub hotwords_file: *const c_char,
    pub hotwords_score: c_float,
    pub rule_fsts: *const c_char,
    pub rule_fars: *const c_char,
    pub blank_penalty: c_float,
    pub hr: HomophoneReplacerConfig,
    pub ctc_fst_decoder_config: OfflineCtcFstDecoderConfig,
}

// --- Détection de la voix (modèle Silero) ---------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SileroVadModelConfig {
    pub model: *const c_char,
    pub threshold: c_float,
    pub min_silence_duration: c_float,
    pub min_speech_duration: c_float,
    pub window_size: i32,
    pub max_speech_duration: c_float,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VadModelConfig {
    pub silero_vad: SileroVadModelConfig,
    pub sample_rate: i32,
    pub num_threads: i32,
    pub provider: *const c_char,
    pub debug: i32,
    /// Ten VAD : mêmes champs que Silero (inutilisé ici).
    pub ten_vad: SileroVadModelConfig,
}

#[repr(C)]
pub struct SpeechSegment {
    pub start: i64,
    pub samples: *const f32,
    pub n: i32,
}

#[repr(C)]
pub struct ResampleOut {
    pub samples: *const f32,
    pub n: i32,
}

/// Objets du moteur : on ne les manipule que par leur adresse.
pub enum Opaque {}

// --- Les fonctions du moteur ----------------------------------------------

/// Les fonctions de sherpa-onnx dont Text Machine se sert. Elles restent
/// valables tant que `_bibliotheques` est gardé (d'où le champ).
pub struct Api {
    pub CreateOfflineRecognizer: unsafe extern "C" fn(*const OfflineRecognizerConfig) -> *const Opaque,
    pub DestroyOfflineRecognizer: unsafe extern "C" fn(*const Opaque),
    pub CreateOfflineStream: unsafe extern "C" fn(*const Opaque) -> *const Opaque,
    pub DestroyOfflineStream: unsafe extern "C" fn(*const Opaque),
    pub AcceptWaveformOffline: unsafe extern "C" fn(*const Opaque, i32, *const f32, i32),
    pub DecodeOfflineStream: unsafe extern "C" fn(*const Opaque, *const Opaque),
    pub GetOfflineStreamResultAsJson: unsafe extern "C" fn(*const Opaque) -> *const c_char,
    pub DestroyOfflineStreamResultJson: unsafe extern "C" fn(*const c_char),

    pub CreateVoiceActivityDetector: unsafe extern "C" fn(*const VadModelConfig, c_float) -> *const Opaque,
    pub DestroyVoiceActivityDetector: unsafe extern "C" fn(*const Opaque),
    pub VoiceActivityDetectorAcceptWaveform: unsafe extern "C" fn(*const Opaque, *const f32, i32),
    pub VoiceActivityDetectorEmpty: unsafe extern "C" fn(*const Opaque) -> i32,
    pub VoiceActivityDetectorPop: unsafe extern "C" fn(*const Opaque),
    pub VoiceActivityDetectorFront: unsafe extern "C" fn(*const Opaque) -> *const SpeechSegment,
    pub DestroySpeechSegment: unsafe extern "C" fn(*const SpeechSegment),
    pub VoiceActivityDetectorReset: unsafe extern "C" fn(*const Opaque),
    pub VoiceActivityDetectorFlush: unsafe extern "C" fn(*const Opaque),

    pub GetVersionStr: unsafe extern "C" fn() -> *const c_char,

    pub CreateLinearResampler: unsafe extern "C" fn(i32, i32, c_float, i32) -> *const Opaque,
    pub DestroyLinearResampler: unsafe extern "C" fn(*const Opaque),
    pub LinearResamplerResample: unsafe extern "C" fn(*const Opaque, *const f32, i32, i32) -> *const ResampleOut,
    pub LinearResamplerResampleFree: unsafe extern "C" fn(*const ResampleOut),

    _bibliotheques: Vec<Library>,
}

/// Noms des fichiers du moteur, selon le système.
#[cfg(target_os = "windows")]
const FICHIERS: [&str; 2] = ["onnxruntime.dll", "sherpa-onnx-c-api.dll"];
#[cfg(target_os = "macos")]
const FICHIERS: [&str; 2] = ["libonnxruntime.dylib", "libsherpa-onnx-c-api.dylib"];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const FICHIERS: [&str; 2] = ["libonnxruntime.so", "libsherpa-onnx-c-api.so"];

/// Ouvre une bibliothèque par son chemin complet.
fn ouvrir(chemin: &Path) -> Result<Library, String> {
    let erreur = |e: libloading::Error| format!("chargement de {} impossible : {e}", chemin.display());
    // Windows : chercher les DLL dont elle dépend dans son propre dossier.
    #[cfg(windows)]
    unsafe {
        use libloading::os::windows::{Library as WinLib, LOAD_WITH_ALTERED_SEARCH_PATH};
        WinLib::load_with_flags(chemin, LOAD_WITH_ALTERED_SEARCH_PATH).map(Into::into).map_err(erreur)
    }
    // Mac et Linux : RTLD_GLOBAL rend les fonctions d'onnxruntime visibles
    // pour la bibliothèque sherpa-onnx chargée juste après.
    #[cfg(unix)]
    unsafe {
        use libloading::os::unix::{Library as UnixLib, RTLD_GLOBAL, RTLD_NOW};
        UnixLib::open(Some(chemin), RTLD_NOW | RTLD_GLOBAL).map(Into::into).map_err(erreur)
    }
}

impl Api {
    /// Charge le moteur rangé dans `dossier` (onnxruntime d'abord, dont
    /// sherpa-onnx a besoin, puis sherpa-onnx).
    pub fn charger(dossier: &Path) -> Result<Api, String> {
        let mut libs = Vec::new();
        for nom in FICHIERS {
            libs.push(ouvrir(&dossier.join(nom))?);
        }
        let lib = libs.last().unwrap();
        macro_rules! f {
            ($nom:literal) => {
                unsafe {
                    *lib.get(concat!("SherpaOnnx", $nom, "\0").as_bytes())
                        .map_err(|e| format!("fonction {} absente du moteur : {e}", $nom))?
                }
            };
        }
        Ok(Api {
            CreateOfflineRecognizer: f!("CreateOfflineRecognizer"),
            DestroyOfflineRecognizer: f!("DestroyOfflineRecognizer"),
            CreateOfflineStream: f!("CreateOfflineStream"),
            DestroyOfflineStream: f!("DestroyOfflineStream"),
            AcceptWaveformOffline: f!("AcceptWaveformOffline"),
            DecodeOfflineStream: f!("DecodeOfflineStream"),
            GetOfflineStreamResultAsJson: f!("GetOfflineStreamResultAsJson"),
            DestroyOfflineStreamResultJson: f!("DestroyOfflineStreamResultJson"),
            CreateVoiceActivityDetector: f!("CreateVoiceActivityDetector"),
            DestroyVoiceActivityDetector: f!("DestroyVoiceActivityDetector"),
            VoiceActivityDetectorAcceptWaveform: f!("VoiceActivityDetectorAcceptWaveform"),
            VoiceActivityDetectorEmpty: f!("VoiceActivityDetectorEmpty"),
            VoiceActivityDetectorPop: f!("VoiceActivityDetectorPop"),
            VoiceActivityDetectorFront: f!("VoiceActivityDetectorFront"),
            DestroySpeechSegment: f!("DestroySpeechSegment"),
            VoiceActivityDetectorReset: f!("VoiceActivityDetectorReset"),
            VoiceActivityDetectorFlush: f!("VoiceActivityDetectorFlush"),
            GetVersionStr: f!("GetVersionStr"),
            CreateLinearResampler: f!("CreateLinearResampler"),
            DestroyLinearResampler: f!("DestroyLinearResampler"),
            LinearResamplerResample: f!("LinearResamplerResample"),
            LinearResamplerResampleFree: f!("LinearResamplerResampleFree"),
            _bibliotheques: libs,
        })
    }
}

