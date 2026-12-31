//! Plan du document : description, objectif et place de chaque onglet.
//!
//! Word, OpenDocument et Markdown n'ont pas d'équivalent : le plan y est écrit
//! à part du texte, sous la forme d'un texte JSON qui suit l'ordre des onglets.

use serde::{Deserialize, Serialize};

use crate::Tab;

#[derive(Serialize, Deserialize)]
struct Plan {
    version: u32,
    tabs: Vec<Entry>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    goal: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    goal_signs: Option<u32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    outside_plan: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unnumbered: bool,
}

impl Entry {
    fn of(tab: &Tab) -> Self {
        Self {
            title: tab.title.clone(),
            goal: tab.goal,
            goal_signs: tab.goal_signs,
            description: tab.description.clone(),
            outside_plan: tab.outside_plan,
            unnumbered: tab.unnumbered,
        }
    }

    fn is_empty(&self) -> bool {
        self.goal.is_none()
            && self.goal_signs.is_none()
            && self.description.is_empty()
            && !self.outside_plan
            && !self.unnumbered
    }
}

/// Plan des onglets en JSON, ou `None` si rien n'est renseigné.
pub fn plan_to_json(tabs: &[Tab]) -> Option<String> {
    fn walk(tabs: &[Tab], out: &mut Vec<Entry>) {
        for tab in tabs {
            out.push(Entry::of(tab));
            walk(&tab.children, out);
        }
    }
    let mut entries = Vec::new();
    walk(tabs, &mut entries);
    if entries.iter().all(Entry::is_empty) {
        return None;
    }
    serde_json::to_string(&Plan { version: 1, tabs: entries }).ok()
}

/// Reporte un plan lu dans un fichier sur ses onglets. Si le fichier a été
/// modifié ailleurs, les onglets sont retrouvés par leur titre, puis par leur
/// rang quand leur nombre n'a pas changé. Un plan illisible est ignoré.
pub fn apply_plan(tabs: &mut [Tab], json: &str) {
    let Ok(plan) = serde_json::from_str::<Plan>(json) else {
        return;
    };
    fn titles(tabs: &[Tab], out: &mut Vec<String>) {
        for tab in tabs {
            out.push(tab.title.clone());
            titles(&tab.children, out);
        }
    }
    let mut names = Vec::new();
    titles(tabs, &mut names);

    let same_count = names.len() == plan.tabs.len();
    let mut entries: Vec<Option<Entry>> = plan.tabs.into_iter().map(Some).collect();
    let mut found: Vec<Option<Entry>> = names
        .iter()
        .map(|name| {
            entries
                .iter_mut()
                .find(|e| e.as_ref().is_some_and(|e| e.title == *name))
                .and_then(Option::take)
        })
        .collect();
    if same_count {
        for (slot, entry) in found.iter_mut().zip(entries) {
            if slot.is_none() {
                *slot = entry;
            }
        }
    }

    fn assign(tabs: &mut [Tab], found: &mut impl Iterator<Item = Option<Entry>>) {
        for tab in tabs {
            if let Some(entry) = found.next().flatten() {
                tab.goal = entry.goal;
                tab.goal_signs = entry.goal_signs;
                tab.description = entry.description;
                tab.outside_plan = entry.outside_plan;
                tab.unnumbered = entry.unnumbered;
            }
            assign(&mut tab.children, found);
        }
    }
    assign(tabs, &mut found.into_iter());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    fn tab(title: &str, description: &str) -> Tab {
        Tab { description: description.into(), ..Tab::new(title, Document::default()) }
    }

    fn descriptions(tabs: &[Tab]) -> Vec<&str> {
        tabs.iter().map(|t| t.description.as_str()).collect()
    }

    #[test]
    fn rien_a_ecrire_sans_plan() {
        assert_eq!(plan_to_json(&[tab("Un", "")]), None);
    }

    #[test]
    fn retrouve_les_onglets_deplaces_renommes_ou_retires() {
        let json = plan_to_json(&[tab("Un", "a"), tab("Deux", "b"), tab("Trois", "c")]).unwrap();

        let mut moved = [tab("Trois", ""), tab("Un", ""), tab("Deux", "")];
        apply_plan(&mut moved, &json);
        assert_eq!(descriptions(&moved), ["c", "a", "b"]);

        let mut renamed = [tab("Un", ""), tab("Autre", ""), tab("Trois", "")];
        apply_plan(&mut renamed, &json);
        assert_eq!(descriptions(&renamed), ["a", "b", "c"]);

        let mut removed = [tab("Un", ""), tab("Trois", "")];
        apply_plan(&mut removed, &json);
        assert_eq!(descriptions(&removed), ["a", "c"]);

        apply_plan(&mut removed, "illisible");
        assert_eq!(descriptions(&removed), ["a", "c"]);
    }

    #[test]
    fn titres_identiques_dans_l_ordre() {
        let json = plan_to_json(&[tab("Scène", "a"), tab("Scène", "b")]).unwrap();
        let mut back = [tab("Scène", ""), tab("Scène", "")];
        apply_plan(&mut back, &json);
        assert_eq!(descriptions(&back), ["a", "b"]);
    }
}
