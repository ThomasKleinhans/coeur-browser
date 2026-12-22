//! Reads the favourites of other browsers installed for this Windows user.
//! Files are only read, never locked or changed, and nothing else is opened.
//! Their content is untrusted: sizes, depth and addresses are bounded.
use crate::core::{Bookmark, clean_label, safe_url};
use serde_json::Value;
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 64 << 20;
const MAX_DEPTH: usize = 32;
const LONGEST_URL: usize = 2048;

/// Where Chromium browsers keep their profiles, below a base folder.
const CHROMIUM: [(&str, &str, &str); 7] = [
    ("Google Chrome", "LOCALAPPDATA", "Google/Chrome/User Data"),
    ("Microsoft Edge", "LOCALAPPDATA", "Microsoft/Edge/User Data"),
    (
        "Brave",
        "LOCALAPPDATA",
        "BraveSoftware/Brave-Browser/User Data",
    ),
    ("Vivaldi", "LOCALAPPDATA", "Vivaldi/User Data"),
    ("Chromium", "LOCALAPPDATA", "Chromium/User Data"),
    ("Opera", "APPDATA", "Opera Software/Opera Stable"),
    ("Opera GX", "APPDATA", "Opera Software/Opera GX Stable"),
];
const FIREFOX: [(&str, &str, &str); 4] = [
    ("Firefox", "APPDATA", "Mozilla/Firefox/Profiles"),
    ("Zen", "APPDATA", "zen/Profiles"),
    ("LibreWolf", "APPDATA", "librewolf/Profiles"),
    ("Waterfox", "APPDATA", "Waterfox/Profiles"),
];

/// Favourites that can be imported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    pub browser: &'static str,
    /// Name of the profile when the browser has several.
    pub profile: String,
    files: Vec<PathBuf>,
}

impl Source {
    pub fn name(&self) -> String {
        if self.profile.is_empty() {
            self.browser.to_owned()
        } else {
            format!("{} · {}", self.browser, self.profile)
        }
    }

    /// None when no file could be understood.
    pub fn read(&self) -> Option<Vec<Bookmark>> {
        let mut found = Vec::new();
        let mut understood = false;
        for file in &self.files {
            if let Some(tree) = read_tree(file) {
                understood = true;
                collect(&tree, "", 0, &mut found);
            }
        }
        understood.then_some(found)
    }
}

/// Looks for profiles that hold a favourites file.
pub fn sources() -> Vec<Source> {
    sources_in(|name| env::var_os(name).map(PathBuf::from))
}

fn sources_in(base: impl Fn(&str) -> Option<PathBuf>) -> Vec<Source> {
    let mut found = Vec::new();
    for (browser, variable, path) in CHROMIUM {
        let Some(root) = base(variable).map(|b| b.join(path)) else {
            continue;
        };
        let names = profile_names(&root);
        let mut group: Vec<Source> = folders(&root)
            .into_iter()
            .chain([root])
            .filter_map(|folder| {
                // Signed-in accounts have a file of their own.
                let files: Vec<_> = ["Bookmarks", "AccountBookmarks"]
                    .map(|name| folder.join(name))
                    .into_iter()
                    .filter(|file| file.is_file())
                    .collect();
                let id = folder.file_name()?.to_string_lossy().into_owned();
                let shown = names.as_ref().and_then(|n| n[&id]["name"].as_str());
                (!files.is_empty()).then(|| Source {
                    browser,
                    profile: clean_label(shown.unwrap_or(&id), 40),
                    files,
                })
            })
            .collect();
        name_only_several(&mut group);
        found.extend(group);
    }
    for (browser, variable, path) in FIREFOX {
        let Some(root) = base(variable).map(|b| b.join(path)) else {
            continue;
        };
        let mut group: Vec<Source> = folders(&root)
            .into_iter()
            .filter_map(|folder| {
                let latest = latest_backup(&folder.join("bookmarkbackups"))?;
                let id = folder.file_name()?.to_string_lossy().into_owned();
                // Folders are named "random.name".
                let shown = id.split_once('.').map_or(id.as_str(), |(_, name)| name);
                Some(Source {
                    browser,
                    profile: clean_label(shown, 40),
                    files: vec![latest],
                })
            })
            .collect();
        name_only_several(&mut group);
        found.extend(group);
    }
    found
}

