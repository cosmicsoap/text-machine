//! Exports complets (source Typst → PDF), avec les seules polices fournies.

use tm_export_pdf::{export, source, Fonts};
use tm_model::{Block, Document, Inline, Mark, PageSetup, StyleSheet, Tab};

#[derive(serde::Deserialize)]
struct File {
    tabs: Vec<Tab>,
    #[serde(default)]
    page: PageSetup,
    #[serde(default)]
    styles: StyleSheet,
}

fn demo() -> File {
    serde_json::from_str(include_str!("fixtures/demo.json")).unwrap()
}

fn pdf_of(tabs: &[Tab], page: &PageSetup, styles: &StyleSheet) -> Vec<u8> {
    export(tabs, page, styles, "Essai", &Fonts::bundled_only(), None)
        .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn exporte_un_document_complet() {
    let file = demo();
    let pdf = pdf_of(&file.tabs, &file.page, &file.styles);
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(pdf.len() > 10_000, "{}", pdf.len());
}

#[test]
fn chaque_onglet_commence_sur_une_page() {
    let file = demo();
    let src = source::build(&file.tabs, &file.page, &file.styles, "Essai");
    assert_eq!(src.main.matches("#pagebreak(weak: true)").count(), 3);
    // Une seule image, et la table des matières pointe vers les titres.
    assert_eq!(src.files.len(), 1);
    assert!(src.main.contains("link(<tm-h-1>)"));
}

#[test]
fn premier_numero_et_petit_format() {
    let mut file = demo();
    file.page.size = tm_model::PageSize::Pocket;
    file.page.first_page_number = 5;
    let src = source::build(&file.tabs, &file.page, &file.styles, "Essai").main;
    assert!(src.contains("#set page(width: 110mm, height: 180mm"));
    assert!(src.contains("[#(counter(page).get().first() + 4)]"));
    assert!(src.contains(">).first() + 4))]"));
    let pdf = pdf_of(&file.tabs, &file.page, &file.styles);
    if let Ok(path) = std::env::var("TM_PDF_ESSAI") {
        std::fs::write(path, &pdf).unwrap();
    }
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn le_texte_ne_peut_pas_casser_la_source() {
    let nasty = r#"#set page(width: 1pt) ] [ } { \ " <a> @b $x$ *g* _i_ `c` // /* = - + 1. ~ "#;
    let marks = vec![
        Mark::Link {
            attrs: tm_model::LinkAttrs {
                href: nasty.into(),
                chip: None,
            },
        },
        Mark::TextStyle {
            attrs: tm_model::TextStyleAttrs {
                font_family: Some(nasty.into()),
                font_size: Some(nasty.into()),
                color: Some(nasty.into()),
                background_color: Some("rgb(1 2 3 / 50%)".into()),
                font_weight: Some("x".into()),
            },
        },
    ];
    let doc = Document::new(vec![
        Block::heading(2, nasty),
        Block::heading(6, nasty),
        Block::Blockquote {
            content: vec![Block::paragraph(nasty)],
        },
        Block::Paragraph {
            attrs: Default::default(),
            content: vec![
                Inline::Text {
                    text: nasty.into(),
                    marks,
                },
                Inline::Footnote {
                    attrs: tm_model::FootnoteAttrs {
                        id: "n".into(),
                        content: nasty.into(),
                    },
                },
                Inline::HardBreak,
            ],
        },
        Block::CodeBlock {
            attrs: Default::default(),
            content: vec![Inline::text(format!("{nasty}\n{nasty}"))],
        },
        Block::TableOfContents,
        Block::Image {
            attrs: tm_model::ImageAttrs {
                src: "data:image/png;base64,!!!".into(),
                alt: None,
                title: None,
                width: None,
                height: None,
            },
        },
        Block::Table { content: vec![] },
    ]);
    let page = PageSetup {
        header: nasty.into(),
        footer: nasty.into(),
        ..PageSetup::default()
    };
    let pdf = pdf_of(&[Tab::new(nasty, doc)], &page, &StyleSheet::default());
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn document_vide() {
    let pdf = pdf_of(
        &[Tab::new("Onglet 1", Document::default())],
        &PageSetup::default(),
        &StyleSheet::default(),
    );
    assert!(pdf.starts_with(b"%PDF-"));
    let pdf = pdf_of(&[], &PageSetup::default(), &StyleSheet::default());
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn liens_vers_un_onglet_un_titre_et_etiquettes() {
    let link = |text: &str, href: &str, chip: Option<&str>| Inline::Text {
        text: text.into(),
        marks: vec![Mark::Link {
            attrs: tm_model::LinkAttrs {
                href: href.into(),
                chip: chip.map(str::to_string),
            },
        }],
    };
    let first = Document::new(vec![Block::Paragraph {
        attrs: Default::default(),
        content: vec![
            link("au départ", "#le-départ", None),
            link("onglet", "#annexes", None),
            link("perdu", "#nulle-part", None),
            link("à faire", "https://exemple.fr", Some("#aecbfa")),
        ],
    }]);
    let second = Document::new(vec![Block::heading(2, "Le départ")]);
    let tab = |title: &str, document: Document| Tab {
        id: String::new(),
        title: title.into(),
        document,
        children: vec![],
        goal: None,
    };
    let tabs = vec![tab("Roman", first), tab("Annexes", second)];
    let page = PageSetup::default();
    let styles = StyleSheet::default();
    let src = source::build(&tabs, &page, &styles, "Essai");
    assert!(src.main.contains("#link(<tm-h-0>)"), "{}", src.main);
    assert!(src.main.contains("#link(<tm-t-1>)"), "{}", src.main);
    assert!(src.main.contains("<tm-t-1>]"), "{}", src.main);
    assert!(!src.main.contains("nulle"), "{}", src.main);
    assert!(
        src.main.contains("#box(fill: rgb(\"#aecbfa\")"),
        "{}",
        src.main
    );
    let pdf = pdf_of(&tabs, &page, &styles);
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn tableau_de_post_it() {
    let doc: Document = serde_json::from_str(
        r#"{"type":"doc","content":[{"type":"postitBoard","content":[
            {"type":"postit","attrs":{"color":"rose"},"content":[{"type":"text","text":"Idée \"un\""},{"type":"hardBreak"},{"type":"text","text":"ligne 2 ] #x"}]},
            {"type":"postit","attrs":{"color":"bleu"}},
            {"type":"postit"},{"type":"postit"}]}]}"#,
    )
    .unwrap();
    let tabs = vec![Tab::new("Post-it", doc)];
    let src = source::build(
        &tabs,
        &PageSetup::default(),
        &StyleSheet::default(),
        "Essai",
    );
    assert!(src.main.contains("grid(columns: (1fr, 1fr, 1fr)"));
    assert_eq!(src.main.matches("height: 4.2cm").count(), 4);
    let pdf = pdf_of(&tabs, &PageSetup::default(), &StyleSheet::default());
    assert!(pdf.starts_with(b"%PDF-"));
    if let Ok(path) = std::env::var("TM_DUMP_PDF") {
        std::fs::write(path, &pdf).unwrap();
    }
}

#[test]
fn lexend_par_defaut_dans_le_pdf() {
    let tabs = vec![Tab::new(
        "Un",
        Document::new(vec![Block::paragraph("Bonjour")]),
    )];
    let pdf = pdf_of(&tabs, &PageSetup::default(), &StyleSheet::default());
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("Lexend"), "Lexend n'est pas dans le PDF");
    assert!(!text.contains("Libertinus"), "Libertinus a remplacé Lexend");
}

