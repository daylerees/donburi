//! Moving an environment to a newer version of its package without losing the user's changes.
//!
//! Every file is looked at in three versions: as it was imported (`base`), as the user has it
//! now (`mine`), and as the new package has it (`theirs`). What only one side changed is taken
//! from that side. Changes by both to different lines are put together. Where both changed the
//! same lines the user's file stays, unless they choose the new one.

use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{
    check::{self, Severity},
    convert::Options,
    details::{self, Details},
    manifest::Manifest,
    source::{self, Review},
    store::{
        Doing, Env, Error, ORIGIN, ORIGINAL, Origin, Result, Store, Temp, exists, read_toml,
        write_toml,
    },
    switch::Switcher,
};

/// Larger files are not merged by line, but taken whole.
const MAX_MERGE: usize = 1024 * 1024;
/// New versions of files that the user kept, for looking at later.
const CONFLICTS: &str = "conflicts";

/// A new version that is ready to look over. Nothing has changed yet.
pub struct Update {
    pub manifest: Manifest,
    pub from_version: String,
    /// Files by what happens to them, such as `config/waybar/style.css`.
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    /// Both sides changed these, in different places.
    pub merged: Vec<String>,
    /// Both sides changed these in the same place. The user's stay unless they say otherwise.
    pub conflicts: Vec<String>,
    /// The user's own changes and files that stay as they are.
    pub kept: Vec<String>,
    /// Lines and scripts that would run and were not there before, or have changed.
    pub runs: Vec<String>,
    pub notes: Vec<String>,
    /// Whether the package is the same as the one in use.
    pub same: bool,
    id: String,
    /// Holds `merged`, the environment as it will be, and `theirs`, the new package's files.
    folder: Temp,
    seen: Stamp,
}

type Stamp = Vec<(PathBuf, u64, Option<SystemTime>)>;

#[derive(PartialEq, Eq)]
enum Entry {
    File { data: Vec<u8>, runs: bool },
    Link(PathBuf),
}

impl Entry {
    /// What is at a path. Folders count as nothing.
    fn read(path: &Path) -> Result<Option<Entry>> {
        let Ok(meta) = path.symlink_metadata() else {
            return Ok(None);
        };
        Ok(if meta.is_symlink() {
            Some(Entry::Link(fs::read_link(path).doing("read", path)?))
        } else if meta.is_file() {
            Some(Entry::File {
                data: fs::read(path).doing("read", path)?,
                runs: meta.mode() & 0o111 != 0,
            })
        } else {
            None
        })
    }

    fn write(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).doing("create", parent)?;
        }
        if exists(path) {
            fs::remove_file(path).doing("replace", path)?;
        }
        match self {
            Entry::Link(to) => symlink(to, path).doing("create", path),
            Entry::File { data, runs } => {
                fs::write(path, data).doing("write", path)?;
                let mode = if *runs { 0o755 } else { 0o644 };
                fs::set_permissions(path, fs::Permissions::from_mode(mode)).doing("change", path)
            }
        }
    }
}

/// Both sides' changes in one file, if they are in different places.
fn merge(base: Option<&Entry>, mine: &Entry, theirs: &Entry) -> Option<Entry> {
    let text = |e: &Entry| match e {
        Entry::File { data, .. } if data.len() <= MAX_MERGE && !data.contains(&0) => {
            String::from_utf8(data.clone()).ok()
        }
        _ => None,
    };
    let runs = |e: &Entry| matches!(e, Entry::File { runs: true, .. });
    let base = base?;
    let merged = diffy::merge(&text(base)?, &text(mine)?, &text(theirs)?).ok()?;
    let runs = if runs(mine) == runs(base) {
        runs(theirs)
    } else {
        runs(mine)
    };
    Some(Entry::File {
        data: merged.into_bytes(),
        runs,
    })
}

