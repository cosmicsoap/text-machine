//! Commandes vocales : mots dictés convertis en ponctuation ou en mise en page
//! (« à la ligne », « virgule »…).
//!
//! Le modèle les transcrit comme du texte, entouré de sa propre ponctuation
//! (« Bonjour. À la ligne. Comment vas-tu ? »). Elles sont remplacées après la
//! transcription :
//! - la ponctuation du modèle avant un signe dicté est retirée (« Bonjour.
//!   Virgule. » → « Bonjour, ») ;
//! - la majuscule est retirée après une virgule, un deux-points ou des
//!   guillemets dictés ;
//! - la majuscule est ajoutée après un point, un retour à la ligne…
//!
//! Espace insécable avant ; : ! ? » et après «.
//!
//! « point » seul n'est pas reconnu, car trop courant (« point de vue ») :
//! utiliser « point final » ou « point à la ligne ».

/// Espace insécable.
const INSECABLE: &str = "\u{a0}";

/// Résultat de chaque commande : un ou deux signes. « \n » : nouveau
/// paragraphe.
const COMMANDES: &[(&str, &[&str])] = &[
    ("point à la ligne", &[".", "\n"]),
    ("retour à la ligne", &["\n"]),
    ("à la ligne", &["\n"]),
    ("nouvelle ligne", &["\n"]),
    ("nouveau paragraphe", &["\n"]),
    ("point final", &["."]),
    ("point d'interrogation", &["?"]),
    ("point d'exclamation", &["!"]),
    ("points de suspension", &["…"]),
    ("point-virgule", &[";"]),
    ("point virgule", &[";"]),
    ("virgule", &[","]),
    ("deux-points", &[":"]),
    ("deux points", &[":"]),
    ("ouvrez les guillemets", &["«"]),
    ("ouvrir les guillemets", &["«"]),
    ("ouvrez guillemets", &["«"]),
    ("fermez les guillemets", &["»"]),
    ("fermer les guillemets", &["»"]),
    ("fermez guillemets", &["»"]),
    ("ouvrez la parenthèse", &["("]),
    ("ouvrir la parenthèse", &["("]),
    ("fermez la parenthèse", &[")"]),
    ("fermer la parenthèse", &[")"]),
];

/// Liste affichée dans les réglages : (commande, effet).
pub fn liste() -> Vec<(String, String)> {
    COMMANDES
        .iter()
        .filter(|(dit, _)| !matches!(*dit, "point virgule" | "deux points" | "ouvrez guillemets" | "fermez guillemets" | "ouvrir les guillemets" | "fermer les guillemets" | "ouvrir la parenthèse" | "fermer la parenthèse" | "nouvelle ligne"))
        .map(|(dit, signes)| {
            let effet = signes
                .iter()
                .map(|s| if *s == "\n" { "nouveau paragraphe".to_string() } else { format!("« {s} »") })
                .collect::<Vec<_>>()
                .join(" puis ");
            (dit.to_string(), effet)
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Mot(String),
    Signe(&'static str),
}

/// Ponctuation accolée aux mots par le modèle.
fn est_ponctuation(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '…' | '«' | '»' | '"' | '“' | '”' | '(' | ')')
}

/// Normalise un mot pour la comparaison : sans ponctuation, minuscules, sans
/// accents, apostrophe droite.
fn forme(mot: &str) -> String {
    mot.trim_matches(est_ponctuation)
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' => 'o',
            'ù' | 'û' => 'u',
            '’' => '\'',
            c => c,
        })
        .collect()
}

