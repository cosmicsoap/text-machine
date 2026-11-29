//! Exporte un fichier de test en PDF (et écrit sa source Typst à côté) :
//! `cargo run -p tm-export-pdf --example demo -- entree.json sortie.pdf`.
use tm_model::{PageSetup, StyleSheet, Tab};

#[derive(serde::Deserialize)]
struct File {
    tabs: Vec<Tab>,
    #[serde(default)]
    page: PageSetup,
    #[serde(default)]
    styles: StyleSheet,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let file: File = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let out = std::path::Path::new(&args[2]);
    let src = tm_export_pdf::source::build(&file.tabs, &file.page, &file.styles, "Démo");
    std::fs::write(out.with_extension("typ"), &src.main).unwrap();
    let t = std::time::Instant::now();
    let fonts = tm_export_pdf::Fonts::system();
    let t_fonts = t.elapsed();
    let pdf = tm_export_pdf::export(&file.tabs, &file.page, &file.styles, "Démo", &fonts, None)
        .unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(out, pdf).unwrap();
    eprintln!("polices : {t_fonts:?}, total : {:?}", t.elapsed());
}