/// Every file and link in a folder, by path from it.
fn files(dir: &Path) -> Result<BTreeSet<PathBuf>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeSet<PathBuf>) -> Result<()> {
        for entry in fs::read_dir(dir).doing("read", dir)? {
            let entry = entry.doing("read", dir)?;
            let path = entry.path();
            let kind = entry.file_type().doing("read", &path)?;
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file() || kind.is_symlink() {
                out.insert(path.strip_prefix(root).unwrap_or(&path).to_owned());
            }
        }
        Ok(())
    }
    let mut out = BTreeSet::new();
    if dir.is_dir() {
        walk(dir, dir, &mut out)?;
    }
    Ok(out)
}

/// Copies the user's files as they are, also links that lead elsewhere.
fn copy_all(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).doing("create", to)?;
    if !from.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(from).doing("read", from)? {
        let entry = entry.doing("read", from)?;
        let (path, to) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().doing("read", &path)?;
        if kind.is_dir() {
            copy_all(&path, &to)?;
        } else if kind.is_symlink() {
            let link = fs::read_link(&path).doing("read", &path)?;
            symlink(link, &to).doing("create", &to)?;
        } else if kind.is_file() {
            fs::copy(&path, &to).doing("copy", &path)?;
        }
    }
    Ok(())
}

/// To notice changes made between looking and updating.
fn stamp(env: &Env) -> Result<Stamp> {
    files(&env.dir)?
        .into_iter()
        .map(|f| {
            let path = env.dir.join(&f);
            let meta = path.symlink_metadata().doing("read", &path)?;
            Ok((f, meta.len(), meta.modified().ok()))
        })
        .collect()
}

/// How a file is shown: `live/` is where nearly all of them are, and says nothing.
fn shown(path: &Path) -> String {
    let path = path.strip_prefix("live").unwrap_or(path);
    path.display().to_string()
}

/// Fetches a newer version and works out what would change. `from` is only needed if the
/// package has moved, or if Donburi does not know where it came from.
pub fn prepare(store: &Store, env: &Env, from: Option<&str>) -> Result<Update> {
    let from = from.or(env.origin.as_deref()).ok_or_else(|| {
        Error::new(format!(
            "Donburi does not know where `{}` came from. Say where the new version is",
            env.id()
        ))
    })?;
    let options = Options {
        id: Some(env.id().to_owned()),
        compositor: Some(env.manifest.environment.compositor.clone()),
        origin: None,
    };
    let package = source::open(&store.paths, from, options)?;
    let (manifest, review) = source::review(&package.dir)?;
    if manifest.package.id != env.id() {
        return Err(Error::new(format!(
            "that is `{}`, and not a new version of `{}`",
            manifest.package.id,
            env.id()
        )));
    }
    let seen = stamp(env)?;
    let folder = store.temp()?;
    let [base, theirs, merged] = ["base", "theirs", "merged"].map(|n| folder.path().join(n));
    let old_package = env.dir.join("package");
    let original = original(env)?;
    store.build_live(&original.1, &old_package, &base, &env.dir)?;
    store.build(&manifest, &package.dir, &theirs, &env.dir)?;

    let mut out = Update {
        from_version: env.manifest.package.version.clone(),
        added: Vec::new(),
        changed: Vec::new(),
        removed: Vec::new(),
        merged: Vec::new(),
        conflicts: Vec::new(),
        kept: Vec::new(),
        runs: new_programs(&old_package, &package.dir, &review)?,
        notes: package.notes.clone(),
        same: false,
        id: env.id().to_owned(),
        manifest,
        folder,
        seen,
    };
    for part in ["live", "local"] {
        copy_all(&env.dir.join(part), &merged.join(part))?;
        out.merge_part(part, &env.dir, &base, &theirs, &merged)?;
    }
    fs::rename(theirs.join("package"), merged.join("package")).doing("create", &merged)?;
    out.keep_details(env, &original, &merged)?;
    out.keep_choices(env, &merged)?;
    let origin = Origin {
        from: package.from.clone(),
        commit: package.commit.clone(),
    };
    write_toml(&merged.join(ORIGIN), &origin)?;
    out.same = out.added.is_empty()
        && out.changed.is_empty()
        && out.removed.is_empty()
        && out.merged.is_empty()
        && out.conflicts.is_empty()
        && same_package(&old_package, &original.0, &package.dir)?;
    if out.same && env.commit != origin.commit && env.origin.as_ref() == Some(&origin.from) {
        // Otherwise this version would be announced as new for ever.
        write_toml(&env.dir.join(ORIGIN), &origin)?;
    }

    let new = store.load_from(&merged)?;
    if let Some(p) = check::check_manifest(&new.effective(), &merged.join("package"), false)
        .iter()
        .find(|p| p.severity == Severity::Error)
    {
        return Err(Error::new(format!("the new version cannot be used: {p}")));
    }
    Ok(out)
}

