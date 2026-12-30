//! Running an environment as its own login session.
//!
//! The compositor and its components are pointed at the environment's own config, so the user's
//! stays where it is. Only what cannot be pointed elsewhere is linked, until the session ends.
//!
//! Three processes are involved. `donburi session` starts the compositor, waits, and cleans up.
//! The compositor, once ready, runs `donburi session-started` through a wrapper config, so that
//! components inherit its display and control sockets. That process owns the components and
//! stops them when told to.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use signal_hook::{
    consts::{SIGCHLD, SIGHUP, SIGINT, SIGTERM},
    iterator::Signals,
};

use crate::{
    activation,
    adapter::{Adapter, Config, Display},
    appearance, check,
    common::Start,
    manifest::{Component, FileMap},
    store::{Doing, Env, Error, Link, Paths, Result, Store, exists},
    switch::Switcher,
};

/// Names the session's environment to `donburi session-started`.
pub const VARIABLE: &str = "DONBURI_SESSION";
/// Largest file searched for mentions of a target.
const SCAN_LIMIT: u64 = 2 * 1024 * 1024;

/// How an environment is used without its files being in their usual places.
#[derive(Debug, Default)]
struct Placement {
    links: Vec<Link>,
    variables: BTreeMap<String, String>,
    /// Start commands, by component. Only components that Donburi starts are here.
    commands: BTreeMap<String, Vec<String>>,
}

/// A program's config in the environment's folder.
struct Found<'a> {
    config: &'a Config,
    file: PathBuf,
    /// The target of its folder, for example `{config}/waybar`.
    folder: String,
}

impl Found<'_> {
    fn fill_in(&self, text: &str, name: &str) -> String {
        let folder = self.file.parent().unwrap_or(&self.file);
        text.replace("{config-file}", &self.file.to_string_lossy())
            .replace("{config-dir}", &folder.to_string_lossy())
            .replace("{name}", name)
    }

    /// Arguments that point the program at this config.
    fn arguments(&self, adapter: &Adapter, name: &str) -> Vec<String> {
        let Some(direct) = &adapter.direct else {
            return Vec::new();
        };
        let optional = direct
            .optional
            .iter()
            .filter(|o| self.file.with_file_name(&o.file).exists());
        direct
            .arguments
            .iter()
            .chain(optional.flat_map(|o| &o.arguments))
            .map(|a| self.fill_in(a, name))
            .collect()
    }
}

/// The first of a program's config formats that the environment has.
fn find<'a>(env: &Env, adapter: &'a Adapter, name: &str) -> Option<Found<'a>> {
    adapter.config.iter().find_map(|config| {
        let target = config.file.replace("{name}", name);
        let file = env.live(&target);
        let folder = target.rsplit_once('/')?.0.to_owned();
        file.exists().then_some(Found {
            config,
            file,
            folder,
        })
    })
}

