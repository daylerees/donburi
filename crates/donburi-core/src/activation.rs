//! Programs that the system starts by itself.
//!
//! A package such as mako tells D-Bus that it can show notifications. From then on D-Bus may
//! start it on every desktop of the user, before the program that should do the job is ready.
//!
//! During a session, such programs are held back with files in the runtime folder, which the
//! system empties at logout. On the user's normal desktop nothing is held back until they ask.

use std::{
    collections::BTreeSet,
    fs, io,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};

use crate::{
    adapter::Adapter,
    check,
    common::{Role, Start},
    store::{Doing, Env, Error, Paths, Result, Store, read_toml, write_toml},
    switch::{Switcher, aside},
};

/// Files made for the session that is running.
const SESSION: &str = "held-back.toml";
/// Units the user asked to stop on their normal desktop.
const ASKED: &str = "isolated.toml";
/// In place of a program: fails at once, so that whoever asks does not wait.
const NOTHING: &str = "Exec=/bin/sh -c \"exit 1\"\n";

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Held {
    #[serde(default)]
    files: Vec<PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Asked {
    #[serde(default)]
    units: BTreeSet<String>,
}

/// One of an environment's programs that can start by itself on any desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfStarter {
    pub name: String,
    /// The job it may take from another program.
    pub job: Role,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// It will be able to once it is installed.
    NotInstalled,
    /// It can now. Holds the systemd unit that would be stopped.
    Free(String),
    /// It can now, in a way that Donburi cannot stop.
    CannotStop,
    /// The user seems to use it on their normal desktop too, so it should stay.
    Yours,
    /// It cannot, because it was stopped: by Donburi, or by the user in another way.
    Stopped { by_donburi: bool },
}

impl SelfStarter {
    /// What the user should know, in one sentence.
    pub fn sentence(&self) -> String {
        let name = &self.name;
        let job = self.job.to_string().replace('-', " ");
        match self.state {
            State::NotInstalled => format!(
                "Once {name} is installed, it can start by itself on your normal desktop too, and take over {job} there"
            ),
            State::Free(_) => format!(
                "{name} can start by itself on your normal desktop too, and take over {job} there"
            ),
            State::CannotStop => format!(
                "{name} can start by itself on your normal desktop too, and take over {job} there. Donburi cannot stop that on this system"
            ),
            State::Yours => {
                format!(
                    "{name} can start by itself. You seem to use it yourself, so it is left alone"
                )
            }
            State::Stopped { .. } => {
                format!("{name} does not start by itself on your normal desktop")
            }
        }
    }
}

/// How D-Bus starts a program.
struct Service {
    name: String,
    unit: Option<String>,
    program: String,
}

fn services(paths: &Paths) -> Vec<Service> {
    let mut out = Vec::new();
    for dir in &paths.shared {
        let Ok(entries) = fs::read_dir(dir.join("dbus-1/services")) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(text) = fs::read_to_string(entry.path()) else {
                continue;
            };
            let get = |key: &str| {
                text.lines()
                    .find_map(|l| l.trim().strip_prefix(key)?.trim_start().strip_prefix('='))
                    .map(|v| v.trim().to_owned())
            };
            let Some(name) = get("Name") else { continue };
            out.push(Service {
                name,
                unit: get("SystemdService"),
                program: get("Exec")
                    .and_then(|e| e.split_whitespace().next().map(str::to_owned))
                    .unwrap_or_default(),
            });
        }
    }
    out
}

fn runs(service: &Service, adapter: &Adapter) -> bool {
    let a = &adapter.activation;
    let file = |p: &str| Path::new(p).file_name().map(ToOwned::to_owned);
    a.dbus_names.contains(&service.name)
        && (service
            .unit
            .as_ref()
            .is_some_and(|u| a.systemd_units.contains(u))
            || adapter
                .detect
                .binaries
                .iter()
                .any(|b| file(b) == file(&service.program)))
}

/// The user's own copy of a unit, or the link to nothing that stops one.
fn user_unit(paths: &Paths, unit: &str) -> PathBuf {
    paths.config.join("systemd/user").join(unit)
}

fn is_nothing(path: &Path) -> bool {
    fs::read_link(path).is_ok_and(|to| to == Path::new("/dev/null"))
}

