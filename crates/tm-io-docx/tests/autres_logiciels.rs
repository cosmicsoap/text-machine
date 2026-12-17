//! Fichiers Word venus d'autres logiciels. `fixtures/libreoffice.docx` a été
//! fait par LibreOffice 24.2 à partir de `fixtures/libreoffice.fodt`
//! (`soffice --headless --convert-to docx libreoffice.fodt`).

use tm_model::{Block, Document, Inline, Mark};

fn find<'a>(blocks: &'a [Block], pred: &dyn Fn(&Block) -> bool) -> Option<&'a Block> {
    blocks.iter().find(|b| pred(b))
}

#[test]
fn document_libreoffice() {
    let (doc, page, styles) =
        tm_io_docx::import(include_bytes!("fixtures/libreoffice.docx")).unwrap();
    let blocks = &doc.content;
    let json = serde_json::to_string(&doc).unwrap();

    // Titre du document, puis « Titre 1 ».
    assert!(matches!(&blocks[0], Block::Heading { attrs, .. } if attrs.level == 1));
    assert!(matches!(&blocks[1], Block::Heading { attrs, .. } if attrs.level == 2));

    // Commentaire « ponctuel » de LibreOffice : posé sur le texte d'avant.
    let commented = blocks.iter().any(|b| match b {
        Block::Paragraph { content, .. } => content.iter().any(|i| matches!(i,
            Inline::Text { text, marks } if text.contains("Fin")
                && marks.iter().any(|m| matches!(m, Mark::Comment { attrs } if attrs.text == "Un commentaire" && attrs.author == "Alice")))),
        _ => false,
    });
    assert!(commented, "commentaire perdu : {json}");
    assert!(json.contains(r#""type":"footnote""#));

    // Style « Citation » → bloc de citation ; « Légende » → style Légende ;
    // « Mon style » → style personnalisé.
    assert!(find(blocks, &|b| matches!(b, Block::Blockquote { .. })).is_some());
    assert!(json.contains(r#""customStyle":"legende""#));
    assert!(json.contains(r#""customStyle":"w-Monstyle""#));
    let mine = styles
        .custom
        .iter()
        .find(|s| s.id == "w-Monstyle")
        .expect("Mon style");
    assert_eq!(mine.name, "Mon style");
    assert_eq!(mine.style.color.as_deref(), Some("#7030a0"));
    assert_eq!(mine.style.font_size, 13.0);

    // Listes à puces et numérotée.
    assert!(find(blocks, &|b| matches!(b, Block::BulletList { .. })).is_some());
    assert!(find(blocks, &|b| matches!(b, Block::OrderedList { .. })).is_some());

    // Tableau : ligne d'en-tête, fusion verticale et horizontale, largeurs.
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

    // Police Georgia sans graisse : normale (pas « Lexend Light »).
    assert_eq!(styles.normal.font_family.as_deref(), Some("Georgia"));
    assert_eq!(styles.normal.font_weight, None);
    assert_eq!(page.margins.left, 30.0);
    assert_eq!(page.header, "En-tête du document");
    let _ = Document::new(vec![]);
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
    let bytes = tm_io_docx::export(&doc, &Default::default(), &Default::default()).unwrap();
    let xml = {
        use std::io::Read;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut s = String::new();
        zip.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        s
    };
    assert!(xml.contains("<w:tblHeader"), "ligne d'en-tête non répétée");
    let (back, _, _) = tm_io_docx::import(&bytes).unwrap();
    assert_eq!(back, doc);
}

/// Un fichier Word abîmé (XML coupé en plein milieu, contenu inattendu) est
/// refusé avec un message, sans bloquer ni arrêter l'application.
#[test]
fn fichier_abime_refuse_sans_bloquer() {
    use std::io::{Read, Write};
    let original = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/libreoffice.docx")).unwrap();
    let abimer = |partie: &str, couper: &dyn Fn(&mut Vec<u8>)| {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&original)).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let name = f.name().to_string();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            if name == partie {
                couper(&mut data);
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap().into_inner()
    };
    // XML coupé (docx-rs tournait sans fin dessus).
    let coupe = abimer("word/numbering.xml", &|d| d.truncate(d.len() / 2));
    let err = tm_io_docx::import(&coupe).unwrap_err().to_string();
    assert!(err.contains("abîmé"), "{err}");
    // Lettre accentuée coupée en deux.
    let coupe = abimer("word/document.xml", &|d| {
        let at = d.iter().rposition(|&b| b >= 0xC0).unwrap();
        d.truncate(at + 1);
    });
    assert!(tm_io_docx::import(&coupe).is_err());
    // Attribut manquant là où docx-rs l'attend (il s'arrêtait net).
    let bizarre = abimer("[Content_Types].xml", &|d| {
        let text = String::from_utf8(d.clone()).unwrap();
        *d = text.replacen("<Override PartName=", "<Override Autre=", 1).into_bytes();
    });
    let _ = tm_io_docx::import(&bizarre);
    // Pas un fichier Word du tout.
    assert!(tm_io_docx::import(b"pas un vrai docx").is_err());
}
