//! Ce que `docx-rs` ne lit pas dans `word/document.xml`, lu (ou corrigé)
//! directement dans le texte du fichier avant de le lui donner.
//!
//! - Lignes d'en-tête de tableau (`<w:tblHeader/>`, « répéter en haut de
//!   chaque page ») : on note, pour chaque tableau dans l'ordre du fichier,
//!   quelles lignes en sont.
//! - Commentaires « ponctuels » (LibreOffice, certains Word) : un repère de
//!   commentaire sans plage de texte. `docx-rs` les oublie ; on leur donne
//!   pour plage le morceau de texte juste avant le repère.

/// Lignes d'en-tête de chaque tableau (dans l'ordre où les tableaux
/// commencent dans le fichier, tableaux imbriqués compris).
pub(crate) type HeaderRows = Vec<Vec<bool>>;

/// Un élément `<w:nom>` ou `<w:nom …>` commence à `at` (et pas `<w:nomAutre`).
fn tag_at(xml: &str, at: usize, name: &str) -> bool {
    let rest = &xml[at..];
    rest.starts_with(name)
        && matches!(
            rest.as_bytes().get(name.len()),
            Some(b'>' | b' ' | b'/' | b'\n' | b'\t' | b'\r')
        )
}

/// Lit les lignes d'en-tête de tous les tableaux.
pub(crate) fn header_rows(xml: &str) -> HeaderRows {
    let mut tables: HeaderRows = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0;
    while let Some(off) = xml[i..].find('<') {
        let at = i + off;
        if tag_at(xml, at, "<w:tbl") {
            stack.push(tables.len());
            tables.push(Vec::new());
        } else if xml[at..].starts_with("</w:tbl>") {
            stack.pop();
        } else if tag_at(xml, at, "<w:tr") {
            if let Some(&t) = stack.last() {
                tables[t].push(false);
            }
        } else if tag_at(xml, at, "<w:tblHeader") {
            let end = xml[at..].find('>').map_or(xml.len(), |e| at + e);
            let tag = &xml[at..end];
            let off = tag.contains("w:val=\"false\"") || tag.contains("w:val=\"0\"");
            if let Some(row) = stack.last().and_then(|&t| tables[t].last_mut()) {
                *row = !off;
            }
        }
        i = at + 1;
    }
    tables
}

/// Donne une plage aux commentaires qui n'en ont pas : du début du morceau
/// de texte (`<w:r>`) qui précède le repère, jusqu'au repère.
pub(crate) fn anchor_point_comments(xml: &str) -> Option<String> {
    let mut out = xml.to_string();
    let mut search = 0;
    let mut changed = false;
    while let Some(off) = out[search..].find("<w:commentReference") {
        let at = search + off;
        search = at + 1;
        let Some(id) = attr(&out[at..], "w:id").map(str::to_string) else {
            continue;
        };
        if out.contains(&format!("<w:commentRangeStart w:id=\"{id}\"")) {
            continue;
        }
        // Le morceau qui porte le repère, et celui d'avant (même paragraphe).
        let Some(ref_run) = last_run_start(&out[..at]) else {
            continue;
        };
        let para_start = out[..ref_run]
            .rfind("<w:p>")
            .into_iter()
            .chain(out[..ref_run].rfind("<w:p "))
            .max();
        let Some(prev_run) = last_run_start(&out[..ref_run]) else {
            continue;
        };
        if para_start.is_some_and(|p| prev_run < p) {
            continue;
        }
        let end_tag = format!("<w:commentRangeEnd w:id=\"{id}\"/>");
        out.insert_str(ref_run, &end_tag);
        out.insert_str(prev_run, &format!("<w:commentRangeStart w:id=\"{id}\"/>"));
        search = at + end_tag.len() + 40;
        changed = true;
    }
    changed.then_some(out)
}

/// Début du dernier `<w:r>` (ou `<w:r …>`) avant la fin de `xml`.
fn last_run_start(xml: &str) -> Option<usize> {
    let mut end = xml.len();
    while let Some(i) = xml[..end].rfind("<w:r") {
        if tag_at(xml, i, "<w:r") {
            return Some(i);
        }
        end = i;
    }
    None
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let close = tag.find('>').unwrap_or(tag.len());
    let tag = &tag[..close];
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lignes_d_en_tete_et_tableaux_imbriques() {
        let xml = r#"<w:tbl><w:tblPr/><w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:tbl><w:tr><w:tc/></w:tr></w:tbl></w:tc></w:tr><w:tr><w:trPr><w:tblHeader w:val="false"/></w:trPr></w:tr></w:tbl><w:tbl><w:tr/></w:tbl>"#;
        assert_eq!(
            header_rows(xml),
            vec![vec![true, false], vec![false], vec![false]]
        );
    }

    #[test]
    fn commentaire_ponctuel() {
        let xml = r#"<w:p><w:r><w:t>Avant</w:t></w:r><w:r><w:t xml:space="preserve"> Fin</w:t></w:r><w:r><w:commentReference w:id="0"/></w:r><w:r><w:t>après</w:t></w:r></w:p>"#;
        let out = anchor_point_comments(xml).unwrap();
        assert!(out.contains(r#"</w:r><w:commentRangeStart w:id="0"/><w:r><w:t xml:space="preserve"> Fin</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference"#), "{out}");
        // Une plage déjà là : rien ne change.
        assert!(anchor_point_comments(&out).is_none());
    }
}
