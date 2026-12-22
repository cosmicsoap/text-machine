//! Un document enregistré en .odt puis rouvert doit revenir à l'identique,
//! et un fichier fait par LibreOffice doit être bien lu.
//! `fixtures/libreoffice.odt` a été fait par LibreOffice 24.2 à partir de
//! `fixtures/libreoffice.fodt` (`soffice --headless --convert-to odt`).

use tm_model::{Block, Document, Inline, Mark, PageSetup, StyleSheet};

fn aller_retour(doc: &Document, page: &PageSetup, styles: &StyleSheet) -> (Document, PageSetup, StyleSheet) {
    let bytes = tm_io_odt::export(doc, page, styles).unwrap();
    tm_io_odt::import(&bytes).unwrap()
}

const RICHE: &str = r##"{"type":"doc","content":[
 {"type":"tabTitle","attrs":{"level":1,"title":"Premier onglet"}},
 {"type":"heading","attrs":{"level":1},"content":[{"type":"text","text":"Le titre"}]},
 {"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"Chapitre"}]},
 {"type":"paragraph","content":[
   {"type":"text","text":"Du "},
   {"type":"text","marks":[{"type":"bold"}],"text":"gras"},
   {"type":"text","text":", "},
   {"type":"text","marks":[{"type":"italic"},{"type":"underline"}],"text":"italique souligné"},
   {"type":"text","text":", "},
   {"type":"text","marks":[{"type":"code"}],"text":"code"},
   {"type":"text","text":", "},
   {"type":"text","marks":[{"type":"textStyle","attrs":{"fontFamily":"Arial","fontSize":"14pt","color":"#c00000"}}],"text":"rouge"},
   {"type":"text","text":", x"},
   {"type":"text","marks":[{"type":"superscript"}],"text":"2"},
   {"type":"text","text":", "},
   {"type":"text","marks":[{"type":"link","attrs":{"href":"https://example.com/"}}],"text":"un lien"},
   {"type":"text","text":" et  deux espaces\tet une tabulation."},
   {"type":"hardBreak"},
   {"type":"text","text":"Ligne suivante"},
   {"type":"footnote","attrs":{"id":"n1","content":"Une note."}},
   {"type":"text","text":" puis "},
   {"type":"text","marks":[{"type":"comment","attrs":{"id":"c1","author":"Alice","date":"2026-12-01T10:00:00","text":"Bien vu","replies":[{"author":"Bob","date":"2026-12-02T09:00:00","text":"Merci"}],"resolved":true}}],"text":"commenté"},
   {"type":"text","text":", "},
   {"type":"text","marks":[{"type":"insertion","attrs":{"author":"Alice","date":"2026-12-03T08:00:00"}}],"text":"ajouté"},
   {"type":"text","text":" et "},
   {"type":"text","marks":[{"type":"deletion","attrs":{"author":"Bob","date":"2026-12-03T08:05:00","level":2}}],"text":"retiré"},
   {"type":"text","text":"."}
 ]},
 {"type":"paragraph","attrs":{"textAlign":"center"},"content":[{"type":"text","text":"Centré"}]},
 {"type":"paragraph","attrs":{"indent":2,"lineHeight":"2"},"content":[{"type":"text","text":"En retrait"}]},
 {"type":"blockquote","content":[{"type":"paragraph","content":[{"type":"text","text":"Une citation."}]},{"type":"paragraph","content":[{"type":"text","text":"Sur deux paragraphes."}]}]},
 {"type":"paragraph","attrs":{"customStyle":"sous-titre"},"content":[{"type":"text","text":"Un sous-titre"}]},
 {"type":"paragraph","attrs":{"customStyle":"dialogue"},"content":[{"type":"text","text":"Mon style"}]},
 {"type":"bulletList","content":[
   {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"puce"}]},
     {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"sous-puce"}]}]}]}]},
   {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"puce deux"}]}]}]},
 {"type":"orderedList","attrs":{"start":3},"content":[
   {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"trois"}]}]},
   {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"quatre"}]}]}]},
 {"type":"taskList","content":[
   {"type":"taskItem","attrs":{"checked":true},"content":[{"type":"paragraph","content":[{"type":"text","text":"fait"}]}]},
   {"type":"taskItem","attrs":{"checked":false},"content":[{"type":"paragraph","content":[{"type":"text","text":"à faire"}]}]}]},
 {"type":"codeBlock","content":[{"type":"text","text":"fn main() {\n    dire(\"bonjour\");\n}"}]},
 {"type":"horizontalRule"},
 {"type":"tableOfContents"},
 {"type":"paragraph","content":[{"type":"text","text":"Avant le saut de page."}]},
 {"type":"pageBreak"},
 {"type":"paragraph","content":[{"type":"text","text":"Après le saut de page."}]},
 {"type":"tabTitle","attrs":{"level":2,"title":"Sous-onglet"}},
 {"type":"paragraph","content":[{"type":"text","text":"Texte du sous-onglet."}]},
 {"type":"postitBoard","content":[
   {"type":"postit","attrs":{"color":"rose"},"content":[{"type":"text","text":"Idée"}]},
   {"type":"postit","attrs":{"color":"jaune"},"content":[{"type":"text","text":"Autre idée"}]}]}
]}"##;

