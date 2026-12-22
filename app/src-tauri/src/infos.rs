//! Aide > Signaler un problème : le système de l'ordinateur, en une ligne
//! (« macOS 26.1 (aarch64) »). Rien d'autre n'est lu, et rien n'est envoyé.

use std::process::Command;

/// Première ligne non vide écrite par une commande du système.
#[allow(dead_code)] // pas utilisé sous Linux
fn lire(commande: &mut Command) -> Option<String> {
    let sortie = commande.output().ok()?.stdout;
    let texte = String::from_utf8_lossy(&sortie);
    texte.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

#[cfg(target_os = "macos")]
fn systeme() -> Option<String> {
    Some(format!("macOS {}", lire(Command::new("/usr/bin/sw_vers").arg("-productVersion"))?))
}

#[cfg(windows)]
fn systeme() -> Option<String> {
    use std::os::windows::process::CommandExt;
    // Sans faire apparaître de fenêtre noire.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    lire(Command::new("cmd").args(["/C", "ver"]).creation_flags(CREATE_NO_WINDOW))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn systeme() -> Option<String> {
    nom_linux(&std::fs::read_to_string("/etc/os-release").ok()?)
}

/// « PRETTY_NAME="Ubuntu 24.04 LTS" » → « Ubuntu 24.04 LTS ».
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn nom_linux(os_release: &str) -> Option<String> {
    let nom = os_release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="))?;
    Some(nom.trim_matches(['"', '\'']).to_string())
}

#[tauri::command(async)]
pub fn infos_systeme() -> String {
    let nom = systeme().unwrap_or_else(|| std::env::consts::OS.to_string());
    format!("{nom} ({})", std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nom_du_systeme() {
        assert_eq!(nom_linux("ID=ubuntu\nPRETTY_NAME=\"Ubuntu 24.04 LTS\"\n").as_deref(), Some("Ubuntu 24.04 LTS"));
        assert_eq!(nom_linux("ID=x"), None);
        assert!(infos_systeme().ends_with(&format!("({})", std::env::consts::ARCH)));
    }
}