fn placement(env: &Env, paths: &Paths) -> Result<Placement> {
    let adapters = check::adapters(&env.dir.join("package"));
    let manifest = env.effective();
    let mut out = Placement::default();
    let mut wanted: Vec<(&FileMap, bool)> = manifest.files.iter().map(|f| (f, false)).collect();

    let mut place =
        |adapter: &Adapter, name: &str, starts: bool, files: &'_ [FileMap]| -> Vec<bool> {
            let found = find(env, adapter, name);
            let direct = adapter
                .direct
                .as_ref()
                .filter(|d| starts || !d.variables.is_empty());
            if let (Some(found), Some(direct)) = (&found, direct) {
                for (key, value) in &direct.variables {
                    out.variables
                        .insert(key.clone(), found.fill_in(value, name));
                }
                return files
                    .iter()
                    .map(|f| format!("{}/", f.target).starts_with(&format!("{}/", found.folder)))
                    .collect();
            }
            vec![false; files.len()]
        };

    let compositor = compositor(&adapters, &manifest.environment.compositor)?;
    let direct = place(compositor, "", true, &manifest.environment.files);
    wanted.extend(manifest.environment.files.iter().zip(direct));
    let mut commands = BTreeMap::new();
    // Configs that a program reads from the usual place, wherever the package maps them.
    let mut needed: Vec<String> = Vec::new();
    for (key, c) in manifest.components.iter().filter(|(_, c)| c.enabled) {
        let id = c.adapter.as_ref().unwrap_or(key);
        let adapter = adapters
            .get(id)
            .ok_or_else(|| Error::new(format!("there is no adapter called `{id}`")))?;
        let started = c.start.or(adapter.tool.default_start) == Some(Start::Session);
        let name = c.config.as_deref().unwrap_or_default();
        // A command of the author's own takes no extra arguments, so its config has to be linked.
        let direct = place(adapter, name, started && c.command.is_none(), &c.files);
        wanted.extend(c.files.iter().zip(direct));
        let points = adapter
            .direct
            .as_ref()
            .is_some_and(|d| !d.variables.is_empty() || (started && c.command.is_none()));
        if !points && let Some(found) = find(env, adapter, name) {
            needed.push(found.config.file.replace("{name}", name));
        }
        if started && let Some(command) = command(env, paths, c, adapter, name) {
            commands.insert(key.clone(), command);
        }
    }
    out.commands = commands;

    let mentioned = mentioned(env, paths, &wanted)?;
    for (f, direct) in wanted {
        let covers =
            |file: &String| *file == f.target || file.starts_with(&format!("{}/", f.target));
        if f.link
            .unwrap_or(!direct || mentioned.contains(first(&f.target)) || needed.iter().any(covers))
        {
            out.links.push(Link {
                target: paths.resolve(&f.target)?,
                source: env.live(&f.target),
            });
        }
    }
    Ok(out)
}

fn command(
    env: &Env,
    paths: &Paths,
    c: &Component,
    adapter: &Adapter,
    name: &str,
) -> Option<Vec<String>> {
    if let Some(command) = &c.command {
        return Some(command.iter().map(|w| find_files(env, paths, w)).collect());
    }
    let start = adapter.commands.start.as_ref()?;
    let binaries = &adapter.detect.binaries;
    let binary = binaries
        .iter()
        .find(|b| on_path(b).is_some())
        .or(binaries.first())?;
    let mut command: Vec<_> = start
        .iter()
        .map(|w| w.replace("{name}", name).replace("{binary}", binary))
        .collect();
    if let Some(found) = find(env, adapter, name) {
        // Quickshell takes either a name or a path, never both.
        if adapter.direct.is_some() && start.iter().any(|w| w.contains("{name}")) {
            command.truncate(1);
        }
        command.extend(found.arguments(adapter, name));
    }
    Some(command)
}

/// Replaces a target in one word of a command with where the file is.
fn find_files(env: &Env, paths: &Paths, word: &str) -> String {
    for base in ["{config}/", "{data}/", "{home}/"] {
        if let Some(n) = word.find(base) {
            let target = &word[n..];
            let live = env.live(target);
            let place = if live.exists() {
                live
            } else {
                paths.resolve(target).unwrap_or(live)
            };
            return format!("{}{}", &word[..n], place.display());
        }
    }
    word.to_owned()
}

/// The links a session of this environment needs.
pub(crate) fn links(env: &Env, paths: &Paths) -> Result<Vec<Link>> {
    Ok(placement(env, paths)?.links)
}

/// The base and first folder of a target: `{config}/waybar` for `{config}/waybar/style.css`.
fn first(target: &str) -> &str {
    let mut slashes = target.match_indices('/').map(|(n, _)| n).skip(1);
    slashes.next().map_or(target, |n| &target[..n])
}