#[test]
fn document_riche_aller_retour() {
    let doc: Document = serde_json::from_str(RICHE).unwrap();
    let mut styles = StyleSheet::default();
    styles.custom.push(tm_model::CustomStyle {
        id: "dialogue".into(),
        name: "Dialogue".into(),
        kind: tm_model::StyleKind::Paragraph,
        style: tm_model::ParagraphStyle {
            italic: true,
            color: Some("#7030a0".into()),
            ..styles.normal.clone()
        },
    });
    let page = PageSetup {
        header: "Mon roman".into(),
        footer: "Brouillon".into(),
        page_numbers: true,
        first_page_number: 7,
        size: tm_model::PageSize::Custom,
        custom_width: 123.4,
        custom_height: 201.7,
        ..PageSetup::default()
    };
    let (back, back_page, back_styles) = aller_retour(&doc, &page, &styles);
    assert_eq!(
        serde_json::to_string_pretty(&back).unwrap(),
        serde_json::to_string_pretty(&doc).unwrap()
    );
    assert_eq!(back_page, page);
    let mine = back_styles.custom.iter().find(|s| s.id == "dialogue").expect("style perdu");
    assert_eq!(mine.name, "Dialogue");
    assert!(mine.style.italic);
    assert_eq!(mine.style.color.as_deref(), Some("#7030a0"));
    assert_eq!(back_styles.normal, styles.normal);
    assert_eq!(back_styles.heading(2), styles.heading(2));
}