fn name_only_several(group: &mut [Source]) {
    if let [only] = group {
        only.profile.clear();
    }
}

fn folders(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

fn profile_names(root: &Path) -> Option<Value> {
    let state: Value = serde_json::from_slice(&read_file(&root.join("Local State"))?).ok()?;
    Some(state["profile"]["info_cache"].clone())
}

/// Firefox keeps its favourites in a database, and a daily copy as JSON.
fn latest_backup(folder: &Path) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.ends_with(".jsonlz4") || name.ends_with(".json")
        })
        .max_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok())
        .map(|entry| entry.path())
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path).ok()?;
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_FILE).then_some(bytes)
}

fn read_tree(path: &Path) -> Option<Value> {
    let bytes = read_file(path)?;
    let bytes = match bytes.strip_prefix(b"mozLz40\0") {
        Some(packed) => unpack(packed)?,
        None => bytes,
    };
    let tree: Value = serde_json::from_slice(&bytes).ok()?;
    // Chromium has named roots, Firefox a single one.
    match tree.get("roots").and_then(Value::as_object) {
        Some(roots) => {
            let known = ["bookmark_bar", "other", "synced"];
            let first = known.iter().filter_map(|name| roots.get(*name));
            let others = roots
                .iter()
                .filter(|(name, _)| !known.contains(&name.as_str()));
            Some(first.chain(others.map(|(_, root)| root)).cloned().collect())
        }
        None => tree.get("children").cloned(),
    }
}

/// One LZ4 block after its length. The format is fixed by Firefox.
fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    let (length, mut rest) = packed.split_first_chunk::<4>()?;
    let length = u32::from_le_bytes(*length) as usize;
    if length as u64 > MAX_FILE {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    let take = |rest: &mut &[u8], count: usize| {
        let (head, tail) = rest.split_at_checked(count)?;
        *rest = tail;
        Some(head.to_vec())
    };
    let extend = |rest: &mut &[u8], nibble: u8| {
        let mut size = usize::from(nibble);
        if nibble == 15 {
            loop {
                let more = take(rest, 1)?[0];
                size += usize::from(more);
                if more != 255 {
                    break;
                }
            }
        }
        Some(size)
    };
    loop {
        let token = take(&mut rest, 1)?[0];
        let literals = extend(&mut rest, token >> 4)?;
        out.extend(take(&mut rest, literals)?);
        if rest.is_empty() {
            break;
        }
        let offset = take(&mut rest, 2)?;
        let offset = usize::from(u16::from_le_bytes([offset[0], offset[1]]));
        let size = extend(&mut rest, token & 15)? + 4;
        if offset == 0 || offset > out.len() || out.len() + size > length {
            return None;
        }
        // The copy may overlap what it writes.
        for _ in 0..size {
            out.push(out[out.len() - offset]);
        }
    }
    (out.len() == length).then_some(out)
}