/// Which of these targets some file in the environment refers to by its usual place, such as a
/// script that reads `~/.config/waybar/colors.css`.
fn mentioned(env: &Env, paths: &Paths, files: &[(&FileMap, bool)]) -> Result<BTreeSet<String>> {
    let mut wanted = Vec::new();
    for target in files
        .iter()
        .map(|(f, _)| first(&f.target))
        .collect::<BTreeSet<_>>()
    {
        let (base, name) = target.split_once('/').unwrap_or_default();
        let mut forms = vec![paths.resolve(target)?.to_string_lossy().into_owned()];
        forms.extend(match base {
            "{config}" => vec![
                format!(".config/{name}"),
                format!("CONFIG_HOME/{name}"),
                format!("CONFIG_HOME}}/{name}"),
            ],
            "{data}" => vec![
                format!(".local/share/{name}"),
                format!("DATA_HOME/{name}"),
                format!("DATA_HOME}}/{name}"),
            ],
            _ => vec![
                format!("~/{name}"),
                format!("HOME/{name}"),
                format!("HOME}}/{name}"),
            ],
        });
        wanted.push((target.to_owned(), forms));
    }
    let mut out = BTreeSet::new();
    for (f, _) in files {
        search(&env.live(&f.target), &wanted, &mut out);
    }
    Ok(out)
}

fn search(path: &Path, wanted: &[(String, Vec<String>)], out: &mut BTreeSet<String>) {
    if path.is_dir() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            let own = entry.file_name().to_string_lossy().starts_with(".donburi-");
            if !own && !entry.path().is_symlink() {
                search(&entry.path(), wanted, out);
            }
        }
    } else if path.metadata().is_ok_and(|m| m.len() <= SCAN_LIMIT)
        && let Ok(text) = fs::read_to_string(path)
    {
        for (target, forms) in wanted {
            if forms.iter().any(|form| has_path(&text, form)) {
                out.insert(target.clone());
            }
        }
    }
}

/// Whether `text` has `path`, and not only as the start of a longer name.
fn has_path(text: &str, path: &str) -> bool {
    text.match_indices(path).any(|(n, _)| {
        let next = text[n + path.len()..].chars().next();
        !next.is_some_and(|c| c.is_alphanumeric() || "-_.".contains(c))
    })
}

fn compositor<'a>(adapters: &'a BTreeMap<String, Adapter>, id: &str) -> Result<&'a Adapter> {
    adapters
        .get(id)
        .ok_or_else(|| Error::new(format!("there is no adapter called `{id}`")))
}

/// Finds a program on the `PATH`.
pub(crate) fn on_path(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        return Path::new(program).is_file().then(|| program.into());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|p| p.is_file())
}

fn version(adapter: &Adapter) -> Option<String> {
    let command = adapter.detect.version.as_ref()?;
    let output = Command::new(command.first()?)
        .args(&command[1..])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|w| w.trim_matches('.'))
        .find(|w| w.contains('.'))
        .map(str::to_owned)
}

/// What starting a session takes, worked out before anything is changed.
struct Launch {
    command: Vec<String>,
    variables: BTreeMap<String, String>,
    wrapper: (PathBuf, String),
}