#[test]
fn tableau_fusions_largeurs_et_en_tete_aller_retour() {
    let cell = |kind: &str, text: &str, extra: &str| {
        format!(
            r#"{{"type":"{kind}","attrs":{{"colspan":1,"rowspan":1{extra}}},"content":[{{"type":"paragraph","content":[{{"type":"text","text":"{text}"}}]}}]}}"#
        )
    };
    let json = format!(
        r#"{{"type":"doc","content":[{{"type":"table","content":[
        {{"type":"tableRow","content":[{},{},{}]}},
        {{"type":"tableRow","content":[{},{}]}},
        {{"type":"tableRow","content":[{},{}]}}]}}]}}"#,
        cell("tableHeader", "Nom", r#","colwidth":[150]"#),
        cell("tableHeader", "Valeur", r#","colwidth":[300]"#),
        cell("tableHeader", "Note", r#","colwidth":[150]"#),
        cell("tableCell", "A", r#","rowspan":2,"colwidth":[150]"#)
            .replace(r#""rowspan":1,"rowspan":2"#, r#""rowspan":2"#),
        cell("tableCell", "large", r#","colwidth":[300,150]"#)
            .replace(r#""colspan":1,"#, r#""colspan":2,"#),
        cell("tableCell", "b", r#","colwidth":[300]"#),
        cell("tableCell", "c", r#","colwidth":[150]"#),
    );
    let doc: Document = serde_json::from_str(&json).unwrap();
    let (back, _, _) = aller_retour(&doc, &Default::default(), &Default::default());
    assert_eq!(back, doc);
}

#[test]
fn image_aller_retour() {
    // Petite image PNG de 2 × 1 pixels.
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(2, 1, image::Rgb([200, 30, 30]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    use base64::Engine;
    let png = base64::engine::general_purpose::STANDARD.encode(bytes.into_inner());
    let json = format!(
        r#"{{"type":"doc","content":[{{"type":"image","attrs":{{"src":"data:image/png;base64,{png}","alt":"Un point","width":192,"height":96}}}}]}}"#
    );
    let doc: Document = serde_json::from_str(&json).unwrap();
    let (back, _, _) = aller_retour(&doc, &Default::default(), &Default::default());
    assert_eq!(back, doc);
}

fn find<'a>(blocks: &'a [Block], pred: &dyn Fn(&Block) -> bool) -> Option<&'a Block> {
    blocks.iter().find(|b| pred(b))
}

#[test]
fn document_libreoffice() {
    let (doc, page, styles) =
        tm_io_odt::import(include_bytes!("fixtures/libreoffice.odt")).unwrap();
    let blocks = &doc.content;
    let json = serde_json::to_string(&doc).unwrap();

    assert!(matches!(&blocks[0], Block::Heading { attrs, .. } if attrs.level == 1));
    assert!(matches!(&blocks[1], Block::Heading { attrs, .. } if attrs.level == 2));
    // Mise en forme des caractères.
    for mark in [r#"{"type":"bold"}"#, r#"{"type":"italic"}"#, r#"{"type":"underline"}"#, r#"{"type":"strike"}"#, r#"{"type":"superscript"}"#, r#"{"type":"subscript"}"#] {
        assert!(json.contains(mark), "{mark} perdu");
    }
    assert!(json.contains(r##""fontFamily":"Arial","fontSize":"14pt","color":"#c00000""##), "{json}");
    assert!(json.contains(r#""href":"https://example.com/""#));
    assert!(json.contains(r#""type":"footnote""#));
    // Commentaire « ponctuel » : posé sur le texte d'avant.
    let commented = blocks.iter().any(|b| match b {
        Block::Paragraph { content, .. } => content.iter().any(|i| matches!(i,
            Inline::Text { text, marks } if text.contains("Fin")
                && marks.iter().any(|m| matches!(m, Mark::Comment { attrs } if attrs.text == "Un commentaire" && attrs.author == "Alice")))),
        _ => false,
    });
    assert!(commented, "commentaire perdu : {json}");
    assert!(json.contains(r#""textAlign":"center""#));
    assert!(find(blocks, &|b| matches!(b, Block::Blockquote { .. })).is_some());
    assert!(json.contains(r#""customStyle":"legende""#));
    let mine = styles.custom.iter().find(|s| s.name == "Mon style").expect("Mon style");
    assert!(json.contains(&format!(r#""customStyle":"{}""#, mine.id)));
    assert_eq!(mine.style.color.as_deref(), Some("#7030a0"));
    assert_eq!(mine.style.font_size, 13.0);
    assert!(find(blocks, &|b| matches!(b, Block::BulletList { .. })).is_some());
    assert!(find(blocks, &|b| matches!(b, Block::OrderedList { .. })).is_some());
    let Some(Block::Table { content: rows }) = find(blocks, &|b| matches!(b, Block::Table { .. }))
    else {
        panic!("pas de tableau");
    };
    assert!(
        matches!(&rows[0], Block::TableRow { content } if content.iter().all(|c| matches!(c, Block::TableHeader { .. })))
    );
    assert!(json.contains(r#""rowspan":2"#));
    assert!(json.contains(r#""colspan":2"#));
    assert!(json.contains(r#""colwidth":[151]"#), "{json}");
    assert!(find(blocks, &|b| matches!(b, Block::Image { .. })).is_some());
    assert!(find(blocks, &|b| matches!(b, Block::PageBreak)).is_some());
    assert_eq!(styles.normal.font_family.as_deref(), Some("Georgia"));
    assert_eq!(styles.normal.font_weight, None);
    assert_eq!(page.margins.left, 30.0);
    assert_eq!(page.header, "En-tête du document");
    assert!(page.page_numbers);

    // Et ce document refait le même chemin sans rien perdre.
    let (back, back_page, _) = aller_retour(&doc, &page, &styles);
    assert_eq!(back, doc);
    assert_eq!(back_page, page);
}
