//! Where Donburi keeps things, and the environments imported into it.
//!
//! ```text
//! <data>/donburi/envs/<author>/<package>/
//!   package/       the package as it was imported, never changed
//!   live/          the copy that is used, placeholders filled in and laid out like the home
//!                  folder: config/, data/ and home/ hold what targets call {config} and so on
//!   local/         files from the manifest's [local] tables
//!   settings.toml  which components the user turned on or off
//! <state>/donburi/
//!   state.toml     what is linked now, and where the originals went
//! ```

use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, File},
    io::Write,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use serde::{Deserialize, Serialize};

use crate::{
    check::{self, Severity},
    manifest::Manifest,
};

/// Why something could not be done, in words for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    message: String,
    /// Compositors to choose from, when the files have several and none was named.
    pub choices: Vec<String>,
    /// The user must type their password, because the desktop has no window for that.
    pub password: bool,
    /// Set only by tests that pretend the computer lost power.
    pub(crate) crash: bool,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Error {
            message: message.into(),
            choices: Vec::new(),
            password: false,
            crash: false,
        }
    }

    pub(crate) fn password(message: impl Into<String>) -> Self {
        Error {
            password: true,
            ..Error::new(message)
        }
    }

    /// The files have several compositors, and one must be named.
    pub(crate) fn choose(message: impl Into<String>, choices: Vec<String>) -> Self {
        Error {
            choices,
            ..Error::new(message)
        }
    }

    #[cfg(test)]
    pub(crate) fn crash() -> Self {
        Error {
            crash: true,
            ..Error::new("crash")
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Adds what was being done, and to which path, to an I/O error.
pub(crate) trait Doing<T> {
    fn doing(self, what: &str, path: &Path) -> Result<T>;
}

impl<T> Doing<T> for std::io::Result<T> {
    fn doing(self, what: &str, path: &Path) -> Result<T> {
        self.map_err(|e| Error::new(format!("cannot {what} {}: {e}", path.display())))
    }
}

/// The user's folders.
#[derive(Debug, Clone)]
pub struct Paths {
    pub home: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub state: PathBuf,
    /// Emptied by the system at logout.
    pub runtime: PathBuf,
    /// Where installed programs keep shared files, the user's own folder first.
    pub shared: Vec<PathBuf>,
    /// Where login screens look for sessions. Only root can change it.
    pub system: PathBuf,
}

impl Paths {
    /// The usual folders under a home folder.
    pub fn under(home: &Path) -> Self {
        Paths {
            home: home.to_owned(),
            config: home.join(".config"),
            data: home.join(".local/share"),
            state: home.join(".local/state"),
            runtime: home.join(".local/state/donburi/runtime"),
            shared: vec![home.join(".local/share")],
            system: home.join("system"),
        }
    }

    /// The current user's folders, from `HOME` and the `XDG_*_HOME` variables.
    pub fn from_env() -> Result<Self> {
        let folder = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let home = folder("HOME").ok_or_else(|| Error::new("HOME is not set to a full path"))?;
        let mut paths = Paths::under(&home);
        for (name, path) in [
            ("XDG_CONFIG_HOME", &mut paths.config),
            ("XDG_DATA_HOME", &mut paths.data),
            ("XDG_STATE_HOME", &mut paths.state),
            ("XDG_RUNTIME_DIR", &mut paths.runtime),
        ] {
            if let Some(set) = folder(name) {
                *path = set;
            }
        }
        paths.system = "/usr/share".into();
        let shared = std::env::var_os("XDG_DATA_DIRS").filter(|d| !d.is_empty());
        let shared = shared.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        paths.shared = std::iter::once(paths.data.clone())
            .chain(std::env::split_paths(&shared))
            .collect();
        Ok(paths)
    }

    /// Folder holding every imported environment.
    pub fn envs(&self) -> PathBuf {
        self.data.join("donburi/envs")
    }

    /// Folder holding Donburi's own records.
    pub fn records(&self) -> PathBuf {
        self.state.join("donburi")
    }

    /// Folder for work in progress. Beside the environments, so finished work can be moved there.
    pub fn temp(&self) -> PathBuf {
        self.data.join("donburi/temp")
    }

    /// Turns a checked `target` such as `{config}/waybar` into a full path.
    pub(crate) fn resolve(&self, target: &str) -> Result<PathBuf> {
        [
            ("{config}/", &self.config),
            ("{data}/", &self.data),
            ("{home}/", &self.home),
        ]
        .iter()
        .find_map(|(prefix, base)| target.strip_prefix(prefix).map(|rest| base.join(rest)))
        .ok_or_else(|| Error::new(format!("`{target}` is not a valid target")))
    }
}

/// A folder that is removed when it is no longer needed.
#[derive(Debug)]
pub struct Temp(PathBuf);

impl Temp {
    pub(crate) fn new(parent: &Path) -> Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        fs::create_dir_all(parent).doing("create", parent)?;
        loop {
            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!("donburi-{}-{n}", std::process::id()));
            // Private, because it may hold details that are about to be taken out.
            match fs::DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => return Ok(Temp(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e).doing("create", &dir),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Files that are never part of a desktop: backups, caches, histories and Donburi's own.
fn is_clutter(name: &str) -> bool {
    [
        ".git",
        ".DS_Store",
        "__pycache__",
        "node_modules",
        ".cache",
        "history",
    ]
    .contains(&name)
        || name.starts_with(".donburi-")
        || [
            ".donburi-original",
            ".bak",
            ".old",
            ".orig",
            ".swp",
            ".log",
            "~",
            "_history",
        ]
        .iter()
        .any(|e| name.ends_with(e))
        || name.contains(".bak-")
}

/// Copies files out of someone's folders into a new package. Links are followed, because what
/// they lead to may not be there on another computer. What `skip` or [`is_clutter`] refuses is
/// added to `left_out`.
pub(crate) fn gather(
    from: &Path,
    to: &Path,
    skip: &dyn Fn(&Path) -> bool,
    left_out: &mut Vec<String>,
) -> Result<()> {
    fn walk(
        from: &Path,
        to: &Path,
        skip: &dyn Fn(&Path) -> bool,
        out: &mut Vec<String>,
        depth: usize,
    ) -> Result<()> {
        let name = from.file_name().unwrap_or_default().to_string_lossy();
        if depth > 0 && (is_clutter(&name) || skip(from)) {
            if !name.starts_with(".donburi-") && name != ".git" {
                out.push(from.display().to_string());
            }
            return Ok(());
        }
        if depth > 64 {
            return Err(Error::new(format!(
                "{} is nested too deeply, or links to itself",
                from.display()
            )));
        }
        let kind = from.metadata().doing("read", from)?.file_type();
        if kind.is_dir() {
            fs::create_dir_all(to).doing("create", to)?;
            for entry in fs::read_dir(from).doing("read", from)? {
                let entry = entry.doing("read", from)?;
                walk(
                    &entry.path(),
                    &to.join(entry.file_name()),
                    skip,
                    out,
                    depth + 1,
                )?;
            }
        } else if kind.is_file() {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).doing("create", parent)?;
            }
            fs::copy(from, to).doing("copy", from)?;
        } else {
            out.push(from.display().to_string()); // a socket or similar
        }
        Ok(())
    }
    walk(from, to, skip, left_out, 0)
}

/// `settings.toml`: the user's choices for one environment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Components turned on or off, against the package's defaults.
    #[serde(default)]
    pub components: BTreeMap<String, bool>,
}

/// The manifest as it was imported, kept once the user edits its details.
pub(crate) const ORIGINAL: &str = "donburi.original.toml";
pub(crate) const ORIGIN: &str = "origin.toml";

/// `origin.toml`: where the package came from. Never exported.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Origin {
    pub from: String,
    /// The exact commit, if it came from a pantry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// One link Donburi makes: `target` in the home folder leads to `source` in its store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub target: PathBuf,
    pub source: PathBuf,
}

