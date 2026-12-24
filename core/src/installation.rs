//! Locate Steam libraries without assuming Steam and the game share a drive.
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Component, Path, PathBuf},
};

const PREFERENCE: &str = "game-folder.json";
const JAR: &str = "desktop-1.0.jar";

pub fn valid(path: &Path) -> bool {
    path.is_absolute() && path.join(JAR).is_file()
}

fn normalize(path: &Path) -> Option<PathBuf> {
    [
        path.to_owned(),
        path.join("SlayTheSpire.app/Contents/Resources"),
        path.join("Contents/Resources"),
    ]
    .into_iter()
    .find(|p| valid(p))
}

pub fn override_path() -> Option<PathBuf> {
    env::var_os("CAMPFIRE_GAME_PATH").map(PathBuf::from)
}

pub fn remember(root: &Path, choice: &Path) -> Result<PathBuf> {
    ensure!(
        override_path().is_none(),
        "Remove CAMPFIRE_GAME_PATH and restart Campfire before choosing a folder."
    );
    save_choice(root, choice)
}
fn save_choice(root: &Path, choice: &Path) -> Result<PathBuf> {
    let game = normalize(choice)
        .context("Choose the Slay the Spire folder containing desktop-1.0.jar.")?;
    fs::write(root.join(PREFERENCE), serde_json::to_vec(&game)?)
        .context("Could not remember the game folder")?;
    Ok(game)
}

pub fn discover(root: &Path) -> Option<PathBuf> {
    resolve(root, override_path(), steam_roots)
}
fn resolve(
    root: &Path,
    override_dir: Option<PathBuf>,
    roots: impl FnOnce() -> Vec<PathBuf>,
) -> Option<PathBuf> {
    if let Some(value) = override_dir {
        return normalize(&value);
    }
    saved(root).or_else(|| roots().iter().find_map(|steam| from_steam(steam)))
}

fn saved(root: &Path) -> Option<PathBuf> {
    let path: PathBuf = serde_json::from_slice(&fs::read(root.join(PREFERENCE)).ok()?).ok()?;
    normalize(&path)
}

#[cfg(not(windows))]
fn steam_roots() -> Vec<PathBuf> {
    env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support/Steam"))
        .into_iter()
        .collect()
}

#[cfg(windows)]
fn steam_roots() -> Vec<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::System::Registry::*;
    fn query(hive: HKEY, key: &str, name: &str, flags: u32) -> Option<PathBuf> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut value = vec![0u16; 32768];
        let mut size = (value.len() * 2) as u32;
        // RegGetValueW takes a byte capacity and returns a terminated UTF-16 string.
        let result = unsafe {
            RegGetValueW(
                hive,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ | flags,
                null_mut(),
                value.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if result != 0 {
            return None;
        }
        let end = value.iter().position(|c| *c == 0)?;
        Some(PathBuf::from(OsString::from_wide(&value[..end])))
    }
    let key = r"Software\Valve\Steam";
    let mut roots = vec![];
    for path in [
        query(HKEY_CURRENT_USER, key, "SteamPath", 0),
        query(
            HKEY_LOCAL_MACHINE,
            key,
            "InstallPath",
            RRF_SUBKEY_WOW6432KEY,
        ),
        query(
            HKEY_LOCAL_MACHINE,
            key,
            "InstallPath",
            RRF_SUBKEY_WOW6464KEY,
        ),
        env::var_os("ProgramFiles(x86)").map(|v| PathBuf::from(v).join("Steam")),
    ]
    .into_iter()
    .flatten()
    {
        if path.is_absolute() && !roots.contains(&path) {
            roots.push(path)
        }
    }
    roots
}

// Steam KeyValues files use quoted keys and values, braces, and escaped backslashes.
// Keep the object path so numeric app entries cannot be mistaken for libraries.
fn fields(text: &str) -> Vec<(Vec<String>, String)> {
    let mut chars = text.chars().peekable();
    let mut stack = vec![];
    let mut key = None;
    let mut entries = vec![];
    while let Some(ch) = chars.next() {
        match ch {
            '/' if chars.peek() == Some(&'/') => {
                chars.by_ref().take_while(|c| *c != '\n').for_each(drop);
            }
            '{' => {
                if let Some(k) = key.take() {
                    stack.push(k)
                } else {
                    return vec![];
                }
            }
            '}' => {
                if stack.pop().is_none() || key.is_some() {
                    return vec![];
                }
            }
            '"' => {
                let mut word = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('\\' | '"')) => {
                            word.push(chars.next().unwrap())
                        }
                        Some(c) => word.push(c),
                        None => return vec![],
                    }
                }
                if let Some(k) = key.take() {
                    stack.push(k);
                    entries.push((stack.clone(), word));
                    stack.pop();
                } else {
                    key = Some(word.to_ascii_lowercase())
                }
            }
            c if c.is_whitespace() || c == '\u{feff}' => (),
            _ => return vec![],
        }
    }
    if stack.is_empty() && key.is_none() {
        entries
    } else {
        vec![]
    }
}