#[test]
fn l_en_tete_d_un_tableau_se_repete_sur_chaque_page() {
    let cell = |kind: &str, text: &str| {
        format!(r#"{{"type":"{kind}","content":[{{"type":"paragraph","content":[{{"type":"text","text":"{text}"}}]}}]}}"#)
    };
    let mut rows = vec![format!(
        r#"{{"type":"tableRow","content":[{},{}]}}"#,
        cell("tableHeader", "Nom"),
        cell("tableHeader", "Âge")
    )];
    for i in 0..80 {
        rows.push(format!(
            r#"{{"type":"tableRow","content":[{},{}]}}"#,
            cell("tableCell", &format!("Ligne {i}")),
            cell("tableCell", "42")
        ));
    }
    let json = format!(r#"{{"type":"doc","content":[{{"type":"table","content":[{}]}}]}}"#, rows.join(","));
    let doc: Document = serde_json::from_str(&json).unwrap();
    let tabs = vec![Tab::new("Tableau", doc)];
    let src = source::build(&tabs, &PageSetup::default(), &StyleSheet::default(), "Essai");
    assert_eq!(src.main.matches("table.header(").count(), 1);
    let pdf = pdf_of(&tabs, &PageSetup::default(), &StyleSheet::default());
    assert!(pdf.starts_with(b"%PDF-"));
    if let Ok(path) = std::env::var("TM_DUMP_PDF") {
        std::fs::write(path, &pdf).unwrap();
    }
}
