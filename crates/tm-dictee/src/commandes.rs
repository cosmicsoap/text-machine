//! Commandes vocales : des mots dits pendant la dictée qui deviennent de la
//! mise en page ou de la ponctuation (« à la ligne », « virgule »…).
//!
//! Le modèle écrit ces mots comme du texte ordinaire, souvent avec sa propre
//! ponctuation autour (« Bonjour. À la ligne. Comment vas-tu ? »). On les
//! repère après coup et on les remplace, en rangeant cette ponctuation :
//! - avant un signe dit à voix haute, le point ou la virgule ajoutés par le
//!   modèle disparaissent (« Bonjour. Virgule. » → « Bonjour, ») ;
//! - après une virgule, un deux-points ou des guillemets dits à voix haute,
//!   la majuscule ajoutée par le modèle est retirée ;
//! - après un point, un retour à la ligne… le mot suivant prend une majuscule.
//!
//! Les espaces suivent l'usage français : espace insécable avant ; : ! ? »
//! et après «.
//!
//! On ne reconnaît pas « point » tout seul (trop courant : « point de vue ») :
//! on dit « point final », ou « point à la ligne ».

/// Espace insécable.
const INSECABLE: &str = "\u{a0}";

/// Ce que donne chaque commande : un ou deux signes. « \n » est un nouveau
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

/// La liste affichée dans les réglages : (ce qu'on dit, ce que ça fait).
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

/// Ponctuation que le modèle colle aux mots.
fn est_ponctuation(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '…' | '«' | '»' | '"' | '“' | '”' | '(' | ')')
}

/// Forme d'un mot pour la comparaison : sans ponctuation autour, en
/// minuscules, sans accents, apostrophe droite.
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
    // Que faire de la majuscule du mot suivant : Some(true) en mettre une,
    // Some(false) retirer celle du modèle.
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
            // La ponctuation du modèle juste avant un signe dit à voix haute.
            if ponctuation {
                if let Some(Piece::Mot(m)) = pieces.last_mut() {
                    let net = m.trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '…')).to_string();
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
    // « ONU », « TV » : les sigles restent tels quels.
    if !oui && reste.chars().any(char::is_uppercase) {
        return mot.to_string();
    }
    let p: String = if oui { premiere.to_uppercase().collect() } else { premiere.to_lowercase().collect() };
    p + &reste
}

/// Espace avant et après chaque signe.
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
    // Ce que la pièce précédente demande après elle (None : début).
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
                    // En début de texte, seule l'espace insécable compte
                    // (elle colle le signe au texte déjà écrit).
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
