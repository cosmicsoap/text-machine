//! Mise du son au format du moteur : 16 000 échantillons par seconde.
//!
//! Les micros enregistrent souvent à 44 100 ou 48 000 échantillons par
//! seconde. Pour descendre à 16 000, chaque échantillon de sortie est la
//! moyenne des échantillons d'entrée qu'il remplace (une moyenne plutôt
//! qu'un simple tri, pour ne pas créer de sifflements parasites).

use crate::moteur::FREQUENCE;

/// Convertisseur « au fil de l'eau » : le son du micro arrive par petits
/// morceaux, la conversion continue d'un morceau à l'autre.
pub struct Reechantillonneur {
    /// Échantillons d'entrée par échantillon de sortie.
    pas: f64,
    /// Position (en échantillons d'entrée) du prochain échantillon de sortie.
    seuil: f64,
    position: f64,
    somme: f32,
    nombre: u32,
    precedent: f32,
}

impl Reechantillonneur {
    pub fn new(frequence_entree: u32) -> Self {
        let pas = frequence_entree.max(1) as f64 / FREQUENCE as f64;
        Reechantillonneur { pas, seuil: pas, position: 0.0, somme: 0.0, nombre: 0, precedent: 0.0 }
    }

    pub fn convertir(&mut self, entree: &[f32]) -> Vec<f32> {
        let mut sortie = Vec::with_capacity((entree.len() as f64 / self.pas) as usize + 2);
        for &x in entree {
            if self.pas >= 1.0 {
                // Moins d'échantillons en sortie : moyenne de chaque groupe.
                self.somme += x;
                self.nombre += 1;
                self.position += 1.0;
                if self.position >= self.seuil {
                    sortie.push(self.somme / self.nombre as f32);
                    self.somme = 0.0;
                    self.nombre = 0;
                    self.seuil += self.pas;
                }
            } else {
                // Plus d'échantillons en sortie : on trace des droites entre
                // deux échantillons d'entrée.
                while self.seuil - self.pas < self.position + 1.0 {
                    let t = (self.seuil - self.pas - self.position) as f32;
                    sortie.push(self.precedent + (x - self.precedent) * t);
                    self.seuil += self.pas;
                }
                self.position += 1.0;
                self.precedent = x;
            }
        }
        sortie
    }
}

/// Convertit un enregistrement entier.
pub fn reechantillonner(entree: &[f32], frequence: u32) -> Vec<f32> {
    if frequence == FREQUENCE as u32 {
        return entree.to_vec();
    }
    Reechantillonneur::new(frequence).convertir(entree)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_48000_a_16000() {
        let entree: Vec<f32> = (0..48_000).map(|i| (i % 3) as f32).collect();
        let mut r = Reechantillonneur::new(48_000);
        // Par petits morceaux, comme le micro.
        let sortie: Vec<f32> = entree.chunks(441).flat_map(|c| r.convertir(c)).collect();
        assert_eq!(sortie.len(), 16_000);
        assert!(sortie.iter().all(|&x| (x - 1.0).abs() < 1e-6));
    }

    #[test]
    fn de_44100_et_8000() {
        assert_eq!(reechantillonner(&vec![0.5; 44_100], 44_100).len(), 16_000);
        let s = reechantillonner(&vec![0.25; 8_000], 8_000);
        assert!((s.len() as i32 - 16_000).abs() <= 2, "{}", s.len());
    }
}