/// An imported environment.
#[derive(Debug, Clone)]
pub struct Env {
    pub dir: PathBuf,
    /// The manifest as the package gives it.
    pub manifest: Manifest,
    pub settings: Settings,
    /// Where it was imported from, if Donburi knows.
    pub origin: Option<String>,
    /// The exact commit, if it came from a pantry.
    pub commit: Option<String>,
}

impl Env {
    pub fn id(&self) -> &str {
        &self.manifest.package.id
    }

    /// Where the version before the last update is kept. Hidden, so it is not listed.
    pub(crate) fn previous(&self) -> PathBuf {
        let name = self.dir.file_name().unwrap_or_default().to_string_lossy();
        self.dir.with_file_name(format!(".{name}.previous"))
    }

    /// Whether a component is on, counting the user's choice.
    pub fn is_enabled(&self, component: &str) -> bool {
        let default = self
            .manifest
            .components
            .get(component)
            .is_some_and(|c| c.enabled);
        self.settings
            .components
            .get(component)
            .copied()
            .unwrap_or(default)
    }

    /// The manifest with the user's choices applied.
    pub fn effective(&self) -> Manifest {
        let mut manifest = self.manifest.clone();
        for (name, component) in &mut manifest.components {
            component.enabled = self.is_enabled(name);
        }
        manifest
    }