/// Whether the user has set the program up for themselves.
fn is_yours(adapter: &Adapter, unit: Option<&str>, paths: &Paths) -> bool {
    let configured = adapter.config.iter().any(|c| {
        // Names such as Quickshell's differ per setup, and cannot be looked for here.
        let Some(path) = paths
            .resolve(&c.file)
            .ok()
            .filter(|_| !c.file.contains("{name}"))
        else {
            return false;
        };
        let own = path
            .canonicalize()
            .is_ok_and(|p| !p.starts_with(paths.envs()));
        // While an environment is linked, the user's file waits beside the link.
        let waiting = path
            .ancestors()
            .take_while(|p| p.starts_with(&paths.home) && *p != paths.home)
            .any(|p| aside(p).symlink_metadata().is_ok());
        own || waiting
    });
    let enabled = unit.is_some_and(|unit| {
        let own = user_unit(paths, unit);
        let folders = fs::read_dir(paths.config.join("systemd/user"));
        (own.exists() && !is_nothing(&own))
            || folders.into_iter().flatten().flatten().any(|f| {
                f.file_name().to_string_lossy().ends_with(".wants")
                    && f.path().join(unit).symlink_metadata().is_ok()
            })
    });
    configured || enabled
}

/// The programs of an environment that D-Bus can start on any desktop.
pub fn self_starters(env: &Env, paths: &Paths) -> Vec<SelfStarter> {
    let adapters = check::adapters(&env.dir.join("package"));
    let services = services(paths);
    let asked: Asked = read_toml(&paths.records().join(ASKED))
        .ok()
        .flatten()
        .unwrap_or_default();
    let manifest = env.effective();
    let mut out = Vec::new();
    for (key, _) in manifest.components.iter().filter(|(_, c)| c.enabled) {
        let id = manifest.components[key].adapter.as_ref().unwrap_or(key);
        let Some(a) = adapters.get(id).filter(|a| starts_itself(a)) else {
            continue;
        };
        let Some(job) = a.tool.provides.iter().find(|r| r.is_exclusive()) else {
            continue;
        };
        if a.activation.dbus_names.is_empty() {
            continue;
        }
        let service = services.iter().find(|s| runs(s, a));
        let installed = a
            .detect
            .binaries
            .iter()
            .any(|b| crate::session::on_path(b).is_some());
        let unit = service.and_then(|s| s.unit.as_deref());
        let state = match (service, unit) {
            (None, _) if installed => continue, // it does not register itself here
            (None, _) => State::NotInstalled,
            (_, Some(u)) if is_nothing(&user_unit(paths, u)) => State::Stopped {
                by_donburi: asked.units.contains(u),
            },
            _ if is_yours(a, unit, paths) => State::Yours,
            (_, Some(u)) => State::Free(u.to_owned()),
            (_, None) => State::CannotStop,
        };
        out.push(SelfStarter {
            name: a.tool.name.clone(),
            job: *job,
            state,
        });
    }
    out
}

/// Whether this is a program that runs all the time, and not one that opens on request.
fn starts_itself(adapter: &Adapter) -> bool {
    adapter.tool.default_start == Some(Start::Session)
}

/// Stops an environment's programs from starting by themselves on the normal desktop. Leaves
/// those that the user seems to use. Returns the names of the ones it stopped.
pub fn isolate(store: &Store, env: &Env) -> Result<Vec<String>> {
    let _lock = Switcher::open(store.clone())?;
    let paths = &store.paths;
    let record = paths.records().join(ASKED);
    let mut asked: Asked = read_toml(&record)?.unwrap_or_default();
    let mut stopped = Vec::new();
    let mut units = Vec::new();
    for s in self_starters(env, paths) {
        let State::Free(unit) = s.state else { continue };
        asked.units.insert(unit.clone());
        write_toml(&record, &asked)?;
        let link = user_unit(paths, &unit);
        make_folder(&link)?;
        symlink("/dev/null", &link).doing("create", &link)?;
        stopped.push(s.name);
        units.push(unit);
    }
    if !units.is_empty() {
        reload(paths, false);
        // It may be doing the job at this moment.
        let stop: Vec<_> = ["stop"]
            .into_iter()
            .chain(units.iter().map(String::as_str))
            .collect();
        systemctl(paths, &stop);
    }
    Ok(stopped)
}

/// Undoes [`isolate`]. Returns whether there was anything to undo.
pub fn allow(store: &Store, env: &Env) -> Result<bool> {
    let _lock = Switcher::open(store.clone())?;
    free(&store.paths, &units_of(env))
}

/// Undoes [`isolate`] for programs that no other environment has. For when `env` is removed.
pub(crate) fn forget(store: &Store, env: &Env) -> Result<bool> {
    let mut units = units_of(env);
    for other in store.list()?.iter().filter(|e| e.id() != env.id()) {
        for unit in units_of(other) {
            units.remove(&unit);
        }
    }
    free(&store.paths, &units)
}

fn units_of(env: &Env) -> BTreeSet<String> {
    let adapters = check::adapters(&env.dir.join("package"));
    env.manifest
        .components
        .iter()
        .filter_map(|(key, c)| adapters.get(c.adapter.as_ref().unwrap_or(key)))
        .flat_map(|a| a.activation.systemd_units.clone())
        .collect()
}

