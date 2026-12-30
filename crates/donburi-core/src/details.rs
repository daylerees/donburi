//! What a listing shows about a package: its name, summary, licence and pictures.
//!
//! These are edits to the package's own `donburi.toml`. Its comments and layout are kept, and
//! nothing is saved that the checker would refuse.

use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use toml_edit::{Array, DocumentMut, InlineTable, Item, Value, value};

use crate::{
    check::{self, Severity},
    manifest::{Manifest, Preview},
    privacy,
    store::{Doing, Env, Error, ORIGINAL, Paths, Result, Store, exists},
    switch::Switcher,
};

/// Where pictures added here are kept in the package.
pub(crate) const FOLDER: &str = "previews";
const MAX_PICTURE: u64 = 20 * 1024 * 1024;
/// Licences offered as a quick choice, with what each means in a few words.
pub const LICENSES: [(&str, &str); 4] = [
    ("MIT", "others may do anything, with credit"),
    ("GPL-3.0-or-later", "changed versions must stay free too"),
    ("CC-BY-4.0", "for art and text, with credit"),
    ("CC0-1.0", "no conditions"),
];

/// The details that can be edited. An empty text removes an optional one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub name: String,
    pub version: String,
    pub summary: String,
    pub authors: Vec<String>,
    pub license: String,
    pub tags: Vec<String>,
    pub homepage: String,
    pub repository: String,
}

impl Details {
    pub fn of(env: &Env) -> Self {
        Self::from(&env.manifest)
    }

    pub(crate) fn from(manifest: &Manifest) -> Self {
        let p = &manifest.package;
        Details {
            name: p.name.clone(),
            version: p.version.clone(),
            summary: p.summary.clone(),
            authors: p.authors.clone(),
            license: p.license.clone().unwrap_or_default(),
            tags: p.tags.clone(),
            homepage: p.homepage.clone().unwrap_or_default(),
            repository: p.repository.clone().unwrap_or_default(),
        }
    }
}

/// Words separated by commas, as people type lists.
pub fn split(text: &str) -> Vec<String> {
    text.split(',')
        .map(line)
        .filter(|w| !w.is_empty())
        .collect()
}

