//! Plan du document (voir `tm_model::plan`), dans une donnée XML personnalisée
//! du paquet : Word ne l'affiche pas et la conserve à l'enregistrement.

use crate::notes::{read_parts, unescape, write_parts};
use crate::DocxError;

const NAMESPACE: &str = "urn:typing-machine:plan";
const PART: &str = "customXml/item1.xml";
/// Description de la donnée : sans elle, LibreOffice ne la conserve pas.
const PROPS: &str = "customXml/itemProps1.xml";
const PROPS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><ds:datastoreItem ds:itemID="{5B7A1C52-3E0F-4D6B-9A44-7D1F0C2E8A61}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs/></ds:datastoreItem>"#;
const PROPS_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps" Target="itemProps1.xml"/></Relationships>"#;
const RELS: &str = "word/_rels/document.xml.rels";
const TYPES: &str = "[Content_Types].xml";
const REL_TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Ajoute le plan à un fichier `.docx` produit par [`crate::export`].
pub fn write_plan(docx: &[u8], json: &str) -> Result<Vec<u8>, DocxError> {
    let mut parts = read_parts(docx)?;
    for (name, data) in parts.iter_mut() {
        let text = String::from_utf8_lossy(data);
        if name == RELS {
            let rel = format!(
                r#"<Relationship Id="rIdTypingMachinePlan" Type="{REL_TYPE}" Target="../{PART}"/></Relationships>"#
            );
            *data = text.replacen("</Relationships>", &rel, 1).into_bytes();
        } else if name == TYPES {
            let props = format!(
                r#"<Override PartName="/{PROPS}" ContentType="application/vnd.openxmlformats-officedocument.customXmlProperties+xml"/></Types>"#
            );
            let mut types = text.replacen("</Types>", &props, 1);
            if !types.contains("Extension=\"xml\"") {
                let xml = r#"<Default Extension="xml" ContentType="application/xml"/>"#;
                // Après la balise `<Types …>`.
                if let Some(at) = types.find("<Types").and_then(|i| types[i..].find('>').map(|j| i + j + 1)) {
                    types.insert_str(at, xml);
                }
            }
            *data = types.into_bytes();
        }
    }
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><plan xmlns="{NAMESPACE}">{}</plan>"#,
        escape(json)
    );
    parts.push((PART.to_string(), xml.into_bytes()));
    parts.push(("customXml/_rels/item1.xml.rels".to_string(), PROPS_RELS.into()));
    parts.push((PROPS.to_string(), PROPS_XML.into()));
    write_parts(&parts)
}

/// Lit le plan d'un fichier `.docx`. Word peut avoir renommé la donnée : elle
/// est reconnue à son espace de noms.
pub fn read_plan(docx: &[u8]) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).ok()?;
    let names: Vec<String> = zip.file_names().filter(|n| n.starts_with("customXml/item")).map(str::to_string).collect();
    names.iter().find_map(|name| {
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).ok()?, &mut xml).ok()?;
        let start = xml.find(NAMESPACE)?;
        let start = start + xml[start..].find('>')? + 1;
        let end = start + xml[start..].find("</")?;
        Some(unescape(&xml[start..end]))
    })
}