    /// Where the files for a target such as `{config}/waybar` are kept.
    pub(crate) fn live(&self, target: &str) -> PathBuf {
        live(&self.dir, target)
    }

    /// Every link this environment needs. Disabled components have none.
    pub fn links(&self, paths: &Paths) -> Result<Vec<Link>> {
        let manifest = self.effective();
        let components = manifest
            .components
            .values()
            .filter(|c| c.enabled)
            .flat_map(|c| &c.files);
        manifest
            .environment
            .files
            .iter()
            .chain(components)
            .chain(&manifest.files)
            .map(|f| {
                Ok(Link {
                    target: paths.resolve(&f.target)?,
                    source: self.live(&f.target),
                })
            })
            .collect()
    }

    pub(crate) fn save_settings(&self) -> Result<()> {
        write_toml(&self.dir.join("settings.toml"), &self.settings)
    }
}

/// Reads and adds environments.
#[derive(Debug, Clone)]
pub struct Store {
    pub paths: Paths,
}

impl Store {
    pub fn new(paths: Paths) -> Self {
        Store { paths }
    }

    pub(crate) fn temp(&self) -> Result<Temp> {
        Temp::new(&self.paths.temp())
    }

    fn dir(&self, id: &str) -> PathBuf {
        self.paths.envs().join(id)
    }

    /// Every environment, by id.
    pub fn list(&self) -> Result<Vec<Env>> {
        let mut ids = Vec::new();
        for author in folders(&self.paths.envs())? {
            for package in folders(&self.paths.envs().join(&author))? {
                ids.push(format!("{author}/{package}"));
            }
        }
        ids.sort();
        ids.iter().map(|id| self.load(id)).collect()
    }

    /// Finds an environment by its id, or by the part after the slash if only one has it.
    pub fn find(&self, name: &str) -> Result<Env> {
        let mut found: Vec<Env> = self
            .list()?
            .into_iter()
            .filter(|e| e.id() == name || e.id().split_once('/').is_some_and(|(_, n)| n == name))
            .collect();
        match found.len() {
            0 => Err(Error::new(format!(
                "there is no environment called `{name}`. Run `donburi list` to see them"
            ))),
            1 => Ok(found.remove(0)),
            _ => {
                let ids: Vec<_> = found.iter().map(Env::id).collect();
                Err(Error::new(format!(
                    "`{name}` could be {}. Use the full name",
                    ids.join(" or ")
                )))
            }
        }
    }

    pub(crate) fn load(&self, id: &str) -> Result<Env> {
        self.load_from(&self.dir(id))
    }

    pub(crate) fn load_from(&self, dir: &Path) -> Result<Env> {
        let manifest = read_toml(&dir.join("package/donburi.toml"))?.ok_or_else(|| {
            Error::new(format!(
                "the environment in {} is missing its donburi.toml",
                dir.display()
            ))
        })?;
        let origin = read_toml::<Origin>(&dir.join(ORIGIN))?;
        Ok(Env {
            manifest,
            settings: read_toml(&dir.join("settings.toml"))?.unwrap_or_default(),
            commit: origin.as_ref().and_then(|o| o.commit.clone()),
            origin: origin.map(|o| o.from),
            dir: dir.to_owned(),
        })
    }

