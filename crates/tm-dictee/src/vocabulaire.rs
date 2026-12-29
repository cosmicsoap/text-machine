//! Vocabulaire personnel de la dictée.
//!
//! - **Mots à reconnaître** : transmis au moteur comme mots favoris (hotwords),
//!   privilégiés en cas d'ambiguïté.
//! - **Remplacements** : appliqués au texte transcrit
//!   (« kervadek » → « Kervadec »).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vocabulaire {
    /// Commandes vocales (« à la ligne », « virgule »…), activées par défaut.
    #[serde(default = "oui")]
    pub commandes: bool,
    /// Un mot ou une expression par élément.
    #[serde(default)]
    pub mots: Vec<String>,
    /// Paires (texte reconnu, texte voulu).
    #[serde(default)]
    pub remplacements: Vec<Remplacement>,
}

fn oui() -> bool {
    true
}

impl Default for Vocabulaire {
    fn default() -> Self {
        Vocabulaire { commandes: true, mots: Vec::new(), remplacements: Vec::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Remplacement {
    pub de: String,
    pub vers: String,
}

/// Fichier de mots favoris du moteur : une ligne par mot, découpé en jetons de
/// `tokens.txt` (« ▁Th », « as », « ys »).
///
/// sherpa-onnx accepte une ligne déjà découpée si elle commence par « ▁ » et
/// que chaque jeton existe. Découpage glouton, par le plus long jeton connu ;
/// un mot impossible à découper est ignoré.
pub fn mots_favoris(mots: &[String], tokens: &str) -> String {
    let connus: std::collections::HashSet<&str> =
        tokens.lines().filter_map(|l| l.rsplit_once(' ').map(|(t, _)| t)).collect();
    let plus_long = connus.iter().map(|t| t.chars().count()).max().unwrap_or(1);
    let mut lignes = Vec::new();
    'mots: for expression in mots {
        let mut morceaux = Vec::new();
        for mot in expression.split_whitespace() {
            let lettres: Vec<char> = format!("▁{mot}").chars().collect();
            let mut i = 0;
            while i < lettres.len() {
                let fin = (i + plus_long).min(lettres.len());
                let trouve = (i + 1..=fin).rev().find_map(|j| {
                    let m: String = lettres[i..j].iter().collect();
                    connus.contains(m.as_str()).then_some((j, m))
                });
                match trouve {
                    Some((j, m)) => {
                        morceaux.push(m);
                        i = j;
                    }
                    None => continue 'mots,
                }
            }
        }
        if !morceaux.is_empty() {
            lignes.push(morceaux.join(" "));
        }
    }
    lignes.join("\n")
}

/// Applique les remplacements : mots entiers, sans tenir compte de la casse.
pub fn remplacer(texte: &str, remplacements: &[Remplacement]) -> String {
    let mut texte = texte.to_string();
    for r in remplacements {
        let de: Vec<char> = r.de.trim().chars().flat_map(char::to_lowercase).collect();
        if de.is_empty() {
            continue;
        }
        let lettres: Vec<char> = texte.chars().collect();
        let bas: Vec<char> = lettres.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
        let mut sortie = String::new();
        let mut i = 0;
        while i < lettres.len() {
            let colle = i + de.len() <= bas.len()
                && bas[i..i + de.len()] == de[..]
                && (i == 0 || !lettres[i - 1].is_alphanumeric())
                && lettres.get(i + de.len()).is_none_or(|c| !c.is_alphanumeric());
            if colle {
                sortie.push_str(&r.vers);
                i += de.len();
            } else {
                sortie.push(lettres[i]);
                i += 1;
            }
        }
        texte = sortie;
    }
    texte
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoupe_en_jetons_du_modele() {
        let tokens = "<unk> 0\n▁Ker 1\nva 2\ndec 3\n▁T 4\nh 5\n▁la 6\n▁ville 7\n";
        let mots = vec!["Kervadec".to_string(), "la ville".into(), "Zorg".into()];
        assert_eq!(mots_favoris(&mots, tokens), "▁Ker va dec\n▁la ▁ville");
    }

    #[test]
    fn remplace_les_mots_entiers() {
        let r = vec![Remplacement { de: "kervadek".into(), vers: "Kervadec".into() }];
        assert_eq!(remplacer("Kervadek et kervadeks, puis kervadek.", &r), "Kervadec et kervadeks, puis Kervadec.");
        let r = vec![Remplacement { de: "à la ligne".into(), vers: "\n".into() }];
        assert_eq!(remplacer("Fin à la ligne Début", &r), "Fin \n Début");
    }
}