fn prepare(env: &Env, paths: &Paths, donburi: &Path) -> Result<Launch> {
    let adapters = check::adapters(&env.dir.join("package"));
    let adapter = compositor(&adapters, &env.manifest.environment.compositor)?;
    let name = &adapter.tool.name;
    let session = adapter
        .session
        .as_ref()
        .ok_or_else(|| Error::new(format!("{name} has no [session]")))?;
    if !adapter.detect.binaries.iter().any(|b| on_path(b).is_some()) {
        return Err(Error::new(format!("{name} is not installed")));
    }
    let found = find(env, adapter, "")
        .ok_or_else(|| Error::new(format!("the environment has no {name} config")))?;
    if let Some(version) = version(adapter) {
        for (range, what) in [
            (&found.config.versions, "its config format"),
            (&env.manifest.environment.versions, "the package"),
        ] {
            if let Some(range) = range
                && range.contains(&version) == Some(false)
            {
                return Err(Error::new(format!(
                    "{name} {version} is installed, but {what} needs {range}"
                )));
            }
        }
    }
    let wrapper = found
        .config
        .wrapper
        .as_ref()
        .filter(|_| adapter.direct.is_some())
        .ok_or_else(|| {
            Error::new(format!(
                "Donburi sessions do not support {name} yet. `donburi switch` still links its files"
            ))
        })?;
    if session.display == Display::X11 && std::env::var_os("DISPLAY").is_none() {
        return Err(Error::new(format!(
            "{name} needs an X server. Use its own login entry, from `donburi login-entry`"
        )));
    }
    let donburi = donburi.to_string_lossy();
    // It goes into configs in several languages, none of which are quoted here.
    if !donburi
        .chars()
        .all(|c| c.is_alphanumeric() || "/._-+".contains(c))
    {
        return Err(Error::new(format!(
            "Donburi is at {donburi}. Move it to a path without spaces or symbols"
        )));
    }
    let file = match found.file.extension() {
        Some(e) => format!(".donburi-session.{}", e.to_string_lossy()),
        None => ".donburi-session".into(),
    };
    let text = wrapper
        .replace("{path}", &found.file.to_string_lossy())
        .replace("{command}", &format!("{donburi} session-started"));
    let wrapped = Found {
        config: found.config,
        file: found.file.with_file_name(file),
        folder: found.folder,
    };

    let systemd = Path::new("/run/systemd/system").exists();
    let mut command = match &session.command_without_systemd {
        Some(other) if !systemd => other.clone(),
        _ => session.command.clone(),
    };
    command.extend(wrapped.arguments(adapter, ""));

    let mut variables = placement(env, paths)?.variables;
    for (key, value) in adapter.direct.iter().flat_map(|d| &d.variables) {
        variables.insert(key.clone(), wrapped.fill_in(value, ""));
    }
    variables.extend(env.manifest.environment.variables.clone());
    let look = &env.manifest.appearance;
    variables.extend(
        look.cursor_theme
            .iter()
            .map(|t| ("XCURSOR_THEME".to_owned(), t.clone())),
    );
    variables.extend(
        look.cursor_size
            .iter()
            .map(|s| ("XCURSOR_SIZE".to_owned(), s.to_string())),
    );
    variables.insert("XDG_CURRENT_DESKTOP".into(), session.desktop_name.clone());
    variables.insert("XDG_SESSION_DESKTOP".into(), session.desktop_name.clone());
    variables.insert(VARIABLE.into(), env.id().into());
    Ok(Launch {
        command,
        variables,
        wrapper: (wrapped.file, text),
    })
}

fn lock(paths: &Paths) -> Result<Option<File>> {
    let records = paths.records();
    fs::create_dir_all(&records).doing("create", &records)?;
    let path = records.join("session.lock");
    let file = File::create(&path).doing("open", &path)?;
    Ok(file.try_lock().is_ok().then_some(file))
}

/// Whether a `donburi session` process is alive. A crashed one leaves no lock behind.
pub fn is_running(paths: &Paths) -> bool {
    paths.records().join("session.lock").exists() && matches!(lock(paths), Ok(None))
}

/// The environment of the last session, for `donburi session` without a name.
pub fn last(paths: &Paths) -> Option<String> {
    let id = fs::read_to_string(paths.records().join("last-session")).ok()?;
    Some(id.trim().to_owned()).filter(|id| !id.is_empty())
}

/// Runs a session from start to finish. `donburi` is the path of the program itself.
pub fn run(store: &Store, env: &Env, donburi: &Path) -> Result<()> {
    let paths = &store.paths;
    let launch = prepare(env, paths, donburi)?;
    let _lock = lock(paths)?.ok_or_else(|| Error::new("a Donburi session is already running"))?;
    // Before anything changes, so that a request to stop is never missed.
    let signals = Signals::new([SIGCHLD, SIGTERM, SIGINT, SIGHUP])
        .map_err(|e| Error::new(format!("cannot listen for signals: {e}")))?;

    clean_up(store)?; // left by a session that crashed
    Switcher::open(store.clone())?.begin_session(env)?;
    let result = (|| {
        let (file, text) = &launch.wrapper;
        fs::write(file, text).doing("write", file)?;
        let last = paths.records().join("last-session");
        fs::write(&last, env.id()).doing("write", &last)?;
        if let Err(e) = appearance::apply(paths, &env.manifest.appearance) {
            eprintln!("warning: the look of apps was not changed: {e}");
        }
        if let Err(e) = activation::hold_back(env, paths) {
            eprintln!("warning: other desktop programs may start by themselves: {e}");
        }
        wait(&launch, signals)
    })();
    forget_variables(&launch.variables);
    let cleaned = clean_up(store);
    result.and(cleaned.map(drop))
}