/// The manifest as it was imported, before the user edited its details.
fn original(env: &Env) -> Result<(String, Manifest)> {
    let kept = env.dir.join(ORIGINAL);
    let file = if exists(&kept) {
        kept
    } else {
        env.dir.join("package/donburi.toml")
    };
    let text = fs::read_to_string(&file).doing("read", &file)?;
    let manifest = toml::from_str(&text)
        .map_err(|e| Error::new(format!("{} is damaged: {e}", file.display())))?;
    Ok((text, manifest))
}

/// Whether two packages are the same, not counting what the user did to the old one's details.
fn same_package(old: &Path, original: &str, new: &Path) -> Result<bool> {
    let manifest = Path::new("donburi.toml");
    let file = new.join(manifest);
    if fs::read_to_string(&file).doing("read", &file)? != original {
        return Ok(false);
    }
    let known = files(new)?;
    for f in known
        .iter()
        .filter(|f| *f != manifest && !f.starts_with(".git"))
    {
        if Entry::read(&old.join(f))? != Entry::read(&new.join(f))? {
            return Ok(false);
        }
    }
    Ok(files(old)?
        .iter()
        .all(|f| known.contains(f) || f.starts_with(details::FOLDER) || f == manifest))
}

/// What the new package would run that the old one did not.
pub(crate) fn new_programs(old: &Path, new: &Path, review: &Review) -> Result<Vec<String>> {
    let before = source::review(old).map(|(_, r)| r).unwrap_or_default();
    // Line numbers move, so only the text counts.
    let text = |l: &String| l.splitn(3, ':').last().unwrap_or_default().to_owned();
    let known: BTreeSet<_> = before.autostart.iter().map(text).collect();
    let mut out: Vec<_> = review
        .autostart
        .iter()
        .filter(|l| !known.contains(&text(l)))
        .cloned()
        .collect();
    for (name, how) in &review.components {
        if !before.components.contains(&(name.clone(), how.clone())) {
            out.push(format!("{name}: {how}"));
        }
    }
    for script in &review.scripts {
        if Entry::read(&old.join(script))? != Entry::read(&new.join(script))? {
            out.push(script.clone());
        }
    }
    Ok(out)
}

impl Update {
    /// Which versions these are. Plain dotfiles have no version numbers to show.
    pub fn title(&self) -> String {
        let (name, new) = (&self.manifest.package.name, &self.manifest.package.version);
        if self.from_version == *new {
            format!("Changes to {name}")
        } else {
            format!("{name} {} to {new}", self.from_version)
        }
    }

