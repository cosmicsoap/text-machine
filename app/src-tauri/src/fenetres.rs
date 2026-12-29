//! Gestion de plusieurs fenêtres (documents côte à côte).
//!
//! La première fenêtre s'appelle « main », les suivantes « doc-2 », « doc-3 »…
//! Chacune a ses onglets de documents, conservés dans la session
//! (`session.windows`). Un document n'est ouvert que dans une fenêtre à la
//! fois, pour éviter les écrasements.
//!
//! Avant de se fermer, une fenêtre enregistre (« before-close » dans main.ts)
//! puis appelle `close_now`. La fermeture de la dernière arrête l'application.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::session::{self, OpenDoc, OpenDocs};

pub const PRINCIPALE: &str = "main";

/// Fenêtres dont l'enregistrement est attendu avant de quitter (`None` : aucun
/// arrêt en cours).
static DEPART: Mutex<Option<BTreeSet<String>>> = Mutex::new(None);

/// Fenêtre active : celle qui a le focus, sinon la principale, sinon une autre.
pub fn courante(app: &AppHandle) -> Option<WebviewWindow> {
    let fenetres = app.webview_windows();
    fenetres
        .values()
        .find(|f| f.is_focused().unwrap_or(false))
        .or_else(|| fenetres.get(PRINCIPALE))
        .or_else(|| fenetres.values().next())
        .cloned()
}

/// Émet un événement vers la fenêtre active.
pub fn prevenir(app: &AppHandle, evenement: &str) {
    if let Some(f) = courante(app) {
        let _ = f.emit_to(f.label(), evenement, ());
    }
}

/// Premier nom libre : « doc-2 », « doc-3 »…
fn nom_libre(pris: impl Fn(&str) -> bool) -> String {
    (2..).map(|n| format!("doc-{n}")).find(|nom| !pris(nom)).unwrap()
}

/// Ouvre une fenêtre, qui restaure ses documents depuis la session.
fn creer(app: &AppHandle, nom: &str) -> Result<WebviewWindow, String> {
    WebviewWindowBuilder::new(app, nom, WebviewUrl::default())
        .title("Typing Machine")
        .inner_size(1100.0, 800.0)
        .min_inner_size(600.0, 400.0)
        // Même réglage que la fenêtre principale (tauri.conf.json) : le
        // glisser-déposer est géré par la page.
        .disable_drag_drop_handler()
        .build()
        .map_err(|e| e.to_string())
}

/// Appelé au lancement, avant la lecture de la session par la fenêtre
/// principale. Si celle-ci avait été fermée avant les autres, la première prend
/// sa place. Renvoie les autres fenêtres à rouvrir.
fn a_rouvrir(fenetres: &mut BTreeMap<String, OpenDocs>) -> Vec<String> {
    fenetres.retain(|nom, f| nom == PRINCIPALE || !f.docs.is_empty());
    if !fenetres.contains_key(PRINCIPALE) {
        if let Some((_, docs)) = fenetres.pop_first() {
            fenetres.insert(PRINCIPALE.into(), docs);
        }
    }
    fenetres.keys().filter(|n| *n != PRINCIPALE).cloned().collect()
}

/// Rouvre les fenêtres de la session précédente.
pub fn rouvrir(app: &AppHandle) {
    let mut noms = Vec::new();
    let _ = session::update(app, |s| noms = a_rouvrir(&mut s.windows));
    for nom in noms {
        if let Err(e) = creer(app, &nom) {
            eprintln!("Fenêtre {nom} non rouverte : {e}");
        }
    }
}

/// Affiche un document dans l'autre fenêtre, ou dans une nouvelle s'il n'y en a
/// pas, et partage l'écran entre les deux. L'éditeur a déjà retiré le document
/// de ses onglets.
#[tauri::command]
pub async fn ouvrir_a_cote(app: AppHandle, window: WebviewWindow, doc: OpenDoc) -> Result<(), String> {
    let autre = app.webview_windows().into_iter().find(|(nom, _)| nom != window.label()).map(|(_, f)| f);
    // Une fenêtre déjà placée à gauche y reste.
    let gauche = |f: &WebviewWindow| f.outer_position().map(|p| p.x).unwrap_or(0);
    let a_gauche = autre.as_ref().is_some_and(|f| gauche(f) < gauche(&window));
    let autre = match autre {
        Some(f) => {
            f.emit_to(f.label(), "adopt-document", doc).map_err(|e| e.to_string())?;
            f
        }
        None => {
            let nom = nom_libre(|n| app.get_webview_window(n).is_some());
            session::update(&app, |s| {
                s.windows.insert(nom.clone(), OpenDocs { docs: vec![doc], active: 0 });
            })?;
            creer(&app, &nom)?
        }
    };
    partager_ecran(if a_gauche { [&autre, &window] } else { [&window, &autre] });
    let _ = autre.set_focus();
    Ok(())
}

/// Moitiés gauche et droite de l'écran (position, taille). `None` si elles sont
/// plus étroites que la largeur minimale des fenêtres.
fn moities(x: i32, y: i32, largeur: u32, hauteur: u32, mini: u32) -> Option<[(i32, i32, u32, u32); 2]> {
    let demi = largeur / 2;
    (demi >= mini).then_some([(x, y, demi, hauteur), (x + demi as i32, y, demi, hauteur)])
}

