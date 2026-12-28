//! Lecture du presse-papiers pour Édition > Coller : la page web n'y a pas
//! accès depuis un menu (⌘V passe par le système).

use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct PressePapiers {
    texte: Option<String>,
    html: Option<String>,
}

/// Texte copié, avec sa version HTML si elle existe. `async` : s'exécute hors
/// du thread de l'interface, qui doit pouvoir répondre si le texte vient
/// d'elle.
#[tauri::command(async)]
pub fn presse_papiers() -> Result<PressePapiers, String> {
    let mut p = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    Ok(PressePapiers {
        html: p.get().html().ok().filter(|h| !h.trim().is_empty()),
        texte: p.get_text().ok().filter(|t| !t.is_empty()),
    })
}

/// Image copiée : largeur et hauteur (`u32` petit-boutiste), puis pixels RGBA.
/// Vide sans image.
#[tauri::command(async)]
pub fn presse_papiers_image() -> tauri::ipc::Response {
    let image = arboard::Clipboard::new().and_then(|mut p| p.get_image());
    let mut octets = Vec::new();
    if let Ok(image) = image {
        octets.extend((image.width as u32).to_le_bytes());
        octets.extend((image.height as u32).to_le_bytes());
        octets.extend_from_slice(&image.bytes);
    }
    tauri::ipc::Response::new(octets)
}
