//! Making a `.rice` file from an environment, with a review before anything is written.
//!
//! A draft is the package as it would be shared: the user's edits are folded back in, paths of
//! this computer become placeholders again, and `[local]` files stay behind.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use toml_edit::{DocumentMut, Item, value};

use crate::{
    archive,
    check::{self, Severity},
    git,
    manifest::FileMap,
    privacy::{self, Identity, Search},
    store::{Doing, Env, Error, Result, Store, Temp, exists, gather},
};

/// A package ready to look over.
pub struct Draft {
    folder: Temp,
    /// Every file, with its size.
    pub files: Vec<(String, u64)>,
    /// What looks private, and what could not be searched.
    pub search: Search,
    /// Files left out: backups, caches and what adapters call private.
    pub left_out: Vec<String>,
    /// Pictures that had metadata, now removed.
    pub cleaned: Vec<String>,
}

/// One file map and where it is in `donburi.toml`.
struct Place<'a> {
    map: &'a FileMap,
    keys: Vec<String>,
    index: usize,
}

fn places(env: &Env) -> Vec<Place<'_>> {
    let m = &env.manifest;
    let own = |keys: &[&str]| keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    let mut groups = vec![
        (own(&["environment", "files"]), &m.environment.files),
        (own(&["files"]), &m.files),
    ];
    groups.extend(
        m.components
            .iter()
            .map(|(name, c)| (own(&["components", name, "files"]), &c.files)),
    );
    let mut out: Vec<_> = groups
        .into_iter()
        .flat_map(|(keys, files)| {
            files.iter().enumerate().map(move |(index, map)| Place {
                map,
                keys: keys.clone(),
                index,
            })
        })
        .collect();
    // Outer folders first, so that a map inside another one's folder is not overwritten.
    out.sort_by_key(|p| p.map.source.len());
    out
}

/// Builds the package as it would be shared. Writes only to a temporary folder.
pub fn draft(store: &Store, env: &Env, who: Identity, keep_choices: bool) -> Result<Draft> {
    let folder = store.temp()?;
    let dir = folder.path();
    let adapters = check::adapters(&env.dir.join("package"));
    let private: BTreeSet<PathBuf> = adapters
        .values()
        .flat_map(|a| &a.private.files)
        .map(|target| env.live(target))
        .collect();
    let mut left_out = Vec::new();
    gather(&env.dir.join("package"), dir, &|_| false, &mut left_out)?;

    let manifest = dir.join("donburi.toml");
    let text = fs::read_to_string(&manifest).doing("read", &manifest)?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e| Error::new(format!("cannot read donburi.toml: {e}")))?;
    let paths = &store.paths;
    // Longest first: each of these is usually inside the next.
    let mut values = [
        (env.dir.join("local"), "@DONBURI_LOCAL@"),
        (paths.data.clone(), "@DONBURI_DATA@"),
        (paths.config.clone(), "@DONBURI_CONFIG@"),
        (paths.home.clone(), "@DONBURI_HOME@"),
    ]
    .map(|(path, name)| (path.to_string_lossy().into_owned(), name));
    values.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));

    for place in places(env) {
        let source = dir.join(&place.map.source);
        let live = env.live(&place.map.target);
        remove(&source)?;
        if !live.exists() {
            return Err(Error::new(format!("{} is missing", live.display())));
        }
        gather(&live, &source, &|p| private.contains(p), &mut left_out)?;
        if put_placeholders_back(&source, &values)? && !place.map.template {
            // Inline and full tables are both reached by index.
            let mut item: &mut Item = doc.as_item_mut();
            for key in &place.keys {
                item = &mut item[key.as_str()];
            }
            item[place.index]["template"] = value(true);
        }
    }
    if keep_choices {
        for (name, on) in &env.settings.components {
            doc["components"][name.as_str()]["enabled"] = value(*on);
        }
    }
    fs::write(&manifest, doc.to_string()).doing("write", &manifest)?;

    let mut cleaned = Vec::new();
    let mut files = Vec::new();
    for file in archive::files(dir)? {
        let path = dir.join(&file);
        if !path.is_symlink() {
            let data = fs::read(&path).doing("read", &path)?;
            if let Some(clean) = privacy::without_metadata(&data) {
                fs::write(&path, clean).doing("write", &path)?;
                cleaned.push(file.display().to_string());
            }
        }
        files.push((
            file.display().to_string(),
            path.symlink_metadata().doing("read", &path)?.len(),
        ));
    }

    let problems = check::check(dir, false).problems;
    if let Some(p) = problems.iter().find(|p| p.severity == Severity::Error) {
        return Err(Error::new(format!("the package would not be valid: {p}")));
    }
    let p = &env.manifest.package;
    let public: Vec<&str> = p
        .authors
        .iter()
        .map(String::as_str)
        .chain(p.id.split_once('/').map(|(author, _)| author))
        .collect();
    let keys: Vec<String> = adapters
        .values()
        .flat_map(|a| a.private.keys.clone())
        .collect();
    let search = privacy::search(dir, &who.except(&public), &keys)?;
    left_out.sort();
    left_out.dedup();
    Ok(Draft {
        folder,
        files,
        search,
        left_out,
        cleaned,
    })
}

