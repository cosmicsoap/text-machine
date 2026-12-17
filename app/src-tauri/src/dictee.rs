//! Dictée vocale : le micro, et les commandes appelées par l'éditeur
//! (`app/src/dictation.ts`).
//!
//! Le module (moteur + modèle) n'est pas dans l'application : il se
//! télécharge à la demande dans le dossier de données de l'application, voir
//! le crate `tm-dictee`. Une fois installé, tout se passe sur l'ordinateur,
//! sans Internet.
//!
//! Pendant la dictée, un fil (thread) à part :
//! 1. charge le modèle (la première fois seulement : il reste en mémoire) ;
//! 2. ouvre le micro (bibliothèque `cpal`) et reçoit le son par petits morceaux ;
//! 3. le passe au détecteur de voix, qui rend chaque phrase après une pause ;
//! 4. transcrit la phrase et l'envoie à l'éditeur (événement « dictee-texte »),
//!    qui l'écrit à l'endroit du curseur.
//!
//! Événements envoyés à l'éditeur :
//! - « dictee-etat » : `{ etat: "chargement" | "ecoute" | "arret" }` ;
//! - « dictee-texte » : le texte d'une phrase ;
//! - « dictee-niveau » : le volume du micro (0 à 1), pour l'indicateur ;
//! - « dictee-erreur » : un message à afficher ;
//! - « dictee-progression » : avancée de l'installation.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tm_dictee::{installation, Dossier, Moteur, Vocabulaire};

/// Ce que l'application garde en mémoire pour la dictée.
#[derive(Default)]
pub struct Dictee {
    /// Le modèle chargé (gardé entre deux dictées : le charger prend du temps).
    moteur: Arc<Mutex<Option<Moteur>>>,
    /// La dictée en cours : son signal d'arrêt.
    ecoute: Mutex<Option<Arc<AtomicBool>>>,
    /// L'installation en cours : son signal d'annulation.
    installation: Mutex<Option<Arc<AtomicBool>>>,
    /// Le vocabulaire a changé : recharger le modèle à la prochaine dictée.
    perime: Arc<AtomicBool>,
}

impl Dictee {
    /// Arrête la dictée et libère le modèle (avant d'effacer ses fichiers).
    pub fn liberer(&self) {
        if let Some(arret) = self.ecoute.lock().unwrap().as_ref() {
            arret.store(true, Ordering::Relaxed);
        }
        *self.moteur.lock().unwrap() = None;
    }
}

fn dossier(app: &AppHandle) -> Result<Dossier, String> {
    let base = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(Dossier(base.join("dictee")))
}

fn fichier_vocabulaire(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("dictee-vocabulaire.json"))
}

