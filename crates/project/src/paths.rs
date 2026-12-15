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

fn is_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\'
}

// Deny by default: only a drive path is local, only a well-formed `\\server\share` is a
// share, and every other spelling (`\\.\`, `\??\`, `\\?\GLOBALROOT`, relative) is refused.
fn windows_anchor(path: &str) -> WindowsAnchor {
    let path = path.replace('/', "\\");
    if is_drive_path(&path) {
        return WindowsAnchor::Local;
    }
    let share = |rest: &str| {
        let mut parts = rest.split('\\');
        match (parts.next(), parts.next()) {
            (Some(server), Some(share))
                if !server.is_empty() && !share.is_empty() && server != "." && server != "?" =>
            {
                WindowsAnchor::Share(format!("{server}\\{share}").to_lowercase())
            }
            _ => WindowsAnchor::Device,
        }
    };
    let Some(rest) = path.strip_prefix("\\\\") else {
        return WindowsAnchor::Device;
    };
    match rest.strip_prefix("?\\") {
        Some(verbatim) if is_drive_path(verbatim) => WindowsAnchor::Local,
        Some(verbatim) => match verbatim.get(..4) {
            Some(prefix) if prefix.eq_ignore_ascii_case("UNC\\") => share(&verbatim[4..]),
            _ => WindowsAnchor::Device,
        },
        None => share(rest),
    }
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

// Second opinion from the standard library's own parser, so the two cannot disagree.
#[cfg(windows)]
fn std_sees_drive_or_share(path: &str) -> bool {
    use std::path::Prefix;

    match Path::new(path).components().next() {
        Some(Component::Prefix(prefix)) => matches!(
            prefix.kind(),
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) | Prefix::UNC(..) | Prefix::VerbatimUNC(..)
        ),
        _ => false,
    }
}

#[cfg(not(windows))]
fn std_sees_drive_or_share(_path: &str) -> bool {
    true
}

fn is_plain_name(segment: &str) -> bool {
    let mut components = Path::new(segment).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

pub(crate) fn existing(project_dir: &Path, path: &str) -> Option<PathBuf> {
    if cfg!(windows)
        && !(may_probe_on_windows(&project_dir.to_string_lossy(), path)
            && std_sees_drive_or_share(path))
    {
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
        for local in [
            "C:\\a.wav",
            "c:/show/a.wav",
            "\\\\?\\C:\\a.wav",
            "//?/D:/a.wav",
        ] {
            assert_eq!(windows_anchor(local), WindowsAnchor::Local, "{local}");
        }
    }

    #[test]
    fn anything_that_is_not_a_drive_path_or_a_share_is_refused() {
        for odd in [
            "\\\\.\\pipe\\x",
            "\\\\?\\GLOBALROOT\\Device\\Mup\\evil\\share\\a.wav",
            "\\??\\UNC\\evil\\share\\a.wav",
            "\\??\\C:\\a.wav",
            "\\evil\\share\\a.wav",
            "\\\\nas",
            "\\\\\\share\\a.wav",
            "\\\\?\\UNC\\\\share\\a.wav",
            "/home/a.wav",
            "C:a.wav",
            "C:",
            "1:\\a.wav",
            "a.wav",
            " \\\\evil\\share\\a.wav",
            "",
        ] {
            assert_eq!(windows_anchor(odd), WindowsAnchor::Device, "{odd}");
            assert!(!may_probe_on_windows("C:\\show", odd), "{odd}");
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
