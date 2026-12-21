//! Images du document. Dans l'éditeur, une image est gardée dans le texte
//! même, sous forme d'adresse `data:` (`data:image/png;base64,iVBOR…`).
//! Chaque format (Word, ODT, PDF, EPUB, Markdown) a besoin de son contenu :
//! c'est ici qu'on le décode, une seule fois pour tous.

use base64::Engine;

/// `data:image/png;base64,…` → (type en minuscules, contenu). Accepte aussi
/// le texte simple encodé pour une adresse (`data:image/svg+xml,%3Csvg…`).
/// `None` pour une image d'Internet ou une adresse abîmée.
pub fn decode_data_url(src: &str) -> Option<(String, Vec<u8>)> {
    let (meta, data) = src.strip_prefix("data:")?.split_once(',')?;
    let mime = meta.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let bytes = if meta.ends_with(";base64") {
        base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?
    } else {
        crate::links::percent_decode(data).into_bytes()
    };
    Some((mime, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_les_adresses_data() {
        let (mime, bytes) = decode_data_url("data:image/PNG;base64,iVBORw0KGgo=").unwrap();
        assert_eq!(mime, "image/png");
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
        let (mime, bytes) = decode_data_url("data:image/svg+xml,%3Csvg%2F%3E").unwrap();
        assert_eq!(mime, "image/svg+xml");
        assert_eq!(bytes, b"<svg/>");
        assert!(decode_data_url("https://exemple.fr/a.png").is_none());
        assert!(decode_data_url("data:image/png;base64,%%%").is_none());
    }
}
