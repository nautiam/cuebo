use std::path::{Component, Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::MediaRef;

/// `target` as seen from `base_dir`, with `/` separators. `None` when they share no root
/// (different Windows drives).
pub fn relative_to(base_dir: &Path, target: &Path) -> Option<String> {
    let base: Vec<Component> = base_dir.components().collect();
    let target: Vec<Component> = target.components().collect();
    let is_anchor = |c: &&Component| matches!(c, Component::Prefix(_) | Component::RootDir);
    if !base
        .iter()
        .take_while(is_anchor)
        .eq(target.iter().take_while(is_anchor))
    {
        return None;
    }
    let common = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = vec![".."; base.len() - common];
    for component in &target[common..] {
        parts.push(component.as_os_str().to_str()?);
    }
    Some(parts.join("/"))
}

// macOS tools tend to store names decomposed (NFD), others composed (NFC); a project moved
// between systems may spell a name one way while the disk has the other.
fn spellings(text: &str) -> [String; 3] {
    [text.to_string(), text.nfc().collect(), text.nfd().collect()]
}

pub(crate) fn existing(path: &str) -> Option<PathBuf> {
    spellings(path)
        .into_iter()
        .map(PathBuf::from)
        .find(|candidate| candidate.exists())
}

/// Where the media is now: next to the project first, then at its last known absolute path.
pub fn resolve_media(project_dir: &Path, media: &MediaRef) -> Option<PathBuf> {
    if let Some(relative) = &media.relative_path {
        // Projects saved by hand or by other tools on Windows may use `\`.
        for spelling in spellings(&relative.replace('\\', "/")) {
            let mut candidate = project_dir.to_path_buf();
            for part in spelling.split('/') {
                match part {
                    "" | "." => {}
                    ".." => {
                        candidate.pop();
                    }
                    name => candidate.push(name),
                }
            }
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    existing(&media.absolute_path)
}
