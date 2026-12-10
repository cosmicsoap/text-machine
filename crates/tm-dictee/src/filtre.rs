//! Repérer le « charabia » : quand le micro capte un bruit, un souffle ou
//! la fin d'un mot coupé, le modèle (qui connaît 25 langues) invente parfois
//! une petite phrase, souvent en anglais (« Well, I'm going. »). On ne
//! l'écrit pas.
//!
//! Règle : une phrase courte (8 mots au plus) sans aucun petit mot français
//! courant, mais avec des mots anglais courants, est écartée. Une phrase
//! anglaise longue, dictée exprès, passe toujours.

const FRANCAIS: &[&str] = &[
    "le", "la", "les", "de", "des", "du", "un", "une", "et", "est", "que", "qui", "quoi", "pour", "pas", "ne",
    "je", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "ce", "cette", "ces", "en", "dans", "sur",
    "au", "aux", "avec", "mais", "ou", "où", "donc", "à", "a", "y", "se", "sa", "son", "ses", "mon", "ma",
    "mes", "ton", "ta", "tes", "leur", "leurs", "plus", "très", "bien", "oui", "non", "par", "comme", "tout",
    "puis", "alors", "être", "avoir", "fait", "faire", "si", "sans", "sous", "chez", "vers", "merci", "bonjour",
    "ça", "là", "ici", "aussi", "encore", "après", "avant", "quand", "lui", "eux", "moi", "toi",
];

const ANGLAIS: &[&str] = &[
    "the", "and", "i", "i'm", "you", "is", "it", "it's", "to", "of", "well", "what", "that", "this", "go",
    "going", "yeah", "okay", "ok", "oh", "so", "my", "me", "we", "are", "was", "be", "have", "do", "don't",
    "know", "thank", "thanks", "boy", "just", "right", "yes", "no", "hello", "bye", "he", "she", "they",
];

/// Élisions françaises : « c'est », « j'ai », « l'eau », « qu'il »…
const ELISIONS: &[&str] = &["c", "j", "l", "d", "qu", "n", "s", "m", "t", "jusqu", "lorsqu", "puisqu"];

pub fn parasite(texte: &str) -> bool {
    let mots: Vec<String> = texte
        .split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '’'))
        .filter(|m| !m.is_empty())
        .map(|m| m.to_lowercase().replace('’', "'"))
        .collect();
    if mots.is_empty() || mots.len() > 8 {
        return false;
    }
    let francais = mots.iter().any(|m| {
        FRANCAIS.contains(&m.as_str()) || m.split_once('\'').is_some_and(|(avant, _)| ELISIONS.contains(&avant))
    });
    let anglais = mots.iter().any(|m| ANGLAIS.contains(&m.as_str()));
    !francais && anglais
}

#[cfg(test)]
mod tests {
    use super::parasite;

    #[test]
    fn charabia_anglais_ecarte() {
        assert!(parasite("Anter. Well, I'm D boy to go."));
        assert!(parasite("Thank you."));
        assert!(parasite("Oh, yeah."));
    }

    #[test]
    fn francais_garde() {
        assert!(!parasite("Installe la dictée."));
        assert!(!parasite("C'est parti."));
        assert!(!parasite("Bonjour."));
        assert!(!parasite("Kervadec."));
        assert!(!parasite("Anter."));
        // Une vraie phrase anglaise, longue, passe.
        assert!(!parasite("I think that this is the best way to go home tonight, my friend."));
    }
}
