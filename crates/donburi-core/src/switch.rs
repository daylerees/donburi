//! Switching environments by linking their files into the home folder.
//!
//! Nothing of the user's is ever deleted. A file in the way is renamed to a hidden neighbour,
//! `.<name>.donburi-original`, and renamed back when its link goes. A neighbour is used, not a
//! backup folder, because renaming within a folder works on any filesystem and in one step.
//!
//! Each link is written to `state.toml` *before* it is made. So after a crash at any point, the
//! records list everything that might have been touched, and [`Switcher::undo`] can tell from
//! the files themselves how far each one got.

use std::{
    fs::{self, File},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    activation,
    check::{self, Severity},
    session,
    store::{Doing, Env, Error, Link, Paths, Result, Store, exists, read_toml, write_toml},
};

/// What the home folder shows: the user's own files, or an environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Desktop {
    /// The user's own files, with nothing from Donburi.
    Original,
    /// An environment, by id, with every file linked.
    Environment(String),
    /// A running Donburi session, by id. Only files that cannot be used from Donburi's own
    /// folder are linked, and only until the session ends.
    Session(String),
}

/// A link that was made, or was about to be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Made {
    target: PathBuf,
    source: PathBuf,
    /// Where the user's own file was moved, if there was one.
    original: Option<PathBuf>,
    /// Folders made to hold the link, outermost first.
    folders: Vec<PathBuf>,
}

/// `state.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    current: Desktop,
    /// What `rollback` returns to.
    previous: Option<Desktop>,
    /// Set while a switch is under way. Still set later only if it was interrupted.
    #[serde(default)]
    switching: bool,
    /// Set during a session: what to return to when it ends.
    #[serde(default)]
    after_session: Option<Desktop>,
    #[serde(default)]
    links: Vec<Made>,
}

impl Default for State {
    fn default() -> Self {
        State {
            current: Desktop::Original,
            previous: None,
            switching: false,
            after_session: None,
            links: Vec::new(),
        }
    }
}

/// What Donburi's records say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub current: Desktop,
    pub previous: Option<Desktop>,
    /// A switch or session was cut short. `recover` puts `current` back.
    pub interrupted: bool,
    /// Links that are no longer in place, usually because a program replaced the file.
    pub replaced: Vec<PathBuf>,
}

/// One change a switch would make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A link goes, and the user's own file returns if there was one.
    Restore(PathBuf),
    /// A link is made, after moving aside what is there.
    Link {
        target: PathBuf,
        moves_original: bool,
    },
    /// A link is pointed at another environment.
    Repoint(PathBuf),
}

/// Changes what the home folder shows. Holds a lock, so only one can exist at a time.
pub struct Switcher {
    store: Store,
    state: State,
    _lock: File,
    #[cfg(test)]
    fault: Option<(usize, bool)>,
}

/// Reads the records without locking or changing anything.
pub fn status(paths: &Paths) -> Result<Status> {
    let state: State = read_toml(&paths.records().join("state.toml"))?.unwrap_or_default();
    let replaced = state
        .links
        .iter()
        .filter(|l| !is_ours(&l.target, paths))
        .map(|l| l.target.clone())
        .collect();
    Ok(Status {
        current: state.current,
        previous: state.previous,
        interrupted: state.switching
            || (state.after_session.is_some() && !session::is_running(paths)),
        replaced,
    })
}

/// Whether a path is a link into Donburi's store.
fn is_ours(path: &Path, paths: &Paths) -> bool {
    fs::read_link(path).is_ok_and(|to| to.starts_with(paths.envs()))
}

/// Where the user's own file goes while a link has its place.
pub(crate) fn aside(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!(".{name}.donburi-original"))
}

/// Two folders change places in one step, so that a crash leaves one of them and never neither.
fn exchange(a: &Path, b: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    if renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).is_ok() {
        return Ok(());
    }
    // Some file systems cannot, and need three steps.
    let name = a.file_name().unwrap_or_default().to_string_lossy();
    let aside = a.with_file_name(format!(".{name}.moving"));
    fs::rename(a, &aside).doing("move", a)?;
    if let Err(e) = fs::rename(b, a) {
        fs::rename(&aside, a).doing("move back", a)?;
        return Err(e).doing("move", b);
    }
    fs::rename(&aside, b).doing("move", &aside)
}

impl Switcher {
    /// Takes the lock and reads the records.
    pub fn open(store: Store) -> Result<Self> {
        let records = store.paths.records();
        fs::create_dir_all(&records).doing("create", &records)?;
        let path = records.join("lock");
        let lock = File::create(&path).doing("open", &path)?;
        // Commands are short, and login may run `recover` and `session` at the same moment.
        let end = Instant::now() + Duration::from_secs(2);
        while lock.try_lock().is_err() {
            if Instant::now() > end {
                return Err(Error::new(
                    "another Donburi command is running. Try again when it is done",
                ));
            }
            sleep(Duration::from_millis(20));
        }
        let state = read_toml(&records.join("state.toml"))?.unwrap_or_default();
        Ok(Switcher {
            store,
            state,
            _lock: lock,
            #[cfg(test)]
            fault: None,
        })
    }