    fn merge_part(
        &mut self,
        part: &str,
        mine: &Path,
        base: &Path,
        theirs: &Path,
        merged: &Path,
    ) -> Result<()> {
        let all: BTreeSet<_> = [mine, base, theirs]
            .into_iter()
            .map(|dir| files(&dir.join(part)))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .map(|f| Path::new(part).join(f))
            .collect();
        for path in all {
            let name = shown(&path);
            let to = merged.join(&path);
            let (b, m, t) = (
                Entry::read(&base.join(&path))?,
                Entry::read(&mine.join(&path))?,
                Entry::read(&theirs.join(&path))?,
            );
            if t == b || t == m {
                if m != b && t != m {
                    self.kept.push(name);
                }
                continue;
            }
            // A folder where the other side has a file cannot be sorted out by itself.
            let blocked = to.is_dir()
                || to
                    .ancestors()
                    .skip(1)
                    .take_while(|p| p.starts_with(merged))
                    .any(|p| exists(p) && (p.is_symlink() || !p.is_dir()));
            if blocked {
                if t.is_some() {
                    self.conflicts.push(name);
                }
                continue;
            }
            match (&m, &t) {
                (_, Some(t)) if m == b => {
                    t.write(&to)?;
                    if b.is_some() {
                        self.changed.push(name);
                    } else {
                        self.added.push(name);
                    }
                }
                (_, None) if m == b => {
                    fs::remove_file(&to).doing("remove", &to)?;
                    self.removed.push(name);
                }
                // The new version has no such file, but the user worked on it.
                (_, None) => self.kept.push(name),
                (None, Some(_)) => self.conflicts.push(name),
                (Some(m), Some(t)) => match merge(b.as_ref(), m, t) {
                    Some(both) => {
                        both.write(&to)?;
                        self.merged.push(name);
                    }
                    None => self.conflicts.push(name),
                },
            }
        }
        Ok(())
    }

    /// Carries over the name, licence, pictures and so on that the user changed.
    fn keep_details(
        &mut self,
        env: &Env,
        original: &(String, Manifest),
        merged: &Path,
    ) -> Result<()> {
        let was = Details::from(&original.1);
        let mine = Details::of(env);
        let old = &original.1.package.previews;
        let now = &env.manifest.package.previews;
        if was == mine && old == now {
            return Ok(());
        }
        let new = Details::from(&self.manifest);
        let pick = |was: &String, mine: &String, new: &String| {
            if was == mine {
                new.clone()
            } else {
                mine.clone()
            }
        };
        let words = |was: &Vec<String>, mine: &Vec<String>, new: &Vec<String>| {
            if was == mine {
                new.clone()
            } else {
                mine.clone()
            }
        };
        let to = Details {
            name: pick(&was.name, &mine.name, &new.name),
            // This says which version it is, so it always follows the new package.
            version: new.version.clone(),
            summary: pick(&was.summary, &mine.summary, &new.summary),
            authors: words(&was.authors, &mine.authors, &new.authors),
            license: pick(&was.license, &mine.license, &new.license),
            tags: words(&was.tags, &mine.tags, &new.tags),
            homepage: pick(&was.homepage, &mine.homepage, &new.homepage),
            repository: pick(&was.repository, &mine.repository, &new.repository),
        };
        let mut pictures = self.manifest.package.previews.clone();
        // Those the user took off the list stay off it.
        pictures.retain(|p| !(old.contains(p) && !now.iter().any(|n| n.file == p.file)));
        for p in now.iter().filter(|p| !old.contains(p)) {
            if let Some(same) = pictures.iter_mut().find(|n| n.file == p.file)
                && old.iter().any(|o| o.file == p.file)
            {
                same.alt.clone_from(&p.alt); // only described anew
                continue;
            }
            if old.iter().any(|o| o.file == p.file) {
                continue; // the package dropped it
            }
            let mut p = p.clone();
            let from = env.dir.join("package").join(&p.file);
            let kind = from.extension().unwrap_or_default().to_string_lossy();
            let free = |f: &str| !exists(&merged.join("package").join(f));
            if !free(&p.file) {
                p.file = (1..)
                    .map(|n| format!("{}/{n}.{kind}", details::FOLDER))
                    .find(|f| free(f))
                    .expect("there is always a free number");
            }
            if let Some(picture) = Entry::read(&from)? {
                picture.write(&merged.join("package").join(&p.file))?;
                pictures.push(p);
            }
        }
        let package = merged.join("package");
        let file = package.join("donburi.toml");
        let kept = merged.join(ORIGINAL);
        fs::copy(&file, &kept).doing("write", &kept)?;
        details::write(&package, &self.manifest, &to, &pictures)?;
        self.kept.push("your changes to its details".into());
        Ok(())
    }

