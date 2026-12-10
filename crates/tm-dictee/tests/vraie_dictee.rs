//! Essai complet avec le vrai module : téléchargement (près de 500 Mo),
//! chargement du moteur et transcription d'un enregistrement en français.
//!
//! Trop long pour chaque vérification : il ne tourne que si la variable
//! TM_DICTEE_DOSSIER donne un dossier où installer le module (voir
//! .github/workflows/dictee.yml).

use std::sync::atomic::AtomicBool;

use tm_dictee::{installation, moteur, Dossier, Moteur, Remplacement, Vocabulaire};

#[test]
fn installer_puis_dicter() {
    let Some(dossier) = std::env::var_os("TM_DICTEE_DOSSIER") else {
        eprintln!("TM_DICTEE_DOSSIER absent : essai ignoré");
        return;
    };
    let dossier = Dossier(dossier.into());
    if !dossier.installe() {
        let mut derniere = String::new();
        installation::installer(&dossier, &AtomicBool::new(false), |p| {
            if p.etape != derniere {
                eprintln!("{} ({} / {})", p.etape, p.fait, p.total);
                derniere = p.etape;
            }
        })
        .expect("installation");
    }
    assert!(dossier.installe());
    eprintln!("taille installée : {} Mo", dossier.taille() / 1_000_000);

    let voix = moteur::lire_wav(&dossier.essai()).expect("wav");
    eprintln!("essai : {:.1} s", voix.len() as f32 / 16_000.0);

    // 1. Sans vocabulaire (recherche simple).
    let m = Moteur::charger(&dossier, &Vocabulaire::default()).expect("moteur");
    eprintln!("sherpa-onnx {}", m.version());
    let texte = m.transcrire(&voix);
    eprintln!("texte : {texte}");
    assert!(texte.split_whitespace().count() >= 5, "{texte}");

    // 2. Le détecteur de voix découpe l'enregistrement, entouré de silence.
    let mut d = m.detecteur(&dossier).expect("détecteur");
    let mut son = vec![0.0f32; 16_000];
    son.extend_from_slice(&voix);
    son.extend(vec![0.0f32; 16_000]);
    let mut phrases = Vec::new();
    for morceau in son.chunks(1_600) {
        phrases.extend(d.ecouter(morceau));
    }
    phrases.extend(d.terminer());
    assert!(!phrases.is_empty());
    let morceaux: Vec<String> = phrases.iter().map(|p| m.transcrire(p)).collect();
    eprintln!("par phrases : {morceaux:?}");
    // Du silence seul ne donne rien.
    assert!(d.ecouter(&vec![0.0; 48_000]).is_empty() && d.terminer().is_empty());
    // Un clic bref non plus.
    let mut clic = vec![0.0f32; 16_000];
    clic.extend((0..1_600).map(|i| if i % 2 == 0 { 0.5 } else { -0.5 }));
    clic.extend(vec![0.0f32; 32_000]);
    let mut bruit = d.ecouter(&clic);
    bruit.extend(d.terminer());
    let textes: Vec<String> = bruit.iter().map(|p| m.transcrire(p)).filter(|t| !t.is_empty()).collect();
    eprintln!("clic : {textes:?}");
    assert!(textes.is_empty(), "{textes:?}");

    // 2 bis. Comme le micro : 48 kHz, ramené à 16 kHz par le moteur.
    let micro = tm_dictee::son::Reechantillonneur::new(16_000 / 3).convertir(&voix); // ×3
    let mut conv = m.convertisseur(48_000);
    let retour: Vec<f32> = micro.chunks(4_800).flat_map(|c| conv.convertir(c)).collect();
    eprintln!("48 kHz : {} → {} échantillons", micro.len(), retour.len());
    let texte48 = m.transcrire(&retour);
    eprintln!("texte (48 kHz) : {texte48}");
    assert!(texte48.split_whitespace().count() >= 5, "{texte48}");
    drop(d);
    drop(m);

    // 3. Avec mots favoris et remplacements (recherche élargie).
    let premier = texte.split_whitespace().find(|w| w.chars().all(char::is_alphabetic) && w.len() > 3).unwrap().to_string();
    let vocabulaire = Vocabulaire {
        commandes: true,
        mots: vec!["Kervadec".into(), "Text Machine".into()],
        remplacements: vec![Remplacement { de: premier.clone(), vers: "REMPLACÉ".into() }],
    };
    let m = Moteur::charger(&dossier, &vocabulaire).expect("moteur avec vocabulaire");
    let texte2 = m.transcrire(&voix);
    eprintln!("avec vocabulaire : {texte2}");
    assert!(texte2.contains("REMPLACÉ"), "{texte2}");
}