    /// Called before every change to the disk, so tests can fail or "crash" at each one.
    fn step(&mut self) -> Result<()> {
        #[cfg(test)]
        if let Some((left, crash)) = &mut self.fault {
            if *left == 0 {
                let crash = *crash;
                if !crash {
                    self.fault = None; // a plain failure happens once
                }
                return Err(if crash {
                    Error::crash()
                } else {
                    Error::new("made to fail")
                });
            }
            *left -= 1;
        }
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        self.step()?;
        write_toml(&self.store.paths.records().join("state.toml"), &self.state)
    }

    fn ready(&self) -> Result<()> {
        if self.state.switching {
            return Err(Error::new(
                "the last switch was interrupted. Run `donburi recover` first",
            ));
        }
        if self.state.after_session.is_some() {
            return Err(Error::new(if session::is_running(&self.store.paths) {
                "a Donburi session is running. Log out of it first"
            } else {
                "the last Donburi session did not end properly. Run `donburi recover` first"
            }));
        }
        Ok(())
    }

    fn links_of(&self, desktop: &Desktop) -> Result<Vec<Link>> {
        match desktop {
            Desktop::Original => Ok(Vec::new()),
            Desktop::Environment(id) => self.store.load(id)?.links(&self.store.paths),
            Desktop::Session(id) => session::links(&self.store.load(id)?, &self.store.paths),
        }
    }

    /// What switching would change, without changing it.
    pub fn plan(&self, to: &Desktop) -> Result<Vec<Change>> {
        self.ready()?;
        let wanted = self.links_of(to)?;
        let mut changes = Vec::new();
        for made in &self.state.links {
            if !wanted.iter().any(|w| w.target == made.target) {
                changes.push(Change::Restore(made.target.clone()));
            }
        }
        for link in wanted {
            match self.state.links.iter().find(|m| m.target == link.target) {
                Some(m) if m.source == link.source => {}
                Some(_) => changes.push(Change::Repoint(link.target)),
                None => {
                    // Under a link that is about to go, look at the original that will return.
                    let covering = self
                        .state
                        .links
                        .iter()
                        .find_map(|m| Some((m, link.target.strip_prefix(&m.target).ok()?)));
                    let own = match covering {
                        Some((m, rest)) => {
                            m.original.as_ref().is_some_and(|o| exists(&o.join(rest)))
                        }
                        None => exists(&link.target),
                    };
                    changes.push(Change::Link {
                        target: link.target,
                        moves_original: own,
                    });
                }
            }
        }
        Ok(changes)
    }

    /// Switches to an environment or back to the user's own files. If it fails, everything is
    /// put back as it was.
    pub fn switch(&mut self, to: &Desktop) -> Result<()> {
        self.ready()?;
        if let Desktop::Environment(id) = to {
            sound(&self.store.load(id)?)?;
        }
        let links = self.links_of(to)?;
        self.apply(to, &links)
    }

    /// Returns to what was shown before the last switch.
    pub fn rollback(&mut self) -> Result<Desktop> {
        self.ready()?;
        let to = self
            .state
            .previous
            .clone()
            .ok_or_else(|| Error::new("there is nothing to go back to yet"))?;
        self.switch(&to)?;
        Ok(to)
    }

    /// Makes the few links a session needs.
    pub(crate) fn begin_session(&mut self, env: &Env) -> Result<()> {
        self.ready()?;
        sound(env)?;
        let to = Desktop::Session(env.id().to_owned());
        let links = self.links_of(&to)?;
        self.apply(&to, &links)
    }

    /// Returns to what was in use before the session, also after a crash part-way. Returns
    /// whether there was anything to do.
    pub(crate) fn end_session(&mut self) -> Result<bool> {
        let recovered = self.recover()?;
        let Some(to) = self.state.after_session.clone() else {
            return Ok(recovered);
        };
        let links = self.links_of(&to)?;
        self.apply(&to, &links)?;
        Ok(true)
    }