fn vocabulaire(app: &AppHandle) -> Vocabulaire {
    fichier_vocabulaire(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

#[derive(Serialize)]
pub struct Etat {
    /// La dictée existe pour ce type d'ordinateur.
    disponible: bool,
    installe: bool,
    /// Place occupée sur le disque (octets).
    taille: u64,
    /// Taille à télécharger (octets).
    a_telecharger: u64,
    installation_en_cours: bool,
    ecoute: bool,
}

#[tauri::command]
pub fn dictee_etat(app: AppHandle, etat: tauri::State<Dictee>) -> Result<Etat, String> {
    let d = dossier(&app)?;
    let installe = d.installe();
    Ok(Etat {
        disponible: installation::moteur().is_some(),
        installe,
        taille: if installe { d.taille() } else { 0 },
        a_telecharger: installation::moteur().map_or(0, |m| m.taille)
            + installation::MODELE.taille
            + installation::DETECTEUR.taille,
        installation_en_cours: etat.installation.lock().unwrap().is_some(),
        ecoute: etat.ecoute.lock().unwrap().is_some(),
    })
}

/// Télécharge et installe le module. Répond quand c'est fini (ou annulé).
#[tauri::command]
pub async fn dictee_installer(app: AppHandle) -> Result<(), String> {
    let etat = app.state::<Dictee>();
    let annule = Arc::new(AtomicBool::new(false));
    {
        let mut en_cours = etat.installation.lock().unwrap();
        if en_cours.is_some() {
            return Err("l'installation est déjà en cours".into());
        }
        *en_cours = Some(annule.clone());
    }
    let d = dossier(&app)?;
    // Un ancien modèle chargé utiliserait des fichiers qu'on va remplacer.
    *etat.moteur.lock().unwrap() = None;
    let app2 = app.clone();
    let resultat = tauri::async_runtime::spawn_blocking(move || {
        installation::installer(&d, &annule, |p| {
            let _ = app2.emit("dictee-progression", p);
        })
    })
    .await
    .map_err(|e| e.to_string());
    *etat.installation.lock().unwrap() = None;
    match resultat? {
        Ok(()) => Ok(()),
        Err(installation::Erreur::Annule) => Err("annulé".into()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub fn dictee_annuler_installation(etat: tauri::State<Dictee>) {
    if let Some(annule) = etat.installation.lock().unwrap().as_ref() {
        annule.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn dictee_desinstaller(app: AppHandle, etat: tauri::State<Dictee>) -> Result<(), String> {
    if etat.ecoute.lock().unwrap().is_some() {
        return Err("arrêtez d'abord la dictée".into());
    }
    // Libère le modèle et le moteur avant d'effacer leurs fichiers.
    *etat.moteur.lock().unwrap() = None;
    installation::desinstaller(&dossier(&app)?).map_err(|e| e.to_string())
}

/// Les commandes vocales, pour les montrer dans les réglages.
#[tauri::command]
pub fn dictee_commandes() -> Vec<(String, String)> {
    tm_dictee::commandes::liste()
}

#[tauri::command]
pub fn dictee_vocabulaire(app: AppHandle) -> Vocabulaire {
    vocabulaire(&app)
}

#[tauri::command]
pub fn dictee_enregistrer_vocabulaire(
    app: AppHandle,
    etat: tauri::State<Dictee>,
    vocabulaire: Vocabulaire,
) -> Result<(), String> {
    let chemin = fichier_vocabulaire(&app)?;
    if let Some(parent) = chemin.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&vocabulaire).map_err(|e| e.to_string())?;
    std::fs::write(chemin, json).map_err(|e| e.to_string())?;
    // Le modèle sera rechargé avec le nouveau vocabulaire à la prochaine dictée.
    etat.perime.store(true, Ordering::Relaxed);
    Ok(())
}

#[derive(Clone, Serialize)]
struct EtatDictee {
    etat: &'static str,
}

/// Commence la dictée (le micro s'ouvre une fois le modèle chargé).
#[tauri::command]
pub fn dictee_demarrer(app: AppHandle, etat: tauri::State<Dictee>) -> Result<(), String> {
    let d = dossier(&app)?;
    if !d.installe() {
        return Err("la dictée n'est pas installée".into());
    }
    let mut ecoute = etat.ecoute.lock().unwrap();
    if ecoute.is_some() {
        return Ok(());
    }
    let arret = Arc::new(AtomicBool::new(false));
    *ecoute = Some(arret.clone());
    let moteur = etat.moteur.clone();
    let perime = etat.perime.clone();
    let app2 = app.clone();
    std::thread::Builder::new()
        .name("dictee".into())
        .spawn(move || {
            if let Err(e) = dicter(&app2, &d, &moteur, &perime, &arret) {
                let _ = app2.emit("dictee-erreur", e);
            }
            *app2.state::<Dictee>().ecoute.lock().unwrap() = None;
            let _ = app2.emit("dictee-etat", EtatDictee { etat: "arret" });
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Arrête la dictée : la dernière phrase est encore transcrite.
#[tauri::command]
pub fn dictee_arreter(etat: tauri::State<Dictee>) {
    if let Some(arret) = etat.ecoute.lock().unwrap().as_ref() {
        arret.store(true, Ordering::Relaxed);
    }
}

/// Le travail du fil de la dictée (voir en haut du fichier).
fn dicter(
    app: &AppHandle,
    d: &Dossier,
    moteur: &Mutex<Option<Moteur>>,
    perime: &AtomicBool,
    arret: &AtomicBool,
) -> Result<(), String> {
    let mut garde = moteur.lock().unwrap();
    if garde.is_none() || perime.swap(false, Ordering::Relaxed) {
        *garde = None;
        let _ = app.emit("dictee-etat", EtatDictee { etat: "chargement" });
        *garde = Some(Moteur::charger(d, &vocabulaire(app))?);
    }
    let moteur = garde.as_ref().unwrap();
    let mut detecteur = moteur.detecteur(d)?;
    if arret.load(Ordering::Relaxed) {
        return Ok(());
    }

    // Le micro choisi dans les réglages du système.
    let micro = cpal::default_host()
        .default_input_device()
        .ok_or("aucun micro trouvé : branchez-en un, ou vérifiez les réglages du son")?;
    let reglage = micro.default_input_config().map_err(|e| erreur_micro("micro inutilisable", e))?;
    let voies = reglage.channels().max(1) as usize;
    let frequence = reglage.sample_rate();
    let (envoi, reception) = mpsc::channel::<Vec<f32>>();
    let erreur = |e: cpal::Error| eprintln!("micro : {e}");
    let config: cpal::StreamConfig = reglage.clone().into();

    // Le son arrive dans le format du micro : on le ramène en nombres à
    // virgule entre -1 et 1, sur une seule voie (moyenne des voies).
    macro_rules! flux {
        ($t:ty, $conv:expr) => {{
            let envoi = envoi.clone();
            micro.build_input_stream(
                config.clone(),
                move |donnees: &[$t], _: &cpal::InputCallbackInfo| {
                    let mono: Vec<f32> = donnees
                        .chunks(voies)
                        .map(|t| t.iter().map(|&x| $conv(x)).sum::<f32>() / voies as f32)
                        .collect();
                    let _ = envoi.send(mono);
                },
                erreur,
                None,
            )
        }};
    }
    let flux = match reglage.sample_format() {
        cpal::SampleFormat::F32 => flux!(f32, |x: f32| x),
        cpal::SampleFormat::I16 => flux!(i16, |x: i16| x as f32 / 32768.0),
        cpal::SampleFormat::U16 => flux!(u16, |x: u16| (x as f32 - 32768.0) / 32768.0),
        cpal::SampleFormat::I32 => flux!(i32, |x: i32| x as f32 / 2147483648.0),
        autre => return Err(format!("format de micro non pris en charge ({autre})")),
    }
    .map_err(|e| erreur_micro("le micro n'a pas pu être ouvert", e))?;
    drop(envoi);
    flux.play().map_err(|e| erreur_micro("le micro n'a pas pu démarrer", e))?;
    let _ = app.emit("dictee-etat", EtatDictee { etat: "ecoute" });

    let mut convertisseur = moteur.convertisseur(frequence);
    let ecrire = |phrases: Vec<Vec<f32>>| {
        for phrase in phrases {
            let texte = moteur.transcrire(&phrase);
            if !texte.is_empty() {
                let _ = app.emit("dictee-texte", texte);
            }
        }
    };
    let mut niveau = 0f32;
    let mut dernier_niveau = Instant::now();
    while !arret.load(Ordering::Relaxed) {
        let morceau = match reception.recv_timeout(Duration::from_millis(100)) {
            Ok(m) => m,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("le micro s'est arrêté".into()),
        };
        // Volume (pour l'indicateur), envoyé dix fois par seconde au plus.
        let fort = morceau.iter().fold(0f32, |m, x| m.max(x.abs()));
        niveau = niveau.max(fort);
        if dernier_niveau.elapsed() >= Duration::from_millis(100) {
            let _ = app.emit("dictee-niveau", niveau.min(1.0));
            niveau = 0.0;
            dernier_niveau = Instant::now();
        }
        let phrases = detecteur.ecouter(&convertisseur.convertir(&morceau));
        ecrire(phrases);
    }
    // Arrêt : on ferme le micro, puis on transcrit ce qui reste.
    drop(flux);
    let mut reste = Vec::new();
    while let Ok(m) = reception.try_recv() {
        reste.extend(convertisseur.convertir(&m));
    }
    let mut phrases = detecteur.ecouter(&reste);
    phrases.extend(detecteur.terminer());
    ecrire(phrases);
    Ok(())
}

/// Message clair quand le micro refuse de s'ouvrir.
fn erreur_micro(debut: &str, e: cpal::Error) -> String {
    if e.kind() == cpal::ErrorKind::PermissionDenied {
        if cfg!(target_os = "macos") {
            return "Text Machine n'a pas le droit d'utiliser le micro : autorisez-le dans Réglages Système > Confidentialité et sécurité > Micro".into();
        }
        return "Text Machine n'a pas le droit d'utiliser le micro : autorisez-le dans les réglages de confidentialité du système".into();
    }
    format!("{debut} : {e}")
}
