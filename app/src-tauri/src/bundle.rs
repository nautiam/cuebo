//! The installers' settings: which installers are built, what macOS tells the user before it
//! asks, what the Linux packages need, and where the Linux packages are built. Also that every
//! file of the repository can be checked out where they are built.

use std::collections::HashMap;

use serde_json::Value;

const CONF: &str = include_str!("../tauri.conf.json");
const INFO_PLIST: &str = include_str!("../Info.plist");
const ENTITLEMENTS: &str = include_str!("../Cuebo.entitlements");
const STRINGS_EN: &str = include_str!("../macos/en.lproj/InfoPlist.strings");
const STRINGS_VI: &str = include_str!("../macos/vi.lproj/InfoPlist.strings");
const RELEASE: &str = include_str!("../../../.github/workflows/release.yml");
const CI: &str = include_str!("../../../.github/workflows/ci.yml");
const README: &str = include_str!("../../../README.md");
const NOTICE: &str = include_str!("../../../NOTICE");

const PROMPTS: [&str; 3] = [
    "NSMicrophoneUsageDescription",
    "NSLocalNetworkUsageDescription",
    "NSDocumentsFolderUsageDescription",
];

fn conf() -> Value {
    serde_json::from_str(CONF).unwrap()
}

/// The `<string>` right after `<key>{key}</key>`.
fn plist_string<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let after = &plist[plist.find(&format!("<key>{key}</key>"))? + key.len() + 11..];
    let value = after.trim_start().strip_prefix("<string>")?;
    Some(&value[..value.find("</string>")?])
}

fn strings_file(text: &str) -> HashMap<&str, &str> {
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.trim().strip_suffix(';')?.split_once(" = ")?;
            Some((
                key.strip_prefix('"')?.strip_suffix('"')?,
                value.strip_prefix('"')?.strip_suffix('"')?,
            ))
        })
        .collect()
}

#[test]
fn macos_says_why_cuebo_asks_in_both_languages() {
    let en = strings_file(STRINGS_EN);
    let vi = strings_file(STRINGS_VI);
    for key in PROMPTS {
        let plist = plist_string(INFO_PLIST, key).unwrap_or_else(|| panic!("{key}"));
        assert!(!plist.trim().is_empty(), "{key}");
        assert_eq!(en.get(key), Some(&plist), "{key}");
        let translated = vi.get(key).unwrap_or_else(|| panic!("{key} in vi"));
        assert!(
            !translated.trim().is_empty() && translated != &plist,
            "{key} in vi"
        );
    }
    assert_eq!(en.len(), PROMPTS.len());
    assert_eq!(vi.len(), PROMPTS.len());
}

#[test]
fn the_macos_bundle_is_ad_hoc_signed_for_macos_11_with_the_audio_input() {
    let conf = conf();
    let macos = &conf["bundle"]["macOS"];
    assert_eq!(macos["minimumSystemVersion"], "11.0");
    // "-" is an ad-hoc signature: with none, Apple silicon calls a downloaded app damaged.
    assert_eq!(macos["signingIdentity"], "-");
    assert_eq!(macos["entitlements"], "Cuebo.entitlements");
    let audio_input = "<key>com.apple.security.device.audio-input</key>";
    let after = &ENTITLEMENTS[ENTITLEMENTS.find(audio_input).unwrap() + audio_input.len()..];
    assert!(after.trim_start().starts_with("<true/>"));
    for language in ["en", "vi"] {
        assert_eq!(
            macos["files"][format!("Resources/{language}.lproj/InfoPlist.strings")],
            format!("macos/{language}.lproj/InfoPlist.strings")
        );
    }
}

#[test]
fn no_appimage_is_built_or_uploaded() {
    // An AppImage bundles LGPL libraries whose source would have to ship with it. A --bundles
    // flag in a workflow would override this list.
    let conf = conf();
    let targets: Vec<&str> = conf["bundle"]["targets"]
        .as_array()
        .expect("bundle.targets is a list, not \"all\"")
        .iter()
        .map(|target| target.as_str().unwrap())
        .collect();
    assert_eq!(targets, ["deb", "rpm", "nsis", "msi", "app", "dmg"]);
    for (name, workflow) in [("release.yml", RELEASE), ("ci.yml", CI)] {
        assert!(!workflow.to_lowercase().contains("appimage"), "{name}");
        assert!(!workflow.contains("--bundles"), "{name}");
    }
}

#[test]
fn the_linux_packages_need_alsa() {
    let conf = conf();
    let linux = &conf["bundle"]["linux"];
    let depends = |format: &str| -> Vec<String> {
        linux[format]["depends"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one.as_str().unwrap().to_string())
            .collect()
    };
    assert!(depends("deb").contains(&"libasound2".to_string()));
    assert!(depends("rpm").contains(&"alsa-lib".to_string()));
}

