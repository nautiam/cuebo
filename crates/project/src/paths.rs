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

#[derive(Debug, PartialEq)]
enum WindowsAnchor {
    Local,
    /// `\\server\share`, lower-cased.
    Share(String),
    Device,
}

fn windows_anchor(path: &str) -> WindowsAnchor {
    let path = path.replace('/', "\\");
    let share = |rest: &str| {
        let mut parts = rest.split('\\');
        let server = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("");
        WindowsAnchor::Share(format!("{server}\\{share}").to_lowercase())
    };
    let Some(rest) = path.strip_prefix("\\\\") else {
        return WindowsAnchor::Local;
    };
    if let Some(verbatim) = rest.strip_prefix("?\\") {
        if verbatim.len() >= 2 && verbatim.as_bytes()[1] == b':' {
            return WindowsAnchor::Local;
        }
        return match verbatim.get(..4) {
            Some(prefix) if prefix.eq_ignore_ascii_case("UNC\\") => share(&verbatim[4..]),
            _ => WindowsAnchor::Device,
        };
    }
    if rest.starts_with(".\\") {
        return WindowsAnchor::Device;
    }
    share(rest)
}

// Touching `\\server\share` makes Windows log in to that server, so a project file from
// someone else could leak the user's credentials. Only the share the project itself is on,
// which the user opened on purpose, is followed.
fn may_probe_on_windows(project_dir: &str, media_path: &str) -> bool {
    match windows_anchor(media_path) {
        WindowsAnchor::Local => true,
        WindowsAnchor::Device => false,
        share => windows_anchor(project_dir) == share,
    }
}

fn is_plain_name(segment: &str) -> bool {
    let mut components = Path::new(segment).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

pub(crate) fn existing(project_dir: &Path, path: &str) -> Option<PathBuf> {
    if cfg!(windows) && !may_probe_on_windows(&project_dir.to_string_lossy(), path) {
        return None;
    }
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
            if let Some(found) = join_relative(project_dir, &spelling).filter(|p| p.exists()) {
                return Some(found);
            }
        }
    }
    existing(project_dir, &media.absolute_path)
}

fn join_relative(project_dir: &Path, relative: &str) -> Option<PathBuf> {
    let mut joined = project_dir.to_path_buf();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                joined.pop();
            }
            // On Windows a segment like `C:` would replace the whole path.
            name if is_plain_name(name) => joined.push(name),
            _ => return None,
        }
    }
    Some(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unc(share: &str) -> WindowsAnchor {
        WindowsAnchor::Share(share.to_string())
    }

    #[test]
    fn unc_and_device_paths_are_recognised() {
        assert_eq!(windows_anchor("\\\\nas\\music\\a.wav"), unc("nas\\music"));
        assert_eq!(windows_anchor("//nas/music/a.wav"), unc("nas\\music"));
        assert_eq!(
            windows_anchor("\\\\?\\UNC\\NAS\\Music\\a.wav"),
            unc("nas\\music")
        );
        assert_eq!(windows_anchor("\\\\nas"), unc("nas\\"));
        assert_eq!(windows_anchor("\\\\.\\pipe\\x"), WindowsAnchor::Device);
        assert_eq!(
            windows_anchor("\\\\?\\GLOBALROOT\\x"),
            WindowsAnchor::Device
        );
        for local in ["C:\\a.wav", "\\\\?\\C:\\a.wav", "/home/a.wav", "a.wav", ""] {
            assert_eq!(windows_anchor(local), WindowsAnchor::Local, "{local}");
        }
    }

    #[test]
    fn network_media_is_probed_only_from_a_project_on_the_same_share() {
        let media = "\\\\nas\\music\\a.wav";
        assert!(may_probe_on_windows("\\\\nas\\music\\show", media));
        assert!(may_probe_on_windows("\\\\NAS\\Music", media));
        assert!(!may_probe_on_windows("C:\\show", media));
        assert!(!may_probe_on_windows("\\\\nas\\other", media));
        assert!(!may_probe_on_windows("\\\\evil\\music", media));
        assert!(may_probe_on_windows("C:\\show", "D:\\a.wav"));
        assert!(!may_probe_on_windows("\\\\.\\pipe", "\\\\.\\pipe\\x"));
    }

    #[test]
    fn a_relative_segment_must_be_a_plain_name() {
        assert!(is_plain_name("Mở màn.wav"));
        assert!(!is_plain_name(""));
        assert!(!is_plain_name("."));
        assert!(!is_plain_name(".."));
        assert_eq!(is_plain_name("C:"), !cfg!(windows));
        assert_eq!(is_plain_name("C:secret.txt"), !cfg!(windows));
    }
}