/// `folder` is the path below the roots, whose own names mean nothing here.
fn collect(nodes: &Value, folder: &str, depth: usize, found: &mut Vec<Bookmark>) {
    if depth > MAX_DEPTH {
        return;
    }
    for node in nodes.as_array().into_iter().flatten() {
        let text = |name: &str| node[name].as_str().unwrap_or_default();
        // Chromium says "name" and "url", Firefox "title" and "uri".
        let name = clean_label(&format!("{}{}", text("name"), text("title")), 256);
        if node["children"].is_array() {
            // Tags list again pages that are already in a folder.
            if text("root") == "tagsFolder" {
                continue;
            }
            let path = match (depth, folder) {
                (0, _) => String::new(),
                (_, "") => name,
                _ => format!("{folder} / {name}"),
            };
            collect(&node["children"], &clean_label(&path, 80), depth + 1, found);
            continue;
        }
        let url = format!("{}{}", text("url"), text("uri"));
        if url.len() <= LONGEST_URL && safe_url(&url) {
            found.push(Bookmark {
                url,
                title: name,
                folder: folder.to_owned(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Vec<(String, String, String)> {
        let path = env::temp_dir().join(format!(
            "coeur-import-{}-{}",
            std::process::id(),
            json.len()
        ));
        fs::write(&path, json).unwrap();
        let source = Source {
            browser: "Test",
            profile: String::new(),
            files: vec![path.clone()],
        };
        let found = source.read().unwrap();
        fs::remove_file(path).unwrap();
        found
            .into_iter()
            .map(|b| (b.folder, b.title, b.url))
            .collect()
    }

    fn entry(folder: &str, title: &str, url: &str) -> (String, String, String) {
        (folder.into(), title.into(), url.into())
    }

    #[test]
    fn chromium_favourites_keep_their_folders_and_unsafe_ones_are_left_out() {
        let found = read(
            r#"{"roots":{"other":{"children":[{"name":"Last","type":"url","url":"https://c.example/"}],"name":"Other"},
            "bookmark_bar":{"name":"Bar","children":[
              {"name":"One","type":"url","url":"https://a.example/"},
              {"name":"Script","type":"url","url":"javascript:alert(1)"},
              {"name":"File","type":"url","url":"file:///C:/x"},
              {"name":"Work","children":[{"name":"Rust","children":[{"name":"Two","url":"http://b.example/"}]}]}]},
            "sync_transaction_version":"1"},"version":1}"#,
        );
        assert_eq!(
            found,
            [
                entry("", "One", "https://a.example/"),
                entry("Work / Rust", "Two", "http://b.example/"),
                entry("", "Last", "https://c.example/"),
            ]
        );
    }

    #[test]
    fn firefox_favourites_are_read_without_their_tags() {
        let found = read(
            r#"{"title":"","children":[
            {"title":"toolbar","root":"toolbarFolder","children":[
              {"title":"One","uri":"https://a.example/"},{"title":"News","children":[{"title":"Two","uri":"https://b.example/"}]}]},
            {"title":"tags","root":"tagsFolder","children":[{"title":"x","children":[{"title":"One","uri":"https://a.example/"}]}]}]}"#,
        );
        assert_eq!(
            found,
            [
                entry("", "One", "https://a.example/"),
                entry("News", "Two", "https://b.example/"),
            ]
        );
    }

    #[test]
    fn packed_files_unpack_and_damaged_ones_are_refused() {
        // "abcabcabcabc!": three letters, then nine copied from three back.
        let packed = [13, 0, 0, 0, 0x35, b'a', b'b', b'c', 3, 0, 0x10, b'!'];
        assert_eq!(unpack(&packed).unwrap(), b"abcabcabcabc!");
        for end in 0..packed.len() {
            assert_eq!(unpack(&packed[..end]), None, "cut at {end}");
        }
        let mut far = packed;
        far[8] = 9;
        assert_eq!(unpack(&far), None);
        assert_eq!(unpack(&[255; 40]), None);
    }

    #[test]
    fn profiles_are_named_only_when_there_are_several() {
        let root = env::temp_dir().join(format!("coeur-sources-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("Google/Chrome/User Data/Default/Bookmarks", "{}");
        write("Google/Chrome/User Data/Profile 1/Bookmarks", "{}");
        write(
            "Google/Chrome/User Data/Local State",
            r#"{"profile":{"info_cache":{"Default":{"name":"Home"}}}}"#,
        );
        write("Google/Chrome/User Data/Crashpad/other", "");
        write("zen/Profiles/abc.Default/bookmarkbackups/b.jsonlz4", "");
        let names: Vec<_> = sources_in(|_| Some(root.clone()))
            .iter()
            .map(Source::name)
            .collect();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            names,
            ["Google Chrome · Home", "Google Chrome · Profile 1", "Zen"]
        );
    }
}