/// Starts the compositor and waits for it, passing on requests to stop.
fn wait(launch: &Launch, mut signals: Signals) -> Result<()> {
    let program = &launch.command[0];
    let mut child = Command::new(program)
        .args(&launch.command[1..])
        .envs(&launch.variables)
        .spawn()
        .map_err(|e| Error::new(format!("cannot start {program}: {e}")))?;
    for signal in signals.forever() {
        if signal != SIGCHLD {
            let _ = kill_process(Pid::from_child(&child), Signal::TERM);
        }
        if let Some(status) = child.try_wait().map_err(|e| Error::new(e.to_string()))? {
            // 143 and a signal are how a compositor ends when it is asked to.
            return match status.code() {
                Some(0 | 143) | None => Ok(()),
                Some(code) => Err(Error::new(format!("{program} ended with error {code}"))),
            };
        }
    }
    Ok(())
}

/// Ends whatever is left of a session. The caller has made sure that none is running.
pub(crate) fn clean_up(store: &Store) -> Result<bool> {
    stop_components(&store.paths);
    let look = appearance::restore(&store.paths);
    let links = Switcher::open(store.clone())?.end_session();
    let held = activation::let_go(&store.paths);
    // Every step is tried, even when one before it failed.
    let (look, links, held) = (look?, links?, held?);
    Ok(look || links || held)
}

/// Puts things right after a crash. Returns whether there was anything to do. Does nothing
/// while a session is running.
pub fn recover(store: &Store) -> Result<bool> {
    if !store.paths.records().exists() {
        return Ok(false);
    }
    match lock(&store.paths)? {
        Some(_lock) => clean_up(store),
        None => Ok(false),
    }
}

/// Some compositors hand their variables to systemd, which would keep them for the next login.
fn forget_variables(variables: &BTreeMap<String, String>) {
    if Path::new("/run/systemd/system").exists() {
        let _ = Command::new("systemctl")
            .args(["--user", "unset-environment"])
            .args(variables.keys())
            .stderr(Stdio::null())
            .status();
    }
}

fn pid_file(paths: &Paths) -> PathBuf {
    paths.records().join("components.pid")
}

/// Starts the session's components and looks after them until told to stop. Run by the
/// compositor when it is ready.
pub fn started(store: &Store, id: &str) -> Result<()> {
    let paths = &store.paths;
    let env = store.find(id)?;
    let mut signals = Signals::new([SIGCHLD, SIGTERM, SIGINT, SIGHUP])
        .map_err(|e| Error::new(format!("cannot listen for signals: {e}")))?;
    let pid_file = pid_file(paths);
    fs::write(&pid_file, std::process::id().to_string()).doing("write", &pid_file)?;

    // Lets programs started by D-Bus or systemd, such as portals, find the display.
    if on_path("dbus-update-activation-environment").is_some() {
        let mut update = Command::new("dbus-update-activation-environment");
        if Path::new("/run/systemd/system").exists() {
            update.arg("--systemd");
        }
        let names = [
            "WAYLAND_DISPLAY",
            "DISPLAY",
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_TYPE",
        ];
        let _ = update
            .args(names.iter().filter(|n| std::env::var_os(n).is_some()))
            .status();
    }

    let logs = paths.records().join("logs");
    fs::create_dir_all(&logs).doing("create", &logs)?;
    let mut running: Vec<(String, Child)> = Vec::new();
    for (name, command) in placement(&env, paths)?.commands {
        match start(&command, &logs.join(format!("{name}.log"))) {
            Ok(child) => running.push((name, child)),
            Err(e) => eprintln!("warning: {name} did not start: {e}"),
        }
    }
    for signal in signals.forever() {
        if signal != SIGCHLD {
            break;
        }
        running.retain_mut(|(name, child)| match child.try_wait() {
            Ok(Some(status)) => {
                eprintln!("{name} ended: {status}");
                false
            }
            _ => true,
        });
    }
    stop(running);
    let _ = fs::remove_file(&pid_file);
    Ok(())
}