/// Remplace les commandes vocales dans le texte reconnu.
pub fn appliquer(texte: &str) -> String {
    let mots: Vec<&str> = texte.split_whitespace().collect();
    let commandes: Vec<(Vec<String>, &[&str])> =
        COMMANDES.iter().map(|(dit, signes)| (dit.split(' ').map(forme).collect(), *signes)).collect();
    let formes: Vec<String> = mots.iter().map(|m| forme(m)).collect();

    let mut pieces: Vec<Piece> = Vec::new();
    // Casse du mot suivant : Some(true) ajoute une majuscule, Some(false)
    // retire celle du modèle.
    let mut majuscule: Option<bool> = None;
    let mut i = 0;
    while i < mots.len() {
        let trouve = commandes.iter().find(|(c, _)| {
            i + c.len() <= mots.len() && c.iter().zip(&formes[i..]).all(|(a, b)| a == b)
        });
        // « la virgule », « une virgule » : le mot, pas la commande.
        let apres_article = i > 0 && matches!(formes[i - 1].as_str(), "la" | "une" | "cette" | "les" | "des" | "de" | "du" | "le" | "un" | "ce");
        let trouve = trouve.filter(|(c, _)| !(c.len() == 1 && apres_article));
        if let Some((c, signes)) = trouve {
            // (pas avant » ou ) : « Viens. » garde son point)
            let ponctuation = !matches!(signes.first(), Some(&"\n") | Some(&"»") | Some(&")"));
            // Retire la ponctuation du modèle avant un signe dicté.
            if ponctuation {
                if let Some(Piece::Mot(m)) = pieces.last_mut() {
                    let net = m.trim_end_matches(['.', ',', ';', ':', '!', '?', '…']).to_string();
                    if !net.is_empty() {
                        *m = net;
                    }
                }
            }
            for s in signes.iter() {
                pieces.push(Piece::Signe(s));
            }
            let dernier = mots[i + c.len() - 1];
            let fin_de_phrase = matches!(signes.last(), Some(&".") | Some(&"?") | Some(&"!") | Some(&"…") | Some(&"\n"));
            majuscule = if fin_de_phrase || signes.last() == Some(&"«") {
                Some(true)
            } else if dernier.ends_with(['.', '!', '?']) {
                Some(false)
            } else {
                None
            };
            i += c.len();
            continue;
        }
        let mut mot = mots[i].to_string();
        match majuscule.take() {
            Some(true) => mot = avec_majuscule(&mot, true),
            Some(false) => mot = avec_majuscule(&mot, false),
            None => {}
        }
        pieces.push(Piece::Mot(mot));
        i += 1;
    }
    assembler(&pieces)
}

fn avec_majuscule(mot: &str, oui: bool) -> String {
    let mut lettres = mot.chars();
    let Some(premiere) = lettres.next() else { return String::new() };
    let reste: String = lettres.collect();
    // Les sigles (« ONU », « TV ») sont inchangés.
    if !oui && reste.chars().any(char::is_uppercase) {
        return mot.to_string();
    }
    let p: String = if oui { premiere.to_uppercase().collect() } else { premiere.to_lowercase().collect() };
    p + &reste
}

/// Espaces avant et après chaque signe.
fn espaces(signe: &str) -> (&'static str, &'static str) {
    match signe {
        "," | "." | "…" | ")" => ("", " "),
        ";" | ":" | "!" | "?" | "»" => (INSECABLE, " "),
        "«" => (" ", INSECABLE),
        "(" => (" ", ""),
        _ => ("", ""), // nouveau paragraphe
    }
}

fn assembler(pieces: &[Piece]) -> String {
    let mut texte = String::new();
    // Espace requise après l'élément précédent (None : début).
    let mut apres: Option<&str> = None;
    for piece in pieces {
        match piece {
            Piece::Mot(m) => {
                texte.push_str(apres.unwrap_or(""));
                texte.push_str(m);
                apres = Some(" ");
            }
            Piece::Signe(s) => {
                let (avant, ensuite) = espaces(s);
                let sep = match apres {
                    // En début de texte, seule l'espace insécable est
                    // conservée : elle lie le signe au texte existant.
                    None => if avant == INSECABLE { avant } else { "" },
                    Some("") => "",
                    Some(a) if a == INSECABLE && avant == " " => a,
                    Some(_) => avant,
                };
                texte.push_str(sep);
                texte.push_str(s);
                apres = Some(ensuite);
            }
        }
    }
    texte
}

#[cfg(test)]
mod tests {
    use super::appliquer;

    #[test]
    fn retour_a_la_ligne() {
        assert_eq!(appliquer("Bonjour. À la ligne. Comment vas-tu ?"), "Bonjour.\nComment vas-tu ?");
        assert_eq!(appliquer("Bonjour à la ligne comment vas-tu"), "Bonjour\nComment vas-tu");
        assert_eq!(appliquer("Fin du chapitre. Nouveau paragraphe."), "Fin du chapitre.\n");
        assert_eq!(appliquer("Il partit point à la ligne le lendemain"), "Il partit.\nLe lendemain");
    }

    #[test]
    fn ponctuation_dite() {
        assert_eq!(appliquer("Bonjour. Virgule. Comment vas-tu point d'interrogation"), "Bonjour, comment vas-tu\u{a0}?");
        assert_eq!(appliquer("Il dit deux points ouvrez les guillemets. Viens. Fermez les guillemets."), "Il dit\u{a0}: «\u{a0}Viens.\u{a0}»");
        assert_eq!(appliquer("Virgule."), ",");
        assert_eq!(appliquer("Point d'exclamation."), "\u{a0}!");
        assert_eq!(appliquer("Il hésita points de suspension puis partit"), "Il hésita… Puis partit");
    }

    #[test]
    fn mots_ordinaires_gardes() {
        let t = "Mon point de vue sur la ligne de départ.";
        assert_eq!(appliquer(t), t);
        assert_eq!(appliquer("Oublie la virgule ici."), "Oublie la virgule ici.");
    }
}
