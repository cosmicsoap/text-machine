//! Liens à l'intérieur d'un document : vers un onglet ou un titre.
//!
//! Un tel lien s'écrit `#nom-du-titre` (comme dans Markdown et sur GitHub),
//! d'après le texte du titre ou de l'onglet visé. Pour retrouver la cible,
//! on compare des « clés » : le texte en minuscules, sans accents ni
//! ponctuation (« L'arrivée à Paris » → `larriveeaparis`). Ainsi
//! `#larrivée-à-paris`, `#l-arrivee-a-paris` et le signet Word
//! `tm_larriveeaparis` mènent tous au même titre.
//!
//! Le même calcul existe côté éditeur (`app/src/links.ts`) : les deux
//! doivent rester d'accord.

/// Préfixe des signets Word écrits par Text Machine.
pub const BOOKMARK_PREFIX: &str = "tm_";
/// Word n'accepte pas de nom de signet plus long.
const BOOKMARK_MAX: usize = 40;

/// Le texte en minuscules, sans accents (é → e, œ → oe…).
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let s = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' | 'đ' => "d",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' => "s",
            'ţ' | 'ť' | 'ŧ' => "t",
            'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            'œ' => "oe",
            'æ' => "ae",
            'ß' => "ss",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(s);
    }
    out
}

/// La clé d'un titre ou d'un lien : lettres et chiffres seulement, sans
/// accents. Les textes sans aucune lettre latine gardent leurs lettres.
pub fn anchor_key(text: &str) -> String {
    let folded = fold(text);
    let ascii: String = folded
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if !ascii.is_empty() {
        return ascii;
    }
    folded.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Décode les `%20`, `%C3%A9`… d'une adresse (laissée telle quelle si ce
/// n'est pas de l'UTF-8 valide).
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Le lien `href` (`#…`) mène-t-il au titre ou à l'onglet `title` ?
pub fn anchor_matches(href: &str, title: &str) -> bool {
    let Some(anchor) = href.strip_prefix('#') else {
        return false;
    };
    let anchor = percent_decode(anchor);
    let target = anchor_key(title);
    if let Some(name) = anchor.strip_prefix(BOOKMARK_PREFIX) {
        let key = anchor_key(name);
        // Signet coupé à 40 caractères : le début suffit.
        if anchor.chars().count() >= BOOKMARK_MAX && !key.is_empty() {
            return target.starts_with(&key);
        }
        if key == target {
            return true;
        }
    }
    let key = anchor_key(&anchor);
    !key.is_empty() && key == target
}

/// Nom du signet Word d'un titre (`tm_` + sa clé, 40 caractères au plus).
pub fn bookmark_name(title: &str) -> String {
    let key: String = anchor_key(title)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let mut name = format!("{BOOKMARK_PREFIX}{key}");
    if name.len() > BOOKMARK_MAX {
        name.truncate(BOOKMARK_MAX);
    }
    name
}

/// Le signet Word visé par un lien `#…`.
pub fn bookmark_of_href(href: &str) -> Option<String> {
    let anchor = percent_decode(href.strip_prefix('#')?);
    if anchor.starts_with(BOOKMARK_PREFIX) {
        return Some(anchor);
    }
    Some(bookmark_name(&anchor))
}

/// Couleur du texte sur une étiquette de fond `bg` (`#rrggbb`) : foncé sur
/// les couleurs claires, blanc sur les couleurs foncées.
pub fn chip_ink(bg: &str) -> &'static str {
    let hex = bg.trim().trim_start_matches('#');
    let channel = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .map(|v| v as f64 / 255.0)
    };
    match (hex.len(), channel(0), channel(2), channel(4)) {
        (6, Some(r), Some(g), Some(b)) if 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.55 => "#ffffff",
        _ => "#202124",
    }
}

/// Une couleur d'étiquette acceptable (`#rrggbb`), sinon `None`.
pub fn chip_color(value: Option<&str>) -> Option<String> {
    let v = value?.trim();
    let hex = v.strip_prefix('#')?;
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| v.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cles_sans_accents_ni_ponctuation() {
        assert_eq!(anchor_key("L'arrivée à Paris !"), "larriveeaparis");
        assert_eq!(anchor_key("Œuvre"), "oeuvre");
        assert_eq!(
            anchor_key("Ὀδύσσεια"),
            "ὀδύσσεια"
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        );
    }

    #[test]
    fn liens_vers_un_titre() {
        assert!(anchor_matches("#larrivée-à-paris", "L'arrivée à Paris"));
        assert!(anchor_matches("#l-arrivee-a-paris", "L'arrivée à Paris"));
        assert!(anchor_matches("#tm_larriveeaparis", "L'arrivée à Paris"));
        assert!(anchor_matches("#chapitre%201", "Chapitre 1"));
        assert!(!anchor_matches("#chapitre-2", "Chapitre 1"));
        assert!(!anchor_matches("#", "Chapitre 1"));
        assert!(!anchor_matches("https://exemple.fr", "Chapitre 1"));
    }

    #[test]
    fn signets_word() {
        assert_eq!(
            bookmark_name("Chapitre 1 : le départ"),
            "tm_chapitre1ledepart"
        );
        let long = "Un titre vraiment très très long qui dépasse quarante caractères";
        let name = bookmark_name(long);
        assert_eq!(name.len(), 40);
        assert!(anchor_matches(&format!("#{name}"), long));
        assert_eq!(
            bookmark_of_href("#chapitre-1").as_deref(),
            Some("tm_chapitre1")
        );
        assert_eq!(bookmark_of_href("#tm_abc").as_deref(), Some("tm_abc"));
    }

    #[test]
    fn encre_des_etiquettes() {
        assert_eq!(chip_ink("#fff475"), "#202124");
        assert_eq!(chip_ink("#1a73e8"), "#ffffff");
        assert_eq!(chip_color(Some("#AECBFA")).as_deref(), Some("#aecbfa"));
        assert_eq!(chip_color(Some("red")), None);
    }

    #[test]
    fn decodage() {
        assert_eq!(percent_decode("mes%20notes%C3%A9"), "mes notesé");
        assert_eq!(percent_decode("100%"), "100%");
    }
}