#[test]
fn the_linux_packages_teach_the_system_the_type_of_a_cuebo_file() {
    // The deb and rpm write the type into the .desktop file only; the system learns which
    // files have it from the shared MIME XML.
    let conf = conf();
    let association = &conf["bundle"]["fileAssociations"][0];
    assert_eq!(association["ext"], serde_json::json!(["cuebo"]));
    let mime = association["mimeType"].as_str().unwrap();
    let xml = include_str!("../linux/cuebo.xml");
    assert!(xml.contains(&format!("<mime-type type=\"{mime}\">")));
    assert!(xml.contains("<glob pattern=\"*.cuebo\"/>"));
    for format in ["deb", "rpm"] {
        assert_eq!(
            conf["bundle"]["linux"][format]["files"]["/usr/share/mime/packages/cuebo.xml"],
            "linux/cuebo.xml",
            "{format}"
        );
        for script in ["postInstallScript", "postRemoveScript"] {
            assert_eq!(
                conf["bundle"]["linux"][format][script], "linux/refresh-file-types.sh",
                "{format} {script}"
            );
        }
    }
    let script = include_str!("../linux/refresh-file-types.sh");
    assert!(script.contains("update-mime-database /usr/share/mime || true"));
    assert!(script.contains("update-desktop-database -q /usr/share/applications || true"));
}

#[test]
fn the_windows_uninstaller_looks_after_the_type_the_installer_registers() {
    let conf = conf();
    assert_eq!(
        conf["bundle"]["windows"]["nsis"]["installerHooks"],
        "windows/installer-hooks.nsh"
    );
    let association = &conf["bundle"]["fileAssociations"][0];
    let ext = association["ext"][0].as_str().unwrap();
    let name = association["name"].as_str().unwrap();
    let hooks = include_str!("../windows/installer-hooks.nsh");
    assert!(hooks.contains(&format!("!define CUEBO_EXT \"Software\\Classes\\.{ext}\"")));
    assert!(hooks.contains(&format!("!define CUEBO_TYPE \"{name}\"")));
}

#[test]
fn the_packages_describe_cuebo_as_the_readme_does() {
    // Without one the deb says "(none)".
    let long = conf()["bundle"]["longDescription"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let readme = README.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(!long.is_empty() && readme.contains(&long), "{long:?}");
}

#[test]
fn the_installers_name_the_copyright_holder_of_the_notice() {
    // Unset, the publisher is the identifier's second word: "github" in Windows' list of apps.
    let conf = conf();
    let copyright = conf["bundle"]["copyright"].as_str().unwrap_or_default();
    let publisher = conf["bundle"]["publisher"].as_str().unwrap_or_default();
    assert!(
        NOTICE.lines().any(|line| line == copyright),
        "{copyright:?}"
    );
    assert!(
        !publisher.is_empty() && copyright.ends_with(&format!(" {publisher}")),
        "{publisher:?}"
    );
}

#[test]
fn every_png_icon_is_named_for_its_size() {
    // The deb files a PNG under hicolor/<width>x<height>, and a "@2x" one under a folder no
    // icon theme reads.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for icon in conf()["bundle"]["icon"].as_array().unwrap() {
        let path = icon.as_str().unwrap();
        let Some(name) = path
            .strip_prefix("icons/")
            .and_then(|n| n.strip_suffix(".png"))
        else {
            continue;
        };
        let png = std::fs::read(dir.join(path)).unwrap();
        let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        assert_eq!(name, format!("{}x{}", side(16), side(20)), "{path}");
    }
}

#[test]
fn the_linux_builds_run_on_the_oldest_ubuntu_they_support() {
    // A binary needs at least the glibc of the machine that built it.
    for (name, workflow, builds) in [("release.yml", RELEASE, 1), ("ci.yml", CI, 2)] {
        let lines: Vec<&str> = workflow.lines().map(str::trim).collect();
        let runners: Vec<&str> = lines
            .windows(2)
            .filter(|pair| pair[1] == "target: x86_64-unknown-linux-gnu")
            .map(|pair| pair[0])
            .collect();
        assert_eq!(runners, vec!["- os: ubuntu-22.04"; builds], "{name}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn every_version_agrees_with_tauri_conf() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let version = conf()["version"].as_str().unwrap().to_string();
    let run = std::process::Command::new("bash")
        .arg("scripts/check-version.sh")
        .arg(format!("v{version}"))
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

/// Windows cannot make a file or folder by such a name, whatever follows the first dot.
fn windows_refuses(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|digit| {
                matches!(
                    digit,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    device
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"|?*\\".contains(c))
}

#[test]
fn windows_refuses_its_device_names_and_marks() {
    for name in [
        "aux.rs",
        "AUX",
        "con.txt",
        "nul.tar.gz",
        "COM1.log",
        "lpt9",
        "com²",
        "a:b",
        "x.",
    ] {
        assert!(windows_refuses(name), "{name}");
    }
    for name in [
        "aux_slots.rs",
        "auxiliary",
        "console.rs",
        "COM10",
        "com0",
        "lpt",
        "a.b",
    ] {
        assert!(!windows_refuses(name), "{name}");
    }
}

#[test]
fn every_file_checks_out_on_windows() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Ok(listed) = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
    else {
        eprintln!("skipped: no git");
        return;
    };
    if !listed.status.success() {
        eprintln!("skipped: not a git checkout");
        return;
    }
    let refused: Vec<String> = String::from_utf8_lossy(&listed.stdout)
        .split('\0')
        .filter(|path| path.split('/').any(windows_refuses))
        .map(String::from)
        .collect();
    assert!(refused.is_empty(), "{refused:?}");
}