    /// Turns a component on or off, and updates the links if its environment is in use.
    ///
    /// During a session this only saves the choice, which then counts from the next one.
    pub fn set_enabled(&mut self, env: &Env, component: &str, on: bool) -> Result<()> {
        if !session::is_running(&self.store.paths) {
            self.ready()?;
        }
        let Some(c) = env.manifest.components.get(component) else {
            let known: Vec<_> = env.manifest.components.keys().map(String::as_str).collect();
            return Err(Error::new(format!(
                "`{}` has no component called `{component}`. It has: {}",
                env.id(),
                known.join(", ")
            )));
        };
        let mut env = env.clone();
        if c.enabled == on {
            env.settings.components.remove(component);
        } else {
            env.settings.components.insert(component.to_owned(), on);
        }
        sound(&env)?;
        let desktop = Desktop::Environment(env.id().to_owned());
        if self.state.current == desktop {
            let links = env.links(&self.store.paths)?;
            self.apply(&desktop, &links)?;
        }
        env.save_settings()
    }

    /// Whether an environment can be removed now, and if not, why.
    pub fn may_remove(&self, env: &Env) -> Result<()> {
        self.ready()?;
        if self.state.current == Desktop::Environment(env.id().to_owned()) {
            return Err(Error::new(format!(
                "`{}` is in use. Switch to another, or run `donburi off`",
                env.id()
            )));
        }
        Ok(())
    }

    /// Deletes an environment that is not in use, with the user's changes to it.
    pub fn remove(&mut self, env: &Env) -> Result<()> {
        self.may_remove(env)?;
        let desktop = Desktop::Environment(env.id().to_owned());
        if self.state.previous.as_ref() == Some(&desktop) {
            self.state.previous = None;
            self.save()?;
        }
        activation::forget(&self.store, env)?;
        self.store.delete(env)
    }

    /// Changes places between an environment's folder and another version of it. The old one is
    /// then kept as the previous version.
    pub(crate) fn replace(&mut self, env: &Env, new: &Path) -> Result<()> {
        let linked = Desktop::Environment(env.id().to_owned());
        let running = Desktop::Session(env.id().to_owned());
        // Another environment's session does not stand in the way.
        if session::is_running(&self.store.paths) && !self.state.switching {
            if self.state.current == running || self.state.after_session.as_ref() == Some(&linked) {
                return Err(Error::new(format!(
                    "`{}` is running. Log out of it first",
                    env.id()
                )));
            }
        } else {
            self.ready()?;
        }
        exchange(&env.dir, new)?;
        if self.state.current == linked {
            let done = self
                .links_of(&linked)
                .and_then(|links| self.apply(&linked, &links));
            if let Err(e) = done {
                exchange(&env.dir, new)?;
                self.put_back()?;
                return Err(e);
            }
        }
        let previous = env.previous();
        if new != previous {
            if exists(&previous) {
                fs::remove_dir_all(&previous).doing("remove", &previous)?;
            }
            fs::rename(new, &previous).doing("create", &previous)?;
        }
        Ok(())
    }

    /// Puts things right after an interrupted switch. Returns whether there was one.
    pub(crate) fn recover(&mut self) -> Result<bool> {
        if !self.state.switching {
            return Ok(false);
        }
        self.put_back()?;
        Ok(true)
    }

    fn apply(&mut self, to: &Desktop, links: &[Link]) -> Result<()> {
        self.state.switching = true;
        let result = self
            .save()
            .and_then(|()| self.relink(links))
            .and_then(|()| {
                let before = self.state.clone();
                if self.state.current != *to {
                    let from = std::mem::replace(&mut self.state.current, to.clone());
                    // Sessions come and go without counting as something to roll back to.
                    if matches!(to, Desktop::Session(_)) {
                        self.state.after_session = Some(from);
                    } else if self.state.after_session.take().is_none() {
                        self.state.previous = Some(from);
                    }
                }
                self.state.switching = false;
                self.save().inspect_err(|_| self.state = before)
            });
        let Err(error) = result else { return Ok(()) };
        if error.crash {
            return Err(error);
        }
        match self.put_back() {
            Ok(()) => Err(Error::new(format!("{error}. Nothing was changed"))),
            Err(e) if e.crash => Err(e),
            Err(e) => Err(Error::new(format!(
                "{error}. Putting things back also failed: {e}. Fix that, then run `donburi recover`"
            ))),
        }
    }

    /// Returns to `state.current` from any point in a switch.
    fn put_back(&mut self) -> Result<()> {
        let links = self.links_of(&self.state.current.clone())?;
        self.relink(&links)?;
        self.state.switching = false;
        self.save()
    }

    /// Makes the links in place exactly `wanted`.
    fn relink(&mut self, wanted: &[Link]) -> Result<()> {
        // Links that go or were replaced come first: one may be inside a folder that is wanted next.
        for made in self.state.links.clone().iter().rev() {
            let stays = wanted.iter().any(|w| w.target == made.target)
                && is_ours(&made.target, &self.store.paths);
            if !stays {
                self.undo(made)?;
                self.state.links.retain(|l| l.target != made.target);
                self.save()?;
            }
        }
        for link in wanted {
            match self
                .state
                .links
                .iter()
                .position(|m| m.target == link.target)
            {
                Some(n) => self.repoint(n, link)?,
                None => self.make(link)?,
            }
        }
        Ok(())
    }