    /// Carries over which parts are on, as far as the new version has them.
    fn keep_choices(&mut self, env: &Env, merged: &Path) -> Result<()> {
        let mut settings = env.settings.clone();
        settings.components.retain(|name, on| {
            let new = self.manifest.components.get(name);
            if new.is_none() {
                self.notes
                    .push(format!("The new version has no {name} any more"));
            }
            new.is_some_and(|c| c.enabled != *on)
        });
        let mut manifest = self.manifest.clone();
        for (name, on) in &settings.components {
            if let Some(c) = manifest.components.get_mut(name) {
                c.enabled = *on;
            }
        }
        let clash = check::check_manifest(&manifest, &merged.join("package"), false)
            .iter()
            .any(|p| p.severity == Severity::Error);
        if clash {
            settings.components.clear();
            self.notes.push(
                "The parts you turned on or off do not fit the new version, so they are as it has them"
                    .into(),
            );
        }
        write_toml(&merged.join("settings.toml"), &settings)
    }
}

/// Puts the new version in place. `take` names the conflicts for which the new file is wanted.
/// The old version is kept for [`undo`].
pub fn apply(store: &Store, update: &Update, take: &BTreeSet<String>) -> Result<Env> {
    let mut switcher = Switcher::open(store.clone())?;
    let env = store.load(&update.id)?;
    let [theirs, merged] = ["theirs", "merged"].map(|n| update.folder.path().join(n));
    if !merged.is_dir() {
        return Err(Error::new("this update was already done"));
    }
    if stamp(&env)? != update.seen {
        return Err(Error::new(
            "its files changed after you looked. Look for changes again",
        ));
    }
    for part in ["live", "local"] {
        for file in files(&theirs.join(part))? {
            let path = Path::new(part).join(file);
            let name = shown(&path);
            if !update.conflicts.contains(&name) {
                continue;
            }
            let Some(new) = Entry::read(&theirs.join(&path))? else {
                continue;
            };
            if take.contains(&name) {
                clear_way(&merged, &path)?;
                new.write(&merged.join(&path))?;
            } else {
                new.write(&merged.join(CONFLICTS).join(&name))?;
            }
        }
    }
    switcher.replace(&env, &merged)?;
    store.load(&update.id)
}

/// Removes what is in the way of a file the user wants: a folder there, or a file above it.
fn clear_way(root: &Path, path: &Path) -> Result<()> {
    let mut at = root.to_owned();
    for part in path {
        at.push(part);
        let last = at == root.join(path);
        if at.is_dir() && !at.is_symlink() {
            if last {
                fs::remove_dir_all(&at).doing("remove", &at)?;
            }
        } else if exists(&at) {
            fs::remove_file(&at).doing("remove", &at)?;
        }
    }
    Ok(())
}

/// Whether there is an older version to go back to.
pub fn can_undo(env: &Env) -> bool {
    env.previous().is_dir()
}

/// Goes back to the version before the last update, with the changes the user had then. Doing
/// it again returns to the newer one.
pub fn undo(store: &Store, env: &Env) -> Result<Env> {
    if !can_undo(env) {
        return Err(Error::new(format!(
            "`{}` has no earlier version to go back to",
            env.id()
        )));
    }
    let previous = env.previous();
    let old: Option<Manifest> = read_toml(&previous.join("package/donburi.toml"))?;
    if old.is_none_or(|m| m.package.id != env.id()) {
        return Err(Error::new("the earlier version is damaged"));
    }
    Switcher::open(store.clone())?.replace(env, &previous)?;
    store.load(env.id())
}

#[cfg(test)]
mod tests;