impl Draft {
    /// The folder with the package in it, for looking at the result.
    pub fn folder(&self) -> &Path {
        self.folder.path()
    }

    /// Writes the `.rice` file.
    pub fn write(&self, to: &Path) -> Result<()> {
        archive::pack(self.folder.path(), to)
    }

    /// Writes the package as a folder, for a git repository. A folder that holds an older version
    /// of the package is changed only if git has everything in it. Never removes a file: returns
    /// those that are there and not in the package.
    pub fn write_folder(&self, to: &Path) -> Result<Vec<String>> {
        let empty = !exists(to)
            || fs::read_dir(to)
                .doing("read", to)?
                .flatten()
                .all(|e| e.file_name() == ".git");
        if !empty {
            let id = |dir: &Path| check::check(dir, false).manifest.map(|m| m.package.id);
            if id(to).is_none_or(|old| Some(old) != id(self.folder())) {
                return Err(Error::new(format!(
                    "{} has other files in it. Give a new folder",
                    to.display()
                )));
            }
            let changes = git::line(
                git::git(to).args(["status", "--porcelain", "--ignored", "--", "."]),
                "ask git about this folder",
            )?;
            if !changes.is_empty() {
                return Err(Error::new(format!(
                    "{} has files that are not committed, and they could be lost:\n{changes}",
                    to.display()
                )));
            }
        }
        let mut new = BTreeSet::new();
        for file in archive::files(self.folder())? {
            let (from, to) = (self.folder().join(&file), to.join(&file));
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).doing("create", parent)?;
            }
            remove(&to)?;
            if from.is_symlink() {
                let link = fs::read_link(&from).doing("read", &from)?;
                std::os::unix::fs::symlink(link, &to).doing("create", &to)?;
            } else {
                fs::copy(&from, &to).doing("write", &to)?;
            }
            new.insert(file);
        }
        Ok(archive::files(to)?
            .into_iter()
            .filter(|f| !new.contains(f) && !f.starts_with(".git"))
            .map(|f| f.display().to_string())
            .collect())
    }
}

fn remove(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path).doing("remove", path),
        Ok(_) => fs::remove_file(path).doing("remove", path),
        Err(_) => Ok(()),
    }
}

/// Returns whether anything was replaced.
fn put_placeholders_back(path: &Path, values: &[(String, &str)]) -> Result<bool> {
    if path.is_symlink() {
        return Ok(false);
    }
    if path.is_dir() {
        let mut any = false;
        for entry in fs::read_dir(path).doing("read", path)? {
            any |= put_placeholders_back(&entry.doing("read", path)?.path(), values)?;
        }
        return Ok(any);
    }
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(false);
    };
    let new = values
        .iter()
        .fold(text.clone(), |t, (path, name)| replace_path(&t, path, name));
    if new == text {
        return Ok(false);
    }
    fs::write(path, new).doing("write", path)?;
    Ok(true)
}

/// Replaces a path, but not where it is only the start of a longer name: `/home/sam` is not in
/// `/home/samantha`.
fn replace_path(text: &str, path: &str, name: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(n) = rest.find(path) {
        let after = &rest[n + path.len()..];
        let longer = after.starts_with(|c: char| c.is_alphanumeric() || "-_".contains(c));
        out.push_str(&rest[..n]);
        out.push_str(if longer { path } else { name });
        rest = after;
    }
    out + rest
}