    /// Copies a package folder into the store. Runs nothing and links nothing.
    pub fn import(&self, from: &Path) -> Result<Env> {
        let report = check::check(from, false);
        let manifest = match report.manifest {
            Some(ref m) if !report.has_errors() => m.clone(),
            _ => {
                let errors: Vec<_> = report
                    .problems
                    .iter()
                    .filter(|p| p.severity == Severity::Error)
                    .map(ToString::to_string)
                    .collect();
                return Err(Error::new(format!(
                    "the package has mistakes:\n{}",
                    errors.join("\n")
                )));
            }
        };
        let id = &manifest.package.id;
        let dir = self.dir(id);
        if exists(&dir) {
            return Err(Error::new(format!(
                "`{id}` is already imported. Remove it first with `donburi remove {id}`"
            )));
        }
        let from = from.canonicalize().doing("read", from)?;
        let envs = self.paths.envs();
        fs::create_dir_all(&envs).doing("create", &envs)?;
        let envs = envs.canonicalize().doing("read", &envs)?;
        if envs.starts_with(&from) {
            return Err(Error::new(
                "the package folder contains Donburi's own data folder",
            ));
        }
        // Built under another name first, so a half-copied environment is never listed.
        let new = envs.join(format!(".new-{}", std::process::id()));
        let _ = fs::remove_dir_all(&new);
        let built = self.build(&manifest, &from, &new, &dir).and_then(|()| {
            let parent = dir.parent().expect("ids have two parts");
            fs::create_dir_all(parent).doing("create", parent)?;
            fs::rename(&new, &dir).doing("create", &dir)
        });
        if built.is_err() {
            let _ = fs::remove_dir_all(&new);
        }
        built?;
        self.load(id)
    }

    /// Makes an environment in `new` that will be used at `dir`.
    pub(crate) fn build(&self, m: &Manifest, from: &Path, new: &Path, dir: &Path) -> Result<()> {
        copy(from, &new.join("package"), from)?;
        self.build_live(m, from, new, dir)
    }

    /// The same, without the copy of the package.
    pub(crate) fn build_live(
        &self,
        m: &Manifest,
        from: &Path,
        new: &Path,
        dir: &Path,
    ) -> Result<()> {
        let from = &from.canonicalize().doing("read", from)?;
        let local = new.join("local");
        fs::create_dir_all(&local).doing("create", &local)?;
        for l in m.local.values() {
            let file = local.join(&l.file);
            fs::write(&file, &l.default).doing("write", &file)?;
        }
        let values = [
            ("@DONBURI_HOME@", text(&self.paths.home)?),
            ("@DONBURI_CONFIG@", text(&self.paths.config)?),
            ("@DONBURI_DATA@", text(&self.paths.data)?),
            ("@DONBURI_LOCAL@", text(&dir.join("local"))?),
        ];
        let components = m.components.values().flat_map(|c| &c.files);
        for f in m.environment.files.iter().chain(components).chain(&m.files) {
            let live = live(new, &f.target);
            if let Some(parent) = live.parent() {
                fs::create_dir_all(parent).doing("create", parent)?;
            }
            let source = from.join(&f.source).canonicalize().doing("read", from)?;
            copy_live(&source, &live, &source, 0)?;
            if f.template {
                fill_in(&live, &values)?;
            }
        }
        Ok(())
    }

    pub(crate) fn delete(&self, env: &Env) -> Result<()> {
        fs::remove_dir_all(&env.dir).doing("remove", &env.dir)?;
        let previous = env.previous();
        if exists(&previous) {
            fs::remove_dir_all(&previous).doing("remove", &previous)?;
        }
        if let Some(author) = env.dir.parent() {
            let _ = fs::remove_dir(author); // stays if the author has other packages
        }
        Ok(())
    }
}

fn text(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::new(format!("{} is not valid UTF-8", path.display())))
}

/// Whether anything is at a path, including a broken link.
pub(crate) fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Names of the folders in a folder, leaving out hidden ones. Empty if it does not exist.
fn folders(dir: &Path) -> Result<Vec<String>> {
    if !exists(dir) {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).doing("read", dir)? {
        let entry = entry.doing("read", dir)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() && !name.starts_with('.') {
            names.push(name);
        }
    }
    Ok(names)
}