    fn repoint(&mut self, n: usize, link: &Link) -> Result<()> {
        if fs::read_link(&link.target).is_ok_and(|to| to == link.source)
            && self.state.links[n].source == link.source
        {
            return Ok(());
        }
        self.state.links[n].source = link.source.clone();
        self.save()?;
        // Renaming over the old link means programs never find it missing.
        let new = link.target.with_file_name(".donburi-new");
        let _ = fs::remove_file(&new);
        self.step()?;
        symlink(&link.source, &new).doing("create", &new)?;
        fs::rename(&new, &link.target).doing("replace", &link.target)
    }

    fn make(&mut self, link: &Link) -> Result<()> {
        let Link { target, source } = link;
        if !exists(source) {
            return Err(Error::new(format!("{} is missing", source.display())));
        }
        let folders: Vec<PathBuf> = {
            let mut missing: Vec<_> = target
                .ancestors()
                .skip(1)
                .take_while(|p| !exists(p))
                .map(Path::to_owned)
                .collect();
            missing.reverse();
            missing
        };
        let holder = target
            .ancestors()
            .skip(1)
            .find(|p| exists(p))
            .unwrap_or(Path::new("/"));
        let holder = holder.canonicalize().doing("read", holder)?;
        if self
            .store
            .paths
            .envs()
            .canonicalize()
            .is_ok_and(|envs| holder.starts_with(envs))
        {
            return Err(Error::new(format!(
                "{} is inside another linked folder",
                target.display()
            )));
        }
        let nix = Path::new("/nix/store");
        if holder.starts_with(nix) || fs::read_link(target).is_ok_and(|to| to.starts_with(nix)) {
            return Err(Error::new(format!(
                "{} is managed by Nix or Home Manager, which Donburi does not support yet",
                target.display()
            )));
        }
        let original = aside(target);
        if exists(&original) {
            return Err(Error::new(format!(
                "{} already exists and may be your own file. Move it elsewhere first",
                original.display()
            )));
        }
        if is_ours(target, &self.store.paths) {
            // Left from records that were lost. It holds nothing of the user's.
            self.step()?;
            fs::remove_file(target).doing("remove", target)?;
        }
        let moves = exists(target);
        self.state.links.push(Made {
            target: target.clone(),
            source: source.clone(),
            original: moves.then(|| original.clone()),
            folders: folders.clone(),
        });
        self.save()?;
        for folder in &folders {
            self.step()?;
            fs::create_dir(folder).doing("create", folder)?;
        }
        if moves {
            self.step()?;
            fs::rename(target, &original).doing("move aside", target)?;
        }
        self.step()?;
        symlink(source, target).doing("link", target)
    }

    /// Removes one link and returns the user's own file. Right from any point `make` reached,
    /// and safe to repeat.
    fn undo(&mut self, made: &Made) -> Result<()> {
        let Made {
            target,
            source,
            original,
            folders,
        } = made;
        let moved = original.as_ref().filter(|o| exists(o));
        if is_ours(target, &self.store.paths) {
            self.step()?;
            fs::remove_file(target).doing("remove", target)?;
        } else if exists(target) {
            if original.is_some() && moved.is_none() {
                return Ok(()); // the user's own file, not moved yet or already returned
            }
            // Many programs save by writing a new file over the old one, which replaces the link.
            // It is this environment's file, so keep it there.
            let is_file = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_file());
            if !is_file(target) || !is_file(source) {
                return Err(Error::new(format!(
                    "{} is no longer Donburi's link. Move it elsewhere first",
                    target.display()
                )));
            }
            let new = source.with_file_name(".donburi-new");
            self.step()?;
            fs::copy(target, &new).doing("copy", target)?;
            fs::rename(&new, source).doing("save", source)?;
            self.step()?;
            fs::remove_file(target).doing("remove", target)?;
        }
        if let Some(original) = moved {
            self.step()?;
            fs::rename(original, target).doing("put back", target)?;
        }
        for folder in folders.iter().rev() {
            let _ = fs::remove_dir(folder); // stays if something else is in it now
        }
        Ok(())
    }
}

/// Checks an environment with the user's choices applied, such as two programs now clashing.
fn sound(env: &Env) -> Result<()> {
    let problems = check::check_manifest(&env.effective(), &env.dir.join("package"), false);
    let errors: Vec<_> = problems
        .iter()
        .filter(|p| p.severity == Severity::Error)
        .map(ToString::to_string)
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(Error::new(errors.join("\n")))
    }
}

#[cfg(test)]
mod tests;