fn start(command: &[String], log: &Path) -> Result<Child> {
    let (program, arguments) = command
        .split_first()
        .ok_or_else(|| Error::new("it has no command"))?;
    if on_path(program).is_none() {
        return Err(Error::new(format!("{program} is not installed")));
    }
    let out = File::create(log).doing("write", log)?;
    let err = out.try_clone().doing("write", log)?;
    Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .process_group(0) // so that its own children stop with it
        .spawn()
        .map_err(|e| Error::new(e.to_string()))
}

/// Asks every component to stop, then insists after two seconds.
fn stop(mut running: Vec<(String, Child)>) {
    for (_, child) in &running {
        let _ = kill_process_group(Pid::from_child(child), Signal::TERM);
    }
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        running.retain_mut(|(_, child)| matches!(child.try_wait(), Ok(None)));
        if running.is_empty() {
            return;
        }
        sleep(Duration::from_millis(20));
    }
    for (_, child) in &mut running {
        let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
        let _ = child.wait();
    }
}

/// Tells `donburi session-started` to stop, and waits for it.
fn stop_components(paths: &Paths) {
    let file = pid_file(paths);
    let Some(pid) = fs::read_to_string(&file)
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .and_then(Pid::from_raw)
    else {
        return;
    };
    // The number may belong to another program by now.
    let is_it = || {
        fs::read(format!("/proc/{}/cmdline", pid.as_raw_nonzero()))
            .is_ok_and(|c| String::from_utf8_lossy(&c).contains("session-started"))
    };
    if is_it() {
        let _ = kill_process(pid, Signal::TERM);
        let end = Instant::now() + Duration::from_secs(4);
        while is_it() && Instant::now() < end {
            sleep(Duration::from_millis(20));
        }
    }
    let _ = fs::remove_file(&file);
}

/// Files for the login screen, and how to install them.
pub struct LoginEntry {
    /// The entry itself, written to Donburi's data folder.
    pub file: PathBuf,
    /// Commands for the user to run.
    pub commands: Vec<String>,
}

/// Writes a login entry for one environment, or one that opens the last used.
pub fn login_entry(paths: &Paths, env: Option<&Env>, donburi: &Path) -> Result<LoginEntry> {
    let donburi = donburi.display();
    let (name, comment, argument, file, folder) = match env {
        None => (
            "Donburi".into(),
            "The Donburi environment used last".into(),
            String::new(),
            "donburi".into(),
            "wayland-sessions",
        ),
        Some(env) => {
            let adapters = check::adapters(&env.dir.join("package"));
            let x11 = compositor(&adapters, &env.manifest.environment.compositor)?
                .session
                .as_ref()
                .is_some_and(|s| s.display == Display::X11);
            let p = &env.manifest.package;
            // Names come from other people's packages: keep each to one line.
            let line = |s: &str| s.replace(char::is_control, " ").replace('\\', "\\\\");
            (
                line(&p.name),
                line(&p.summary),
                format!(" {}", p.id),
                format!("donburi-{}", p.id.replace('/', "-")),
                if x11 { "xsessions" } else { "wayland-sessions" },
            )
        }
    };
    let dir = paths.data.join("donburi/login");
    fs::create_dir_all(&dir).doing("create", &dir)?;
    let entry = dir.join(format!("{file}.desktop"));
    let text = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nComment={comment}\nExec={donburi} session{argument}\n"
    );
    fs::write(&entry, text).doing("write", &entry)?;
    let mut commands = vec![format!(
        "sudo install -Dm644 '{}' /usr/share/{folder}/{file}.desktop",
        entry.display()
    )];
    if Path::new("/run/systemd/system").exists() {
        let unit = dir.join("donburi-recover.service");
        let text = format!(
            "[Unit]\nDescription=Return the user's own files after a Donburi session that crashed\n\n[Service]\nType=oneshot\nExecStart={donburi} recover\n\n[Install]\nWantedBy=default.target\n"
        );
        fs::write(&unit, text).doing("write", &unit)?;
        if !exists(&paths.config.join("systemd/user/donburi-recover.service")) {
            commands.push(format!("systemctl --user enable '{}'", unit.display()));
        }
    }
    Ok(LoginEntry {
        file: entry,
        commands,
    })
}

#[cfg(test)]
mod tests;