/// One line without spare spaces or control characters.
fn line(text: &str) -> String {
    let text = text.replace(char::is_control, " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What is still needed before the package can be listed publicly.
pub fn missing(env: &Env) -> Vec<String> {
    let dir = env.dir.join("package");
    check::check_manifest(&env.manifest, &dir, true)
        .iter()
        .filter(|p| p.severity == Severity::Error)
        .map(|p| match p.at.as_str() {
            "package.previews" => "A picture".into(),
            "package.license" => "A licence".into(),
            "package.authors" => "The name of an author".into(),
            _ => p.to_string(),
        })
        .collect()
}

/// Changes a value and keeps the comment beside it.
fn put(item: &mut Item, new: impl Into<Value>) {
    let mut new = new.into();
    if let Some(old) = item.as_value() {
        *new.decor_mut() = old.decor().clone();
    }
    *item = Item::Value(new);
}

/// Edits `donburi.toml`. The new text replaces the old only when the checker accepts it.
fn edit(store: &Store, env: &Env, change: impl FnOnce(&mut Item)) -> Result<Env> {
    let _lock = Switcher::open(store.clone())?;
    let dir = env.dir.join("package");
    // Updates need to know what the user changed.
    let (file, original) = (dir.join("donburi.toml"), env.dir.join(ORIGINAL));
    let before = fs::read_to_string(&file).doing("read", &file)?;
    edit_file(&dir, change)?;
    if !exists(&original) {
        fs::write(&original, before).doing("write", &original)?;
    }
    store.load(env.id())
}

fn edit_file(dir: &Path, change: impl FnOnce(&mut Item)) -> Result<()> {
    let file = dir.join("donburi.toml");
    let text = fs::read_to_string(&file).doing("read", &file)?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e| Error::new(format!("cannot read donburi.toml: {e}")))?;
    change(&mut doc["package"]);
    let text = doc.to_string();
    let manifest: Manifest =
        toml::from_str(&text).map_err(|e| Error::new(format!("this cannot be saved: {e}")))?;
    let errors: Vec<_> = check::check_manifest(&manifest, dir, false)
        .iter()
        .filter(|p| p.severity == Severity::Error)
        .map(ToString::to_string)
        .collect();
    if !errors.is_empty() {
        return Err(Error::new(format!(
            "this cannot be saved:\n{}",
            errors.join("\n")
        )));
    }
    let new = dir.join(".donburi.toml.new");
    fs::write(&new, text).doing("write", &new)?;
    fs::rename(&new, &file).doing("replace", &file)
}

/// Saves the details, and the descriptions of pictures by file name.
pub fn save(store: &Store, env: &Env, to: &Details, alts: &[(String, String)]) -> Result<Env> {
    for (what, text) in [("name", &to.name), ("summary", &to.summary)] {
        if line(text).is_empty() {
            return Err(Error::new(format!("the {what} cannot be empty")));
        }
    }
    let mut pictures = env.manifest.package.previews.clone();
    for (file, alt) in alts {
        if let Some(p) = pictures.iter_mut().find(|p| p.file == *file) {
            p.alt = line(alt);
        }
    }
    edit(store, env, |package| {
        change(package, &env.manifest, to, &pictures);
    })
}

/// The same for a package folder that is not in use yet.
pub(crate) fn write(dir: &Path, now: &Manifest, to: &Details, pictures: &[Preview]) -> Result<()> {
    edit_file(dir, |package| change(package, now, to, pictures))
}

fn change(package: &mut Item, now: &Manifest, to: &Details, pictures: &[Preview]) {
    let old = Details::from(now);
    for (key, old, new) in [
        ("name", &old.name, &to.name),
        ("version", &old.version, &to.version),
        ("summary", &old.summary, &to.summary),
        ("license", &old.license, &to.license),
        ("homepage", &old.homepage, &to.homepage),
        ("repository", &old.repository, &to.repository),
    ] {
        let new = line(new);
        if new == *old {
            continue;
        }
        if new.is_empty() {
            package.as_table_like_mut().map(|t| t.remove(key));
        } else {
            put(&mut package[key], new);
        }
    }
    for (key, old, new) in [
        ("authors", &old.authors, &to.authors),
        ("tags", &old.tags, &to.tags),
    ] {
        if new != old {
            put(&mut package[key], new.iter().collect::<Array>());
        }
    }
    if pictures != now.package.previews {
        list(package, pictures);
    }
}

fn list(package: &mut Item, pictures: &[Preview]) {
    if pictures.is_empty() {
        package.as_table_like_mut().map(|t| t.remove("previews"));
        return;
    }
    let mut out = Array::new();
    for p in pictures {
        let mut one = InlineTable::new();
        one.insert("file", p.file.as_str().into());
        one.insert("alt", p.alt.as_str().into());
        let mut one = Value::from(one);
        one.decor_mut().set_prefix("\n  ");
        out.push_formatted(one);
    }
    out.set_trailing("\n");
    package["previews"] = value(out);
}

/// Copies a picture into the package and lists it, without its hidden details such as the place
/// and the camera.
pub fn add_picture(store: &Store, env: &Env, from: &Path, alt: &str) -> Result<Env> {
    let mut data = Vec::new();
    File::open(from)
        .and_then(|f| f.take(MAX_PICTURE + 1).read_to_end(&mut data))
        .doing("read", from)?;
    if data.len() as u64 > MAX_PICTURE {
        return Err(Error::new("the picture is larger than 20 MB"));
    }
    let kind = kind(&data).ok_or_else(|| {
        Error::new(format!(
            "{} is not a PNG, JPEG or WebP picture",
            from.display()
        ))
    })?;
    let data = privacy::without_metadata(&data).unwrap_or(data);
    let folder = env.dir.join("package").join(FOLDER);
    fs::create_dir_all(&folder).doing("create", &folder)?;
    let (name, to) = (1..)
        .map(|n| format!("{n}.{kind}"))
        .map(|n| (format!("{FOLDER}/{n}"), folder.join(n)))
        .find(|(_, to)| !exists(to))
        .expect("there is always a free number");
    fs::write(&to, data).doing("write", &to)?;
    let alt = match line(alt) {
        alt if alt.is_empty() => format!("The {} desktop", env.manifest.package.name),
        alt => alt,
    };
    let mut pictures = env.manifest.package.previews.clone();
    pictures.push(Preview { file: name, alt });
    let done = edit(store, env, |package| list(package, &pictures));
    if done.is_err() {
        let _ = fs::remove_file(&to);
    }
    done
}

/// Takes a picture off the list. Its file goes too if it was added here.
pub fn remove_picture(store: &Store, env: &Env, file: &str) -> Result<Env> {
    let mut pictures = env.manifest.package.previews.clone();
    let before = pictures.len();
    pictures.retain(|p| p.file != file);
    if pictures.len() == before {
        return Err(Error::new(format!("there is no picture called `{file}`")));
    }
    let new = edit(store, env, |package| list(package, &pictures))?;
    let ours = Path::new(file).parent() == Some(Path::new(FOLDER));
    let path = env.dir.join("package").join(file);
    if ours && exists(&path) {
        fs::remove_file(&path).doing("remove", &path)?;
    }
    Ok(new)
}

pub(crate) fn kind(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}

/// The desktop entry and icon that put Donburi's window in app launchers.
pub fn add_launcher(paths: &Paths, window: &Path) -> Result<PathBuf> {
    const ENTRY: &str = include_str!("../../../assets/donburi.desktop");
    const ICON: &str = include_str!("../../../assets/donburi.svg");
    // Quoted as the desktop entry format asks, which has two layers of escapes.
    let window = window.to_string_lossy();
    if window.contains(char::is_control) {
        return Err(Error::new("the path of donburi-gui has control characters"));
    }
    let mut quoted = String::new();
    for c in window.chars() {
        match c {
            '\\' => quoted.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    let entry = ENTRY.replace("Exec=donburi-gui", &format!("Exec=\"{quoted}\""));
    let [desktop, icon] = launcher_files(paths);
    for (file, text) in [(&icon, ICON), (&desktop, &entry)] {
        let folder = file.parent().unwrap_or(file);
        fs::create_dir_all(folder).doing("create", folder)?;
        fs::write(file, text).doing("write", file)?;
    }
    Ok(desktop)
}

/// Undoes [`add_launcher`]. Returns whether there was anything to remove.
pub fn remove_launcher(paths: &Paths) -> Result<bool> {
    let mut any = false;
    for file in launcher_files(paths).iter().filter(|f| exists(f)) {
        fs::remove_file(file).doing("remove", file)?;
        any = true;
    }
    Ok(any)
}

fn launcher_files(paths: &Paths) -> [PathBuf; 2] {
    [
        paths.data.join("applications/donburi.desktop"),
        paths.data.join("icons/hicolor/scalable/apps/donburi.svg"),
    ]
}

#[cfg(test)]
mod tests;
