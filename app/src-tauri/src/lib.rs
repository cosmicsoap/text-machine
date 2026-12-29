//! Application Tauri : relie l'éditeur web aux crates Rust.
//!
//! Les fonctions `#[tauri::command]` sont appelées par l'éditeur avec
//! `invoke(...)`. Le document circule au format JSON de TipTap, converti en
//! `tm_model::Document`. Les commandes renvoient `Result<T, String>` ; le
//! message d'erreur est affiché par l'éditeur. `run()` démarre l'application et
//! déclare les commandes (`generate_handler!`).

mod correcteur;
mod dictee;
mod dossiers;
mod empreinte;
mod fenetres;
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

use tauri::{AppHandle, Manager};
use tm_io_native::NativeFile;
use tm_model::{Document, PageSetup, StyleSheet, TextStats};

/// Sérialise les enregistrements et les exports. Ces commandes s'exécutent hors
/// du thread de l'interface (`command(async)`) : sans verrou, ⌘S pendant
/// l'enregistrement automatique pourrait écrire deux fois le même fichier en
/// parallèle.
static ECRITURE: Mutex<()> = Mutex::new(());

fn un_a_la_fois() -> std::sync::MutexGuard<'static, ()> {
    ECRITURE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Nombre de mots et de signes d'un document ou d'une sélection (envoyée comme
/// un document).
#[tauri::command(async)]
fn text_stats(doc: Document) -> TextStats {
    doc.stats()
}

/// Ouvre un fichier et le renvoie à l'éditeur. La lecture se fait hors du
/// thread de l'interface. `aside` : lecture seule (comparaison, version), sans
/// toucher au dernier fichier ouvert ni aux fichiers récents.
#[tauri::command]
async fn open_document(app: AppHandle, path: String, aside: Option<bool>) -> Result<NativeFile, String> {
    let aside = aside.unwrap_or(false);
    let file = {
        let path = path.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if aside {
                return formats::read_aside(&path);
            }
            // Empreinte prise avant la lecture : un changement entre les deux
            // est détecté au prochain enregistrement.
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

/// Enregistre le document dans `path`, au format donné par l'extension (voir
/// `formats.rs`), puis l'ajoute aux fichiers récents. Si un autre programme a
/// modifié le fichier, n'écrit rien et renvoie `FICHIER_MODIFIE`, sauf avec
/// `force`.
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

/// Indique si le fichier ouvert a été modifié par un autre programme. Attend la
/// fin d'un enregistrement en cours, pour ne pas le confondre avec une
/// modification externe.
#[tauri::command(async)]
fn file_changed(path: String) -> bool {
    let _verrou = un_a_la_fois();
    empreinte::modifie_ailleurs(&path)
}

/// Ouvre un lien hors de Typing Machine : adresse web ou mail dans le navigateur,
/// fichier avec l'application par défaut.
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
    // Sécurité : un lien ne doit pas pouvoir lancer un programme.
    if is_program(path) {
        return Err(format!(
            "Par sécurité, Typing Machine n'ouvre pas de programme depuis un lien ({}). Ouvrez-le vous-même si vous lui faites confiance.",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    app.opener()
        .open_path(target, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Extensions de programmes et de scripts, refusées par `open_link`.
const PROGRAMS: &[&str] = &[
    "app", "appimage", "applescript", "bat", "cmd", "com", "command", "cpl", "desktop", "exe",
    "hta", "jar", "js", "jse", "lnk", "msi", "msix", "pif", "pkg", "ps1", "reg", "scpt", "scr",
    "sh", "terminal", "tool", "url", "vb", "vbe", "vbs", "workflow", "ws", "wsf", "wsh",
];

/// Indique si l'ouverture de ce chemin lancerait un programme ou un script.
fn is_program(path: &std::path::Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if PROGRAMS.contains(&ext.as_str()) {
        return true;
    }
    // Mac et Linux : un fichier exécutable sans extension est aussi un
    // programme.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if ext.is_empty() && path.is_file() {
            return std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
        }
    }
    false
}

/// Chemin réseau (« \\serveur\partage », « //serveur »). Le vérifier
/// contacterait le serveur, et Windows lui enverrait les identifiants de
/// l'utilisateur.
fn is_network_path(path: &str) -> bool {
    path.starts_with("\\\\") || path.starts_with("//") || path.starts_with("\\/") || path.starts_with("/\\")
}

/// Indique quels fichiers existent (détection des liens cassés). Les chemins
/// réseau sont déclarés présents sans vérification : cette commande s'exécute à
/// l'ouverture d'un document, sans action de l'utilisateur.
#[tauri::command]
fn paths_exist(paths: Vec<String>) -> Vec<bool> {
    paths
        .iter()
        .map(|p| is_network_path(p) || std::path::Path::new(p).exists())
        .collect()
}

/// Pages Markdown d'un dossier « wiki » et de ses sous-dossiers.
#[tauri::command]
async fn list_wiki_pages(folder: String) -> Vec<wiki::WikiPage> {
    wiki::list_pages(std::path::Path::new(&folder))
}

/// Crée une page dans un dossier du wiki et renvoie son chemin.
#[tauri::command]
fn create_wiki_page(folder: String, title: String) -> Result<String, String> {
    wiki::create_page(std::path::Path::new(&folder), &title)
}

/// Cherche un texte dans toutes les pages du dossier wiki.
#[tauri::command]
async fn search_wiki(folder: String, query: String) -> Vec<wiki::SearchHit> {
    wiki::search(std::path::Path::new(&folder), &query)
}

/// Avertissement si un fichier texte ou Markdown est mal encodé.
#[tauri::command]
fn text_encoding_issue(path: String) -> Option<String> {
    let bytes = std::fs::read(&path).ok()?;
    wiki::decode(&bytes).1
}

/// Crée la page visée par un lien cassé.
#[tauri::command]
fn create_wiki_page_at(path: String, title: String) -> Result<(), String> {
    wiki::create_page_at(std::path::Path::new(&path), &title)
}

/// Place `path` en tête des fichiers récents.
fn remember(app: &AppHandle, path: &str) {
    // Un échec ici n'empêche pas l'opération.
    let _ = session::update(app, |s| s.remember(path));
}

/// Fichiers récents et documents ouverts de la session précédente.
#[tauri::command]
fn load_session(app: AppHandle) -> Session {
    session::load(&app)
}

/// Mémorise les documents ouverts dans une fenêtre, pour les rouvrir au
/// prochain lancement.
#[tauri::command(async)]
fn save_open_docs(app: AppHandle, window: tauri::WebviewWindow, open: session::OpenDocs) -> Result<(), String> {
    session::update(&app, |s| {
        s.last_file = open.docs.get(open.active).and_then(|d| d.path.clone());
        s.windows.insert(window.label().to_string(), open);
    })
}

/// Rang dans `others` du même fichier que `path`. Évite d'ouvrir deux fois un
/// fichier, dont une copie écraserait l'autre.
#[tauri::command(async)]
fn same_file(path: String, others: Vec<String>) -> Option<usize> {
    session::same_file(&path, &others)
}

/// Fichier > Fichiers récents > Vider la liste. Les fichiers et les documents
/// ouverts ne sont pas affectés.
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

/// Supprime le brouillon d'un document sans titre fermé ou enregistré dans un
/// fichier.
#[tauri::command(async)]
fn delete_draft(app: AppHandle, id: String) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    session::delete_draft(&app, &id)
}

/// Guide intégré. Sans chemin : l'interface ne l'enregistre pas.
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

/// Exporte une copie sans changer le fichier ouvert. Les notes de travail sont
/// exclues, sauf avec `include_notes`.
#[tauri::command(async)]
fn export_document(path: String, file: NativeFile, include_notes: Option<bool>) -> Result<(), String> {
    let _verrou = un_a_la_fois();
    formats::write(&path, &file.for_output(include_notes.unwrap_or(false)))
}

/// Export EPUB (crate tm-export-epub).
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

/// Styles par défaut des nouveaux documents.
#[tauri::command]
fn save_default_styles(app: AppHandle, styles: Option<StyleSheet>) -> Result<(), String> {
    session::update(&app, |s| s.default_styles = styles)
}

/// Export PDF avec Typst, composé à partir du document et non de l'écran.
#[tauri::command]
async fn export_pdf_typst(
    app: AppHandle,
    path: String,
    file: NativeFile,
    include_notes: Option<bool>,
) -> Result<(), String> {
    // Notes de travail exclues, sauf demande explicite.
    let file = file.for_output(include_notes.unwrap_or(false));
    // Dossier des polices importées, s'il existe.
    let imported = fonts::fonts_dir(&app).ok();
    // Composition hors du thread de l'interface.
    tauri::async_runtime::spawn_blocking(move || pdf::export_typst(&path, &file, imported.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

/// Export PDF « tel qu'à l'écran » (Mac et Windows) : la page affichée, sans
/// passer par l'impression.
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

/// Familles de polices installées sur le système (lues une seule fois).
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

/// Contenu d'une police importée, chargée par l'éditeur.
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

// --- Fermeture ---------------------------------------------------------------
//
// L'enregistrement automatique attend 1,5 s après la dernière frappe. Pour ne
// pas perdre ces modifications, la fermeture est retenue : l'éditeur reçoit
// « before-close », enregistre, puis appelle `close_now`. Sans réponse au bout
// de 10 s, la fermeture a lieu quand même. Voir `fenetres.rs`.

/// Fichier > Quitter (Ctrl+Q sous Windows et Linux) : quitte après
/// enregistrement.
#[tauri::command]
fn quitter(app: AppHandle) {
    if !fenetres::quitter(&app) {
        app.exit(0);
    }
}

/// Menu du Mac : celui de Tauri, sauf « Quitter » (⌘Q), qui passe par
/// `fenetres::quitter`, et « Fermer » (⌘W), qui ferme le document et non la
/// fenêtre.
///
/// `textes` : libellés dans la langue de l'interface (voir `traduire_menu`), en
/// anglais par défaut.
#[cfg(target_os = "macos")]
fn mac_menu(
    app: &AppHandle,
    textes: &std::collections::HashMap<String, String>,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    let nom = app.package_info().name.clone();
    // Libellé traduit ou par défaut ; « {0} » est remplacé par le nom de
    // l'application.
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
                    // Même fenêtre que Aide > À propos.
                    &MenuItem::with_id(app, "a_propos", l("about", "About {0}"), true, None::<&str>)?,
                    &sep()?,
                    // Sans raccourci : ⌘, est utilisé pour l'indice.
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
                    // Sans raccourci : ⇧⌘V est géré par l'éditeur.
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
                    // Sans raccourci : ⌘W ferme le document.
                    &MenuItem::with_id(app, "fermer_fenetre", l("close_window", "Close Window"), true, None::<&str>)?,
                ],
            )?,
        ],
    )
}

/// Traduit le menu du Mac (appelé par l'éditeur au démarrage). Sans effet sous
/// Windows et Linux.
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

// --- Fichiers ouverts depuis le système ---------------------------------------
//
// Windows et Linux passent le fichier en argument au lancement ; macOS envoie
// un événement, au lancement ou ensuite. Les chemins sont mis en attente
// jusqu'à l'appel de `take_opened_files` ; « open-files » signale les nouveaux.

#[derive(Default)]
struct OpenedFiles(Mutex<Vec<String>>);

/// Arguments correspondant à des fichiers pris en charge.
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
    fenetres::prevenir(app, "open-files");
    if let Some(window) = fenetres::courante(app) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn take_opened_files(opened: tauri::State<OpenedFiles>) -> Vec<String> {
    std::mem::take(&mut *opened.0.lock().unwrap())
}

/// Démarre l'application (appelé par `main.rs`) : plugins, états partagés et
/// commandes.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let at_launch = openable_files(std::env::args().skip(1));
    let builder = tauri::Builder::default();
    // Instance unique : un fichier ouvert depuis le système est transmis à
    // l'instance en cours.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        deliver(app, openable_files(args.into_iter().skip(1)));
        if let Some(window) = fenetres::courante(app) {
            let _ = window.set_focus();
        }
    }));
    // Restaure la taille et la position de la fenêtre, sans le plein écran.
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
            fenetres::rouvrir(_app.handle());
            Ok(())
        })
        .on_menu_event(|app, event| {
            match event.id().0.as_str() {
                "quitter" => {
                    if !fenetres::quitter(app) {
                        app.exit(0);
                    }
                }
                "coller_texte" => fenetres::prevenir(app, "menu-paste-plain"),
                "reglages" => fenetres::prevenir(app, "menu-settings"),
                "a_propos" => fenetres::prevenir(app, "menu-about"),
                "fermer" => fenetres::prevenir(app, "menu-close-document"),
                "fermer_fenetre" => {
                    // Passe par `CloseRequested`, pour enregistrer avant.
                    if let Some(window) = fenetres::courante(app) {
                        let _ = window.close();
                    }
                }
                _ => {}
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if fenetres::fermer(window.app_handle(), window.label()) {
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
            fenetres::close_now,
            fenetres::ouvrir_a_cote,
            fenetres::ouvert_ailleurs,
            fenetres::autres_fenetres,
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
        .expect("erreur au lancement de Typing Machine")
        // Événements de l'application, dont l'ouverture d'un fichier depuis le
        // Finder (`RunEvent::Opened`).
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