fn free(paths: &Paths, units: &BTreeSet<String>) -> Result<bool> {
    let record = paths.records().join(ASKED);
    let mut asked: Asked = read_toml(&record)?.unwrap_or_default();
    // Only what Donburi stopped: the user may have stopped others themselves.
    let ours: Vec<_> = asked.units.intersection(units).cloned().collect();
    for unit in &ours {
        let link = user_unit(paths, unit);
        if is_nothing(&link) {
            fs::remove_file(&link).doing("remove", &link)?;
        }
        asked.units.remove(unit);
        write_toml(&record, &asked)?;
    }
    if !ours.is_empty() {
        reload(paths, false);
    }
    Ok(!ours.is_empty())
}

/// Keeps D-Bus and systemd from starting desktop programs that the environment does not have,
/// or that Donburi starts itself with the environment's config.
pub(crate) fn hold_back(env: &Env, paths: &Paths) -> Result<()> {
    let adapters = check::adapters(&env.dir.join("package"));
    let manifest = env.effective();
    // The environment may count on the system to start these.
    let left: BTreeSet<&String> = manifest
        .components
        .iter()
        .filter(|(_, c)| c.enabled)
        .filter_map(|(key, c)| Some((c, adapters.get(c.adapter.as_ref().unwrap_or(key))?)))
        .filter(|(c, a)| c.start.or(a.tool.default_start) != Some(Start::Session))
        .flat_map(|(_, a)| {
            a.activation
                .dbus_names
                .iter()
                .chain(&a.activation.systemd_units)
        })
        .collect();

    let mut files = BTreeSet::new();
    for a in adapters.values().filter(|a| starts_itself(a)) {
        for name in a.activation.dbus_names.iter().filter(|n| !left.contains(n)) {
            let file = format!("dbus-1/services/{name}.service");
            let text = format!("[D-BUS Service]\nName={name}\n{NOTHING}");
            files.insert((paths.runtime.join(file), Some(text)));
        }
        for unit in a
            .activation
            .systemd_units
            .iter()
            .filter(|u| !left.contains(u))
        {
            files.insert((paths.runtime.join("systemd/user").join(unit), None));
        }
    }
    files.retain(|(f, _)| f.symlink_metadata().is_err()); // somebody else's
    let held = Held {
        files: files.iter().map(|(f, _)| f.clone()).collect(),
    };
    write_toml(&paths.records().join(SESSION), &held)?;
    for (file, text) in &files {
        make_folder(file)?;
        match text {
            Some(text) => fs::write(file, text),
            None => symlink("/dev/null", file),
        }
        .doing("create", file)?;
    }
    reload(paths, true);
    Ok(())
}

/// Undoes [`hold_back`]. Returns whether there was anything to undo.
pub(crate) fn let_go(paths: &Paths) -> Result<bool> {
    let record = paths.records().join(SESSION);
    let Some(held) = read_toml::<Held>(&record)? else {
        return Ok(false);
    };
    for file in &held.files {
        let ours = is_nothing(file) || fs::read_to_string(file).is_ok_and(|t| t.contains(NOTHING));
        if ours {
            fs::remove_file(file).doing("remove", file)?;
        }
    }
    reload(paths, true);
    fs::remove_file(&record).doing("remove", &record)?;
    Ok(true)
}

fn make_folder(file: &Path) -> Result<()> {
    let folder = file.parent().unwrap_or(file);
    fs::create_dir_all(folder).doing("create", folder)
}

/// Has systemd and D-Bus read their files again. Without them there is nothing to do.
fn reload(paths: &Paths, dbus: bool) {
    systemctl(paths, &["daemon-reload"]);
    if dbus && is_real(paths) {
        let name = "org.freedesktop.DBus";
        let path = "/org/freedesktop/DBus";
        let sent = quietly(
            "dbus-send",
            &[
                "--session",
                "--print-reply",
                &format!("--dest={name}"),
                path,
                &format!("{name}.ReloadConfig"),
            ],
        );
        if sent.is_err() {
            let _ = quietly(
                "busctl",
                &["--user", "call", name, path, name, "ReloadConfig"],
            );
        }
    }
}

fn systemctl(paths: &Paths, arguments: &[&str]) {
    if is_real(paths) && Path::new("/run/systemd/system").exists() {
        let _ = quietly("systemctl", &[&["--user"], arguments].concat());
    }
}

/// Whether these are the folders of whoever runs this, and not some made for a test. Only then
/// may their running system be told anything.
pub(crate) fn is_real(paths: &Paths) -> bool {
    !cfg!(test)
        && Paths::from_env().is_ok_and(|p| p.config == paths.config && p.runtime == paths.runtime)
}

fn quietly(program: &str, arguments: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(io::Error::other(s.to_string())),
        Err(e) => Err(e),
    }
    .map_err(|e| Error::new(format!("cannot run {program}: {e}")))
}

#[cfg(test)]
mod tests;
