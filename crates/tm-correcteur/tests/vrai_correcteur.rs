//! Test complet : télécharge l'extension Grammalecte, l'installe et écrit
//! `correcteur.js`, exécuté ensuite avec Node. Lancé par
//! .github/workflows/correcteur.yml, hors des tests habituels.

use std::sync::atomic::AtomicBool;

use tm_correcteur::{code_du_correcteur, installer, Dossier};

#[test]
#[ignore = "télécharge Grammalecte (7 Mo) : lancé par la CI du correcteur"]
fn installe_le_vrai_correcteur() {
    let racine = std::env::var("TM_CORRECTEUR_DOSSIER")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("tm-correcteur-essai"));
    let dossier = Dossier(racine.join("correcteur"));
    let annule = AtomicBool::new(false);
    installer(&dossier, &annule, |p| eprintln!("{} {}/{}", p.etape, p.fait, p.total)).unwrap();
    assert!(dossier.installe());
    let code = code_du_correcteur(&dossier).unwrap();
    assert!(code.contains("gc_engine"));
    std::fs::write(racine.join("correcteur.js"), code).unwrap();
}