fn libraries(text: &str) -> Vec<PathBuf> {
    fields(text)
        .into_iter()
        .filter_map(|(key, value)| match key.as_slice() {
            [root, index, rest @ ..]
                if root == "libraryfolders"
                    && index.parse::<usize>().is_ok()
                    && (rest.is_empty() || rest == ["path"]) =>
            {
                Some(PathBuf::from(value))
            }
            _ => None,
        })
        .collect()
}

fn manifest(apps: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(apps.join("appmanifest_646570.acf")).ok()?;
    let fields = fields(&text);
    let field = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| k == &["appstate", key])
            .map(|(_, v)| v.as_str())
    };
    if field("appid").is_some_and(|id| id != "646570") {
        return None;
    }
    let dir = Path::new(field("installdir")?);
    if !matches!(
        dir.components().collect::<Vec<_>>().as_slice(),
        [Component::Normal(_)]
    ) {
        return None;
    }
    normalize(&apps.join("common").join(dir))
}

fn from_steam(steam: &Path) -> Option<PathBuf> {
    let apps = steam.join("steamapps");
    let mut folders = vec![apps.clone()];
    if let Ok(text) = fs::read_to_string(apps.join("libraryfolders.vdf")) {
        for root in libraries(&text) {
            let path = root.join("steamapps");
            if path.is_absolute() && !folders.contains(&path) {
                folders.push(path)
            }
        }
    }
    folders
        .iter()
        .find_map(|apps| manifest(apps))
        .or_else(|| normalize(&apps.join("common/SlayTheSpire")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::temp;
    fn game(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(JAR), b"fixture").unwrap();
    }
    #[test]
    fn escaped_drive_paths_and_legacy_libraries() {
        let text = r#""libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" "apps" {"646570" "42"} }
            "1" {"path" "D:\\Steam Library"} "2" "E:\\Games" }"#;
        assert_eq!(
            libraries(text),
            [
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\Steam Library"),
                PathBuf::from(r"E:\Games")
            ]
        );
    }
    #[test]
    fn moved_install_and_precedence() {
        let t = temp();
        let steam = t.0.join("C/Steam");
        let library = t.0.join("D/Steam Library");
        let apps = library.join("steamapps");
        let other = apps.join("common/Spire Custom");
        game(&other);
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!(
                r#""LibraryFolders" {{ "1" {{ "path" {} }} }}"#,
                serde_json::to_string(&library).unwrap()
            ),
        )
        .unwrap();
        fs::write(
            apps.join("appmanifest_646570.acf"),
            r#""AppState" { "appid" "646570" "installdir" "Spire Custom" }"#,
        )
        .unwrap();
        let roots = || vec![steam.clone()];
        assert_eq!(resolve(&t.0, None, roots), Some(other.clone()));
        let manual = t.0.join("Manual/SlayTheSpire");
        let resources = manual.join("SlayTheSpire.app/Contents/Resources");
        game(&resources);
        assert_eq!(save_choice(&t.0, &manual).unwrap(), resources);
        assert!(save_choice(&t.0, &library).is_err());
        assert_eq!(resolve(&t.0, None, roots), Some(resources.clone()));
        assert_eq!(
            resolve(&t.0, Some(other.clone()), roots),
            Some(other.clone())
        );
        fs::remove_file(resources.join(JAR)).unwrap();
        assert_eq!(resolve(&t.0, None, roots), Some(other));
        fs::write(
            apps.join("appmanifest_646570.acf"),
            r#""AppState" { "installdir" "../Manual" }"#,
        )
        .unwrap();
        assert!(resolve(&t.0, None, roots).is_none());
        fs::write(t.0.join(PREFERENCE), b"not json").unwrap();
        assert!(saved(&t.0).is_none());
    }
    #[test]
    fn fresh_install_waits_for_first_save() {
        let t = temp();
        let dir = t.0.join("steamapps/common/SlayTheSpire");
        game(&dir);
        let mut store = crate::Store::open(t.0.join("archive"), from_steam(&t.0)).unwrap();
        assert_eq!(store.scan().unwrap(), 0);
        assert!(!dir.join("saves").exists());
    }
}
