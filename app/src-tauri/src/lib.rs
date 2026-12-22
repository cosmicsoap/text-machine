//! Coquille Tauri : relie l'éditeur web au cœur Rust.
//!
//! Les commandes ci-dessous sont appelées depuis `app/src/main.ts` avec
//! `invoke(...)`. Le document circule au format JSON de TipTap, converti en
//! `tm_model::Document` à l'entrée.
//!
//! Comment lire ce fichier :
//! - chaque fonction marquée `#[tauri::command]` est une « porte » que
//!   l'éditeur peut ouvrir : `invoke("save_document", { path, file })` en
//!   TypeScript appelle `save_document(app, path, file)` ici. Les paramètres
//!   arrivent en JSON et serde les transforme en valeurs Rust (`String`,
//!   `NativeFile`…) ; la valeur renvoyée repart en JSON ;
//! - `Result<T, String>` : soit `Ok(T)` (réussi), soit `Err(message)`, que
//!   l'éditeur reçoit comme une erreur (affichée à l'écran) ;
//! - `app: AppHandle` n'est pas envoyé par l'éditeur : Tauri le fournit tout
//!   seul. Il donne accès à l'application (dossiers de réglages, fenêtre…) ;
//! - tout en bas, `run()` démarre l'application et donne à Tauri la liste
//!   des commandes autorisées (`generate_handler!`).
//!
//! Les `mod …;` ci-dessous incluent les autres fichiers de ce dossier.

mod correcteur;
mod dictee;
mod empreinte;
mod fonts;
mod formats;
mod guide;
mod infos;
mod modeles;
mod nettoyage;
mod pdf;
mod presse_papiers;
mod renommer;
mod sauvegardes;
mod session;
mod versions;
mod wiki;

use session::Session;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use tm_io_native::NativeFile;
use tm_model::{Document, PageSetup, StyleSheet, TextStats};

/// Un seul enregistrement ou export à la fois. Ces commandes travaillent à
/// côté de la fenêtre (`command(async)`) pour ne pas la figer ; sans ce
/// verrou, un ⌘S pendant l'enregistrement automatique pourrait écrire le
/// même fichier deux fois en même temps.
static ECRITURE: Mutex<()> = Mutex::new(());

fn un_a_la_fois() -> std::sync::MutexGuard<'static, ()> {
    ECRITURE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Mots et signes d'un document (ou d'une sélection, envoyée comme un
/// petit document).
#[tauri::command(async)]
fn text_stats(doc: Document) -> TextStats {
    doc.stats()
}

/// Ouvre un fichier (Word, Markdown, texte ou .tmd) et le renvoie à
/// l'éditeur. Le `?` arrête tout et renvoie l'erreur si la lecture échoue.
/// La lecture se fait à part : un gros fichier ne fige pas la fenêtre.
/// `aside` : le fichier est seulement lu, pour le comparer ou en garder une
/// version. Il ne devient ni le dernier fichier ouvert, ni un fichier récent.
#[tauri::command]
async fn open_document(app: AppHandle, path: String, aside: Option<bool>) -> Result<NativeFile, String> {
    let aside = aside.unwrap_or(false);
    let file = {
        let path = path.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if aside {
                return formats::read_aside(&path);
            }
            // L'empreinte avant la lecture : un changement entre les deux
            // sera vu au prochain enregistrement, jamais écrasé.
            let empreinte = empreinte::lire(&path);
            let file = formats::read(&path)?;
            empreinte::noter(&path, empreinte);
            Ok(file)
        })
        .await
        .map_err(|e| e.to_string())??
    };
    if !aside {
        remember(&app, &path);
    }
    Ok(file)
}

