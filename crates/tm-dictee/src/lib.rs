//! Dictée vocale de Text Machine, sans Internet une fois installée.
//!
//! - `installation` : télécharge le module à la demande (moteur sherpa-onnx
//!   et modèle Parakeet de NVIDIA), le vérifie et le range ; le désinstalle.
//! - `moteur` : charge le module et transforme la voix en texte.
//! - `son` : met le son du micro au format attendu (16 kHz).
//! - `vocabulaire` : mots personnels et remplacements.
//! - `ffi` : la passerelle bas niveau vers le moteur (écrit en C++).
//!
//! Le micro lui-même est géré par l'application (`app/src-tauri/src/dictee.rs`).

mod ffi;
mod filtre;
pub mod commandes;
pub mod installation;
pub mod moteur;
pub mod son;
pub mod vocabulaire;

pub use installation::Dossier;
pub use moteur::{Detecteur, Moteur};
pub use vocabulaire::{Remplacement, Vocabulaire};

/// Mentions de licence à afficher (guide > Licences, et « À propos ») :
/// nom, résumé, texte.
pub const LICENCES: &[(&str, &str, &str)] = &[
    (
        "Parakeet TDT 0.6B v3 (NVIDIA)",
        "modèle de reconnaissance vocale de la dictée, © NVIDIA Corporation, licence Creative Commons Attribution 4.0 (CC-BY-4.0). Téléchargé seulement si vous installez la dictée.",
        "Parakeet TDT 0.6B v3, © NVIDIA Corporation.\nhttps://huggingface.co/nvidia/parakeet-tdt-0.6b-v3\n\nCe modèle est distribué sous licence Creative Commons Attribution 4.0 International (CC BY 4.0) :\nhttps://creativecommons.org/licenses/by/4.0/legalcode\n\nText Machine utilise la version convertie au format ONNX et compressée (int8) par le projet sherpa-onnx, sans autre modification.",
    ),
    (
        "sherpa-onnx",
        "moteur de reconnaissance vocale de la dictée, © Xiaomi Corporation et les auteurs de sherpa-onnx, licence Apache 2.0 (même texte que pour Typst). Téléchargé seulement si vous installez la dictée.",
        "sherpa-onnx, © Xiaomi Corporation et les auteurs de sherpa-onnx.\nhttps://github.com/k2-fsa/sherpa-onnx\n\nLicence Apache 2.0 : https://www.apache.org/licenses/LICENSE-2.0\n\nLe moteur téléchargé inclut ONNX Runtime, © Microsoft Corporation, licence MIT (https://github.com/microsoft/onnxruntime/blob/main/LICENSE).",
    ),
    (
        "Silero VAD",
        "détecteur de voix de la dictée, © Silero Team, licence MIT. Téléchargé seulement si vous installez la dictée.",
        "Silero VAD, © 2020-present Silero Team.\nhttps://github.com/snakers4/silero-vad\n\nMIT License\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.",
    ),
];
