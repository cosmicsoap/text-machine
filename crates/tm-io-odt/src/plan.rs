//! Plan du document (voir `tm_model::plan`), dans une propriété personnalisée
//! du fichier : LibreOffice la conserve à l'enregistrement.

use std::io::{Read, Write};

use crate::{esc, OdtError};

const NAME: &str = "Typing Machine : plan";
const META: &str = "urn:oasis:names:tc:opendocument:xmlns:meta:1.0";

/// Ajoute le plan à un fichier `.odt` produit par [`crate::export`].
pub fn write_plan(odt: &[u8], json: &str) -> Result<Vec<u8>, OdtError> {
    let err = |e: zip::result::ZipError| OdtError::Odt(e.to_string());
    let mut source = zip::ZipArchive::new(std::io::Cursor::new(odt)).map_err(err)?;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..source.len() {
        let mut file = source.by_index(i).map_err(err)?;
        if file.name() != "meta.xml" {
            out.raw_copy_file(file).map_err(err)?;
            continue;
        }
        let mut xml = String::new();
        file.read_to_string(&mut xml)?;
        let property = format!(
            r#"<meta:user-defined meta:name="{NAME}" meta:value-type="string">{}</meta:user-defined></office:meta>"#,
            esc(json)
        );
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        out.start_file("meta.xml", options).map_err(err)?;
        out.write_all(xml.replacen("</office:meta>", &property, 1).as_bytes())?;
    }
    Ok(out.finish().map_err(err)?.into_inner())
}

/// Lit le plan d'un fichier `.odt`.
pub fn read_plan(odt: &[u8]) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(odt)).ok()?;
    let mut xml = String::new();
    zip.by_name("meta.xml").ok()?.read_to_string(&mut xml).ok()?;
    let xml = roxmltree::Document::parse(&xml).ok()?;
    let node = xml
        .descendants()
        .find(|n| n.has_tag_name((META, "user-defined")) && n.attribute((META, "name")) == Some(NAME))?;
    node.text().map(str::to_string)
}