/// Enregistre le document dans `path`, au format donné par l'extension
/// (voir `formats.rs`), puis le note dans les fichiers récents. Si un autre
/// programme a modifié le fichier entre-temps, n'écrit rien et renvoie
/// `FICHIER_MODIFIE`, sauf si `force` est vrai (l'utilisateur a choisi).
#[tauri::command(async)]
fn save_document(app: AppHandle, path: String, file: NativeFile, force: Option<bool>) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    if !force.unwrap_or(false) && empreinte::modifie_ailleurs(&path) {
        return Err(empreinte::FICHIER_MODIFIE.into());
    }
    formats::write(&path, &file)?;
    empreinte::noter(&path, empreinte::lire(&path));
    remember(&app, &path);
    Ok(())
}

/// Le fichier ouvert a-t-il été modifié par un autre programme ? (attend la
/// fin d'un enregistrement en cours, pour ne pas le prendre pour un autre)
#[tauri::command(async)]
fn file_changed(path: String) -> bool {
    let _verrou = un_a_la_fois();
    empreinte::modifie_ailleurs(&path)
}

/// Ouvre un lien du document hors de Text Machine : une adresse web (ou
/// mail) dans le navigateur, un fichier avec l'application habituelle.
#[tauri::command]
fn open_link(app: AppHandle, target: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let lower = target.to_lowercase();
    if ["http://", "https://", "mailto:", "tel:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return app
            .opener()
            .open_url(target, None::<&str>)
            .map_err(|e| e.to_string());
    }
    let path = std::path::Path::new(&target);
    if !path.is_absolute() || !path.exists() {
        return Err(format!("Fichier introuvable : {target}"));
    }
    // Un lien dans un document reçu ne doit pas pouvoir lancer un programme.
    if is_program(path) {
        return Err(format!(
            "Par sécurité, Text Machine n'ouvre pas de programme depuis un lien ({}). Ouvrez-le vous-même si vous lui faites confiance.",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    app.opener()
        .open_path(target, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Programmes et scripts : un clic sur un lien ne les lance pas.
const PROGRAMS: &[&str] = &[
    "app", "appimage", "applescript", "bat", "cmd", "com", "command", "cpl", "desktop", "exe",
    "hta", "jar", "js", "jse", "lnk", "msi", "msix", "pif", "pkg", "ps1", "reg", "scpt", "scr",
    "sh", "terminal", "tool", "url", "vb", "vbe", "vbs", "workflow", "ws", "wsf", "wsh",
];

/// Ce chemin est-il un programme (ou un script) qu'on lancerait en l'ouvrant ?
fn is_program(path: &std::path::Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if PROGRAMS.contains(&ext.as_str()) {
        return true;
    }
    // Mac et Linux : un fichier exécutable sans extension se lancerait aussi.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if ext.is_empty() && path.is_file() {
            return std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
        }
    }
    false
}

/// Chemin sur un autre ordinateur (« \\serveur\partage », « //serveur ») :
/// le vérifier contacterait cet ordinateur, et Windows lui enverrait
/// l'identité de l'utilisateur.
fn is_network_path(path: &str) -> bool {
    path.starts_with("\\\\") || path.starts_with("//") || path.starts_with("\\/") || path.starts_with("/\\")
}

/// Ces fichiers existent-ils ? (pour signaler les liens cassés)
/// Les chemins réseau ne sont pas vérifiés (on les dit présents) : cette
/// vérification se fait toute seule, sans clic, dès qu'on ouvre un document.
#[tauri::command]
fn paths_exist(paths: Vec<String>) -> Vec<bool> {
    paths
        .iter()
        .map(|p| is_network_path(p) || std::path::Path::new(p).exists())
        .collect()
}

/// Les pages Markdown d'un dossier « wiki » (et de ses sous-dossiers).
#[tauri::command]
async fn list_wiki_pages(folder: String) -> Vec<wiki::WikiPage> {
    wiki::list_pages(std::path::Path::new(&folder))
}

/// Crée une page dans un dossier du wiki ; rend son chemin.
#[tauri::command]
fn create_wiki_page(folder: String, title: String) -> Result<String, String> {
    wiki::create_page(std::path::Path::new(&folder), &title)
}

/// Cherche un texte dans toutes les pages du dossier wiki.
#[tauri::command]
async fn search_wiki(folder: String, query: String) -> Vec<wiki::SearchHit> {
    wiki::search(std::path::Path::new(&folder), &query)
}

/// Un fichier texte ou Markdown mal encodé ? (message à montrer, ou rien)
#[tauri::command]
fn text_encoding_issue(path: String) -> Option<String> {
    let bytes = std::fs::read(&path).ok()?;
    wiki::decode(&bytes).1
}

/// Crée la page visée par un lien cassé (`path`, avec ce titre).
#[tauri::command]
fn create_wiki_page_at(path: String, title: String) -> Result<(), String> {
    wiki::create_page_at(std::path::Path::new(&path), &title)
}

/// Ajoute `path` en tête des fichiers récents (et comme dernier fichier).
fn remember(app: &AppHandle, path: &str) {
    // Ne pas pouvoir noter un fichier récent n'est pas grave.
    let _ = session::update(app, |s| s.remember(path));
}

/// Fichiers récents et documents ouverts la dernière fois.
#[tauri::command]
fn load_session(app: AppHandle) -> Session {
    session::load(&app)
}

/// Retient les documents ouverts dans une fenêtre (les onglets du haut), pour
/// les rouvrir au prochain lancement.
#[tauri::command(async)]
fn save_open_docs(app: AppHandle, window: tauri::WebviewWindow, open: session::OpenDocs) -> Result<(), String> {
    session::update(&app, |s| {
        s.last_file = open.docs.get(open.active).and_then(|d| d.path.clone());
        s.windows.insert(window.label().to_string(), open);
    })
}

/// Le rang, dans `others`, du même fichier que `path` : un fichier n'est
/// jamais ouvert deux fois, sinon une copie écraserait l'autre.
#[tauri::command(async)]
fn same_file(path: String, others: Vec<String>) -> Option<usize> {
    session::same_file(&path, &others)
}

/// Fichier > Fichiers récents > Vider la liste (les fichiers restent, et les
/// documents ouverts se rouvriront quand même).
#[tauri::command]
fn clear_recent(app: AppHandle) -> Result<(), String> {
    session::update(&app, |s| s.recent.clear())
}

/// Enregistre un document sans titre dans son brouillon.
#[tauri::command(async)]
fn save_draft(app: AppHandle, id: String, file: NativeFile) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    tm_io_native::save(session::draft_path(&app, &id)?, &file).map_err(|e| e.to_string())
}

/// Le document sans titre est fermé, ou il a maintenant un nom : son
/// brouillon ne sert plus.
#[tauri::command(async)]
fn delete_draft(app: AppHandle, id: String) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    match std::fs::remove_file(session::draft_path(&app, &id)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Le guide intégré (présentation et nouveautés). Il n'a pas de chemin :
/// l'interface ne l'enregistre jamais.
#[tauri::command]
fn open_guide(app: AppHandle) -> NativeFile {
    guide::document(&app.package_info().version.to_string())
}

#[tauri::command]
fn load_draft(app: AppHandle, id: String) -> Option<NativeFile> {
    session::load_draft(&app, &id)
}

/// Ouvre la fenêtre d'impression du système.
#[tauri::command]
fn print_document(webview: tauri::Webview) -> Result<(), String> {
    webview.print().map_err(|e| e.to_string())
}

/// Exporte une copie (Word, Markdown, texte…) sans changer le fichier ouvert.
/// Les notes de travail n'y sont pas, sauf si `include_notes` est vrai.
#[tauri::command(async)]
fn export_document(path: String, file: NativeFile, include_notes: Option<bool>) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    formats::write(&path, &file.for_output(include_notes.unwrap_or(false)))
}

/// Export en livre numérique (EPUB), voir le crate tm-export-epub.
#[tauri::command(async)]
fn export_epub(path: String, file: NativeFile, title: String, author: String, include_notes: Option<bool>) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    let file = file.for_output(include_notes.unwrap_or(false));
    let identifiant = tm_export_epub::identifiant(&path);
    let date = tm_export_epub::maintenant();
    let livre = tm_export_epub::Livre {
        titre: &title,
        auteur: &author,
        langue: "fr",
        identifiant: &identifiant,
        date: &date,
    };
    let octets = tm_export_epub::export(&file.tabs, &file.styles, &livre)?;
    std::fs::write(&path, octets).map_err(|e| format!("Impossible d'écrire {path} : {e}"))
}

/// « Enregistrer comme styles par défaut » : les nouveaux documents les
/// prendront.
#[tauri::command]
fn save_default_styles(app: AppHandle, styles: Option<StyleSheet>) -> Result<(), String> {
    session::update(&app, |s| s.default_styles = styles)
}

/// Export PDF avec Typst : les pages sont composées par le cœur Rust, à
/// partir du document (et non de l'écran). Le même sur Mac, Windows et Linux.
#[tauri::command]
async fn export_pdf_typst(
    app: AppHandle,
    path: String,
    file: NativeFile,
    include_notes: Option<bool>,
) -> Result<(), String> {
    // Sans les notes de travail, sauf si on a demandé de les inclure.
    let file = file.for_output(include_notes.unwrap_or(false));
    // Le dossier des polices importées dans Text Machine (s'il existe).
    let imported = fonts::fonts_dir(&app).ok();
    // Composer les pages prend un moment : on ne bloque pas la fenêtre.
    tauri::async_runtime::spawn_blocking(move || pdf::export_typst(&path, &file, imported.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

/// Ancien export « tel qu'à l'écran » (Mac et Windows) : enregistre la page
/// affichée en PDF, sans passer par l'impression.
#[tauri::command]
async fn export_pdf(
    window: tauri::WebviewWindow,
    path: String,
    page: PageSetup,
    pages: u32,
) -> Result<(), String> {
    pdf::export(&window, &path, &page, pages).await
}

#[cfg(test)]
mod tests_liens {
    use super::*;

    #[test]
    fn programmes_et_chemins_reseau() {
        assert!(is_program(std::path::Path::new("/tmp/x/Setup.EXE")));
        assert!(is_program(std::path::Path::new("/Applications/Calculator.app")));
        assert!(is_program(std::path::Path::new("/tmp/lancer.command")));
        assert!(!is_program(std::path::Path::new("/tmp/x/Roman.docx")));
        assert!(!is_program(std::path::Path::new("/tmp/x/plan.pdf")));
        assert!(is_network_path(r"\\serveur\partage\a.docx"));
        assert!(is_network_path("//serveur/partage/a.docx"));
        assert!(!is_network_path(r"C:\Users\moi\a.docx"));
        assert!(!is_network_path("/Users/moi/a.docx"));
        assert_eq!(paths_exist(vec![r"\\serveur\x.docx".into()]), vec![true]);
    }
}

// --- Polices --------------------------------------------------------------------

/// Familles des polices installées sur l'ordinateur (lues une seule fois).
#[tauri::command]
async fn list_system_fonts(app: AppHandle) -> Vec<fonts::FontFamily> {
    static CACHE: std::sync::OnceLock<Vec<fonts::FontFamily>> = std::sync::OnceLock::new();
    let disk = app.path().app_cache_dir().ok().map(|d| d.join("polices-systeme.json"));
    CACHE.get_or_init(|| fonts::system_families(disk.as_deref())).clone()
}

#[tauri::command]
fn list_imported_fonts(app: AppHandle) -> Result<Vec<fonts::ImportedFont>, String> {
    Ok(fonts::imported(&fonts::fonts_dir(&app)?))
}

/// Le contenu d'une police importée, pour que l'éditeur la charge.
#[tauri::command]
fn read_imported_font(app: AppHandle, file: String) -> Result<tauri::ipc::Response, String> {
    let path =
        fonts::safe_file(&fonts::fonts_dir(&app)?, &file).ok_or("nom de fichier invalide")?;
    Ok(tauri::ipc::Response::new(
        std::fs::read(path).map_err(|e| e.to_string())?,
    ))
}

#[tauri::command]
fn import_fonts(app: AppHandle, paths: Vec<String>) -> Result<Vec<String>, String> {
    fonts::import(&fonts::fonts_dir(&app)?, &paths)
}

#[tauri::command]
fn remove_imported_font(app: AppHandle, family: String) -> Result<(), String> {
    fonts::remove(&fonts::fonts_dir(&app)?, &family)
}

// --- Fermeture sans perdre les derniers mots ---------------------------------
//
// L'enregistrement automatique attend 1,5 s après la dernière frappe. Si l'on
// ferme la fenêtre (ou ⌘Q sur Mac) juste après avoir tapé, ces derniers mots
// seraient perdus. Alors on retient la fermeture, on prévient l'éditeur
// (« before-close »), il enregistre, puis il appelle `close_now`. Si
// l'éditeur ne répond pas (bloqué), on ferme quand même au bout de 10 s.

static CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Demande à l'éditeur d'enregistrer avant de quitter. Renvoie `true` si la
/// fermeture doit être retenue en attendant.
fn request_close(app: &AppHandle) -> bool {
    use std::sync::atomic::Ordering;
    if CLOSING.load(Ordering::SeqCst) {
        return false;
    }
    if app.emit("before-close", ()).is_err() {
        return false;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(10));
        CLOSING.store(true, Ordering::SeqCst);
        app.exit(0);
    });
    true
}

/// Fichier > Quitter (et Ctrl+Q sous Windows et Linux) : comme fermer la
/// fenêtre, on laisse d'abord l'éditeur enregistrer.
#[tauri::command]
fn quitter(app: AppHandle) {
    if !request_close(&app) {
        app.exit(0);
    }
}

/// L'éditeur a tout enregistré : on quitte pour de bon.
#[tauri::command]
fn close_now(app: AppHandle) {
    CLOSING.store(true, std::sync::atomic::Ordering::SeqCst);
    app.exit(0);
}

/// Sur Mac : le menu habituel de Tauri, mais « Quitter » (⌘Q) passe par
/// `request_close` au lieu d'arrêter l'application d'un coup, et
/// « Fichier > Fermer » (⌘W) ferme le document (l'éditeur le fait, comme
/// Fichier > Fermer de son propre menu), pas la fenêtre.
///
/// `textes` donne les libellés dans la langue de l'interface (envoyés par
/// l'éditeur, voir `traduire_menu`) ; sans eux, le menu est en anglais.
#[cfg(target_os = "macos")]
fn mac_menu(
    app: &AppHandle,
    textes: &std::collections::HashMap<String, String>,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    let nom = app.package_info().name.clone();
    // Libellé traduit, ou celui par défaut ; « {0} » devient le nom de l'appli.
    let l = |cle: &str, defaut: &str| textes.get(cle).map(String::as_str).unwrap_or(defaut).replace("{0}", &nom);
    let sep = || PredefinedMenuItem::separator(app);
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                nom.clone(),
                true,
                &[
                    // La même fenêtre que Aide > À propos, sur les trois systèmes.
                    &MenuItem::with_id(app, "a_propos", l("about", "About {0}"), true, None::<&str>)?,
                    &sep()?,
                    // Sans raccourci : ⌘, met en indice, comme dans Google Docs.
                    &MenuItem::with_id(app, "reglages", l("settings", "Settings…"), true, None::<&str>)?,
                    &sep()?,
                    &PredefinedMenuItem::services(app, Some(l("services", "Services").as_str()))?,
                    &sep()?,
                    &PredefinedMenuItem::hide(app, Some(l("hide", "Hide {0}").as_str()))?,
                    &PredefinedMenuItem::hide_others(app, Some(l("hide_others", "Hide Others").as_str()))?,
                    &sep()?,
                    &MenuItem::with_id(app, "quitter", l("quit", "Quit {0}"), true, Some("CmdOrCtrl+Q"))?,
                ],
            )?,
            &Submenu::with_items(
                app,
                l("file", "File"),
                true,
                &[&MenuItem::with_id(app, "fermer", l("close", "Close"), true, Some("CmdOrCtrl+W"))?],
            )?,
            &Submenu::with_items(
                app,
                l("edit", "Edit"),
                true,
                &[
                    &PredefinedMenuItem::undo(app, Some(l("undo", "Undo").as_str()))?,
                    &PredefinedMenuItem::redo(app, Some(l("redo", "Redo").as_str()))?,
                    &sep()?,
                    &PredefinedMenuItem::cut(app, Some(l("cut", "Cut").as_str()))?,
                    &PredefinedMenuItem::copy(app, Some(l("copy", "Copy").as_str()))?,
                    &PredefinedMenuItem::paste(app, Some(l("paste", "Paste").as_str()))?,
                    // Sans raccourci ici : l'éditeur s'occupe de ⇧⌘V.
                    &MenuItem::with_id(app, "coller_texte", l("paste_plain", "Paste Without Formatting"), true, None::<&str>)?,
                    &PredefinedMenuItem::select_all(app, Some(l("select_all", "Select All").as_str()))?,
                ],
            )?,
            &Submenu::with_items(
                app,
                l("view", "View"),
                true,
                &[&PredefinedMenuItem::fullscreen(app, Some(l("fullscreen", "Toggle Full Screen").as_str()))?],
            )?,
            &Submenu::with_items(
                app,
                l("window", "Window"),
                true,
                &[
                    &PredefinedMenuItem::minimize(app, Some(l("minimize", "Minimize").as_str()))?,
                    &PredefinedMenuItem::maximize(app, Some(l("maximize", "Zoom").as_str()))?,
                    &sep()?,
                    // Sans raccourci : ⌘W ferme le document (menu Fichier).
                    &MenuItem::with_id(app, "fermer_fenetre", l("close_window", "Close Window"), true, None::<&str>)?,
                ],
            )?,
        ],
    )
}