/// Copies a package folder. Links are kept if they are relative and stay inside `root`.
fn copy(from: &Path, to: &Path, root: &Path) -> Result<()> {
    let kind = from.symlink_metadata().doing("read", from)?.file_type();
    if kind.is_dir() {
        fs::create_dir_all(to).doing("create", to)?;
        for entry in fs::read_dir(from).doing("read", from)? {
            let entry = entry.doing("read", from)?;
            if entry.file_name() != ".git" {
                copy(&entry.path(), &to.join(entry.file_name()), root)?;
            }
        }
        Ok(())
    } else if kind.is_symlink() {
        let link = fs::read_link(from).doing("read", from)?;
        let inside = from.canonicalize().is_ok_and(|real| real.starts_with(root));
        if link.is_absolute() || !inside {
            return Err(Error::new(format!(
                "{} must be a relative link to something in the package",
                from.display()
            )));
        }
        std::os::unix::fs::symlink(link, to).doing("create", to)
    } else if kind.is_file() {
        fs::copy(from, to).map(drop).doing("copy", from)
    } else {
        Err(Error::new(format!(
            "{} is not a file, folder or link",
            from.display()
        )))
    }
}

/// Where a target's files are inside an environment's folder.
fn live(dir: &Path, target: &str) -> PathBuf {
    dir.join("live").join(target.replace(['{', '}'], ""))
}

/// Copies one mapped file or folder. Links that leave it would break in their new place, so
/// what they lead to is copied instead. The package has already been checked by [`copy`].
fn copy_live(from: &Path, to: &Path, root: &Path, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(Error::new(format!(
            "{} is nested too deeply, or links to itself",
            from.display()
        )));
    }
    if from.symlink_metadata().doing("read", from)?.is_symlink() {
        let real = from.canonicalize().doing("read", from)?;
        if real.starts_with(root) {
            let link = fs::read_link(from).doing("read", from)?;
            return std::os::unix::fs::symlink(link, to).doing("create", to);
        }
        if from.starts_with(&real) {
            return Err(Error::new(format!(
                "{} links to a folder it is in",
                from.display()
            )));
        }
        return copy_live(&real, to, &real, depth + 1);
    }
    if from.is_dir() {
        fs::create_dir_all(to).doing("create", to)?;
        for entry in fs::read_dir(from).doing("read", from)? {
            let entry = entry.doing("read", from)?;
            copy_live(&entry.path(), &to.join(entry.file_name()), root, depth + 1)?;
        }
        return Ok(());
    }
    fs::copy(from, to).map(drop).doing("copy", from)
}

/// Replaces placeholders in a file, or in every text file in a folder.
fn fill_in(path: &Path, values: &[(&str, String)]) -> Result<()> {
    let kind = path.symlink_metadata().doing("read", path)?.file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(path).doing("read", path)? {
            fill_in(&entry.doing("read", path)?.path(), values)?;
        }
    } else if kind.is_file()
        && let Ok(text) = fs::read_to_string(path)
        && text.contains("@DONBURI_")
    {
        let filled = values
            .iter()
            .fold(text, |t, (name, value)| t.replace(name, value));
        fs::write(path, filled).doing("write", path)?;
    }
    Ok(())
}

pub(crate) fn read_toml<T: for<'a> Deserialize<'a>>(path: &Path) -> Result<Option<T>> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text)
            .map(Some)
            .map_err(|e| Error::new(format!("{} is damaged: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).doing("read", path),
    }
}

/// Writes a file so that after a crash it is either the old one or the new one, never a mix.
pub(crate) fn write_toml(path: &Path, value: &impl Serialize) -> Result<()> {
    let text = toml::to_string_pretty(value)
        .map_err(|e| Error::new(format!("cannot write {}: {e}", path.display())))?;
    let dir = path.parent().expect("records are in a folder");
    fs::create_dir_all(dir).doing("create", dir)?;
    let new = path.with_extension("new");
    let mut file = File::create(&new).doing("write", &new)?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .doing("write", &new)?;
    fs::rename(&new, path).doing("write", path)?;
    File::open(dir)
        .and_then(|d| d.sync_all())
        .doing("save", dir)
}
