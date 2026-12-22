//! Lire le presse-papiers pour Édition > Coller : une page web n'a pas le
//! droit de le faire toute seule depuis un menu (⌘V, lui, passe par le
//! système). Rien n'est lu sans que l'utilisateur ait demandé à coller.

use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct PressePapiers {
    texte: Option<String>,
    html: Option<String>,
}

/// Le texte copié, avec sa mise en forme (HTML) s'il en a une. `async` : à
/// côté de la fenêtre, qui doit pouvoir répondre si le texte vient d'elle.
#[tauri::command(async)]
pub fn presse_papiers() -> Result<PressePapiers, String> {
    let mut p = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    Ok(PressePapiers {
        html: p.get().html().ok().filter(|h| !h.trim().is_empty()),
        texte: p.get_text().ok().filter(|t| !t.is_empty()),
    })
}

/// L'image copiée : largeur et hauteur (4 octets chacune, petit-boutiste),
/// puis les points en rouge, vert, bleu, transparence. Vide s'il n'y en a pas.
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