/// Met le menu du Mac dans la langue de l'interface (appelé par l'éditeur au
/// démarrage). Sous Windows et Linux, il n'y a pas de menu système : rien à faire.
#[tauri::command]
fn traduire_menu(app: AppHandle, textes: std::collections::HashMap<String, String>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let menu = mac_menu(&app, &textes).map_err(|e| e.to_string())?;
        app.set_menu(menu).map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, textes);
    Ok(())
}

// --- Fichiers ouverts d'un double-clic --------------------------------------
//
// Windows et Linux passent le fichier en argument au lancement ; macOS
// l'envoie par un événement (au lancement comme quand l'app tourne déjà).
// Les chemins attendent ici que l'éditeur les prenne (`take_opened_files`),
// et l'événement « open-files » le prévient quand il en arrive de nouveaux.

#[derive(Default)]
struct OpenedFiles(Mutex<Vec<String>>);

/// Les arguments qui sont des fichiers que Text Machine sait ouvrir.
fn openable_files(args: impl IntoIterator<Item = String>) -> Vec<String> {
    args.into_iter()
        .filter(|a| !a.starts_with('-'))
        .filter(|a| {
            let path = std::path::Path::new(a);
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
            matches!(ext.as_str(), "docx" | "odt" | "md" | "markdown" | "txt" | "tmd") && path.is_file()
        })
        .collect()
}