/// Place deux fenêtres côte à côte sur l'écran de la première.
fn partager_ecran(fenetres: [&WebviewWindow; 2]) {
    let Ok(Some(ecran)) = fenetres[0].current_monitor() else { return };
    let zone = ecran.work_area();
    let mini = (600.0 * ecran.scale_factor()) as u32;
    let Some(places) = moities(zone.position.x, zone.position.y, zone.size.width, zone.size.height, mini) else {
        return;
    };
    for (fenetre, (x, y, l, h)) in fenetres.into_iter().zip(places) {
        if fenetre.is_fullscreen().unwrap_or(false) {
            let _ = fenetre.set_fullscreen(false);
        }
        let _ = fenetre.unmaximize();
        // La taille demandée est la taille intérieure : le cadre est déduit.
        let cadre = match (fenetre.outer_size(), fenetre.inner_size()) {
            (Ok(o), Ok(i)) => (o.width.saturating_sub(i.width), o.height.saturating_sub(i.height)),
            _ => (0, 0),
        };
        let _ = fenetre.set_position(PhysicalPosition::new(x, y));
        let _ = fenetre.set_size(PhysicalSize::new(l.saturating_sub(cadre.0), h.saturating_sub(cadre.1)));
    }
}

/// Indique si le fichier est ouvert dans une autre fenêtre. Avec `montrer`,
/// celle-ci passe au premier plan et l'affiche.
#[tauri::command(async)]
pub fn ouvert_ailleurs(app: AppHandle, window: WebviewWindow, path: String, montrer: bool) -> bool {
    for (nom, docs) in session::windows(&app) {
        if nom == window.label() {
            continue;
        }
        let Some(fenetre) = app.get_webview_window(&nom) else { continue };
        let chemins: Vec<String> = docs.docs.iter().filter_map(|d| d.path.clone()).collect();
        let Some(rang) = session::same_file(&path, &chemins) else { continue };
        if montrer {
            let doc = OpenDoc { path: Some(chemins[rang].clone()), draft: None };
            let _ = fenetre.emit_to(&nom, "adopt-document", doc);
            let _ = fenetre.unminimize();
            let _ = fenetre.set_focus();
        }
        return true;
    }
    false
}

/// Demande à toutes les fenêtres d'enregistrer, puis quitte. Renvoie `true` si
/// l'arrêt doit être retenu en attendant leur réponse.
pub fn quitter(app: &AppHandle) -> bool {
    {
        let mut depart = DEPART.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(restantes) = depart.as_ref() {
            return !restantes.is_empty();
        }
        *depart = Some(app.webview_windows().into_keys().collect());
    }
    if app.emit("before-close", ()).is_err() {
        return false;
    }
    // Délai maximal : une fenêtre bloquée n'empêche pas de quitter.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        app.exit(0);
    });
    true
}

/// Fermeture d'une fenêtre, après enregistrement. Celle de la dernière quitte
/// l'application. Renvoie `true` si la fermeture doit être retenue.
pub fn fermer(app: &AppHandle, nom: &str) -> bool {
    if app.webview_windows().len() <= 1 {
        return quitter(app);
    }
    let Some(fenetre) = app.get_webview_window(nom) else { return false };
    if fenetre.emit_to(nom, "before-close", ()).is_err() {
        return false;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        let _ = fenetre.destroy();
    });
    true
}

/// Appelé par une fenêtre une fois ses documents enregistrés. Pendant l'arrêt,
/// l'application quitte quand toutes ont répondu et la session garde leurs
/// documents. Sinon, la fenêtre se ferme seule : les documents de `docs` (sans
/// titre) passent dans une autre fenêtre, ses fichiers sont refermés et les
/// brouillons vides (`vides`) supprimés.
#[tauri::command]
pub fn close_now(app: AppHandle, window: WebviewWindow, docs: Vec<OpenDoc>, vides: Vec<String>) {
    let nom = window.label().to_string();
    {
        let mut depart = DEPART.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(restantes) = depart.as_mut() {
            restantes.remove(&nom);
            if restantes.is_empty() {
                app.exit(0);
            }
            return;
        }
    }
    let autre = app.webview_windows().into_iter().find(|(n, _)| *n != nom).map(|(_, f)| f);
    let Some(autre) = autre else { return app.exit(0) };
    let _ = session::update(&app, |s| {
        s.windows.remove(&nom);
    });
    for doc in docs {
        let _ = autre.emit_to(autre.label(), "adopt-document", doc);
    }
    for id in vides {
        let _ = session::delete_draft(&app, &id);
    }
    let _ = window.destroy();
}

/// Nombre d'autres fenêtres ouvertes.
#[tauri::command]
pub fn autres_fenetres(app: AppHandle, window: WebviewWindow) -> usize {
    app.webview_windows().keys().filter(|n| *n != window.label()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs(paths: &[&str]) -> OpenDocs {
        OpenDocs {
            docs: paths.iter().map(|p| OpenDoc { path: Some(p.to_string()), draft: None }).collect(),
            active: 0,
        }
    }

    #[test]
    fn rouvrir_les_fenetres() {
        let mut f = BTreeMap::from([("main".to_string(), docs(&["/a"])), ("doc-2".to_string(), docs(&["/b"])), ("doc-3".to_string(), docs(&[]))]);
        assert_eq!(a_rouvrir(&mut f), ["doc-2"]);

        // Fenêtre principale fermée : une autre prend sa place.
        let mut f = BTreeMap::from([("doc-2".to_string(), docs(&["/b"]))]);
        assert!(a_rouvrir(&mut f).is_empty());
        assert_eq!(f["main"], docs(&["/b"]));

        assert!(a_rouvrir(&mut BTreeMap::new()).is_empty());
    }

    #[test]
    fn noms_et_moities() {
        assert_eq!(nom_libre(|n| n == "doc-2"), "doc-3");
        assert_eq!(moities(0, 25, 1600, 875, 600), Some([(0, 25, 800, 875), (800, 25, 800, 875)]));
        assert_eq!(moities(0, 0, 1000, 800, 600), None);
    }
}