fn deliver(app: &AppHandle, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    app.state::<OpenedFiles>().0.lock().unwrap().extend(paths);
    let _ = app.emit("open-files", ());
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn take_opened_files(opened: tauri::State<OpenedFiles>) -> Vec<String> {
    std::mem::take(&mut *opened.0.lock().unwrap())
}

/// Démarre l'application (appelé par `main.rs`). On assemble l'application
/// pièce par pièce avec un « builder » : chaque `.plugin(…)` ajoute un
/// module de Tauri (boîtes de dialogue, mises à jour…), `.manage(…)` range
/// une donnée partagée, `.invoke_handler(…)` liste les commandes, puis
/// `.build(…)` lit `tauri.conf.json` et `.run(…)` ouvre la fenêtre et
/// tourne jusqu'à ce qu'on quitte.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let at_launch = openable_files(std::env::args().skip(1));
    let builder = tauri::Builder::default();
    // Une seule fenêtre Text Machine à la fois : un double-clic sur un
    // fichier alors que l'app tourne déjà l'envoie à celle qui est ouverte.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        deliver(app, openable_files(args.into_iter().skip(1)));
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_focus();
        }
    }));
    // La fenêtre se rouvre à la taille et à la place où on l'a laissée (pas en
    // plein écran : on en sort en quittant).
    #[cfg(desktop)]
    let builder = {
        use tauri_plugin_window_state::StateFlags;
        builder.plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
    };
    builder
        .manage(OpenedFiles(Mutex::new(at_launch)))
        .manage(dictee::Dictee::default())
        .manage(correcteur::Correcteur::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|_app| {
            #[cfg(target_os = "macos")]
            {
                let menu = mac_menu(_app.handle(), &Default::default())?;
                _app.set_menu(menu)?;
            }
            Ok(())
        })
        .on_menu_event(|app, event| {
            match event.id().0.as_str() {
                "quitter" => {
                    if !request_close(app) {
                        app.exit(0);
                    }
                }
                "coller_texte" => {
                    let _ = app.emit("menu-paste-plain", ());
                }
                "reglages" => {
                    let _ = app.emit("menu-settings", ());
                }
                "a_propos" => {
                    let _ = app.emit("menu-about", ());
                }
                "fermer" => {
                    let _ = app.emit("menu-close-document", ());
                }
                "fermer_fenetre" => {
                    // Passe par `CloseRequested` : on enregistre avant.
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.close();
                    }
                }
                _ => {}
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if request_close(window.app_handle()) {
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            text_stats,
            traduire_menu,
            list_wiki_pages,
            create_wiki_page,
            create_wiki_page_at,
            search_wiki,
            text_encoding_issue,
            list_system_fonts,
            list_imported_fonts,
            read_imported_font,
            import_fonts,
            remove_imported_font,
            save_default_styles,
            open_document,
            save_document,
            file_changed,
            infos::infos_systeme,
            modeles::modeles_liste,
            modeles::modeles_dossier,
            modeles::modeles_enregistrer,
            renommer::renommer_document,
            renommer::montrer_fichier,
            open_link,
            paths_exist,
            load_session,
            save_open_docs,
            same_file,
            clear_recent,
            presse_papiers::presse_papiers,
            presse_papiers::presse_papiers_image,
            save_draft,
            load_draft,
            delete_draft,
            open_guide,
            print_document,
            export_document,
            export_epub,
            export_pdf,
            export_pdf_typst,
            take_opened_files,
            close_now,
            quitter,
            sauvegardes::sauvegardes_dossier,
            sauvegardes::sauvegarder,
            sauvegardes::sauvegarder_original,
            sauvegardes::lister_sauvegardes,
            sauvegardes::ouvrir_sauvegarde,
            versions::list_versions,
            versions::read_version,
            versions::save_version,
            versions::delete_version,
            versions::copy_versions,
            versions::clear_versions,
            correcteur::correcteur_etat,
            correcteur::correcteur_installer,
            correcteur::correcteur_annuler_installation,
            correcteur::correcteur_desinstaller,
            correcteur::correcteur_code,
            dictee::dictee_etat,
            dictee::dictee_installer,
            dictee::dictee_annuler_installation,
            dictee::dictee_desinstaller,
            dictee::dictee_vocabulaire,
            dictee::dictee_commandes,
            dictee::dictee_enregistrer_vocabulaire,
            dictee::dictee_demarrer,
            dictee::dictee_arreter,
            nettoyage::nettoyage_etat,
            nettoyage::nettoyage_tout_effacer
        ])
        .build(tauri::generate_context!())
        .expect("erreur au lancement de Text Machine")
        // Appelé pour chaque événement de l'application. Sur Mac, ouvrir un
        // fichier depuis le Finder arrive ici (`RunEvent::Opened`).
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                let paths = urls
                    .iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .map(|p| p.to_string_lossy().into_owned());
                deliver(_app, openable_files(paths));
            }
        });
}
