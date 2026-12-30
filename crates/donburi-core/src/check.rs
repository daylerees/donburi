//! Checks a package folder: everything that can be known without installing it.

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    fmt, fs,
    path::{Component as Part, Path, PathBuf},
};

use crate::{
    FORMAT,
    adapter::{self, Adapter, Display, Kind},
    archive,
    common::{Role, Start},
    manifest::{FileMap, Manifest},
};

/// How serious a problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The package cannot be used until this is fixed.
    Error,
    /// The package can be used, but something is probably wrong.
    Warning,
}

/// One thing wrong with a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    /// The key or file it concerns.
    pub at: String,
    /// What is wrong and how to fix it.
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{severity}: {}: {}", self.at, self.message)
    }
}

/// The result of checking a package.
#[derive(Debug, Default)]
pub struct Report {
    /// The manifest, if it could be read.
    pub manifest: Option<Manifest>,
    pub problems: Vec<Problem>,
}

impl Report {
    pub fn has_errors(&self) -> bool {
        self.problems.iter().any(|p| p.severity == Severity::Error)
    }

    fn error(&mut self, at: impl Into<String>, message: impl Into<String>) {
        self.problems.push(Problem {
            severity: Severity::Error,
            at: at.into(),
            message: message.into(),
        });
    }

    fn warn(&mut self, at: impl Into<String>, message: impl Into<String>) {
        self.problems.push(Problem {
            severity: Severity::Warning,
            at: at.into(),
            message: message.into(),
        });
    }
}

const PLACEHOLDERS: [&str; 4] = ["HOME", "CONFIG", "DATA", "LOCAL"];
/// Largest file searched for private details and placeholders.
const SCAN_LIMIT: u64 = 2 * 1024 * 1024;

/// Checks the package in `dir`. With `publish`, also requires what a public listing needs.
pub fn check(dir: &Path, publish: bool) -> Report {
    let mut r = Report::default();
    let text = match fs::read_to_string(dir.join("donburi.toml")) {
        Ok(text) => text,
        Err(e) => {
            r.error("donburi.toml", format!("cannot be read: {e}"));
            return r;
        }
    };
    let m: Manifest = match toml::from_str(&text) {
        Ok(m) => m,
        Err(e) => {
            r.error("donburi.toml", e.to_string().trim_end().to_owned());
            return r;
        }
    };
    r.problems = check_manifest(&m, dir, publish);
    r.manifest = Some(m);
    r
}

/// Checks a manifest that has been read, against the package in `dir`. Errors come first.
pub fn check_manifest(m: &Manifest, dir: &Path, publish: bool) -> Vec<Problem> {
    let mut r = Report::default();
    if m.format != FORMAT {
        r.error(
            "format",
            format!("is {}, but this Donburi reads format {FORMAT}", m.format),
        );
        return r.problems;
    }
    let adapters = load_adapters(dir, &mut r);
    identity(m, dir, publish, &mut r);
    compositor(m, &adapters, &mut r);
    components(m, &adapters, &mut r);
    started_twice(m, dir, &adapters, &mut r);
    let named = m
        .packages
        .values()
        .map(|p| &p.names)
        .chain(adapters.values().map(|a| &a.packages));
    for name in named.flat_map(|p| p.values()).flatten() {
        // These end up in a command for the user to run.
        let plain = |c: char| c.is_ascii_alphanumeric() || "@._+/:-".contains(c);
        if name.is_empty() || name.starts_with('-') || !name.chars().all(plain) {
            r.error("packages", format!("`{name}` is not a package name"));
        }
    }
    files(m, dir, &mut r);
    locals(m, &mut r);
    for (name, colour) in &m.appearance.palette {
        let hex = colour.strip_prefix('#').unwrap_or_default();
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            r.error(
                format!("appearance.palette.{name}"),
                format!("`{colour}` is not a colour; write it as #rrggbb"),
            );
        }
    }
    for name in m.environment.variables.keys() {
        if name.starts_with("LD_") || ["PATH", "HOME", "USER", "SHELL"].contains(&name.as_str()) {
            r.error(
                format!("environment.variables.{name}"),
                "must not be set by a package",
            );
        }
    }
    r.problems.sort_by_key(|p| p.severity);
    r.problems
}

/// The adapters a package can use: the built-in ones and its own.
pub fn adapters(dir: &Path) -> BTreeMap<String, Adapter> {
    load_adapters(dir, &mut Report::default())
}

/// A line in the compositor's config that starts a program.
#[derive(Debug, Clone)]
pub struct Autostart {
    /// Path in the package.
    pub file: String,
    pub line: usize,
    pub text: String,
}

/// Whether a line is a comment in any of the languages configs use.
pub(crate) fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "#", "--", ";", "/*", "/-"]
        .iter()
        .any(|c| line.starts_with(c))
}

/// Whether `text` has `word`, and not as part of a longer name.
pub(crate) fn has_word(text: &str, word: &str) -> bool {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "-_".contains(c));
    text.match_indices(word).any(|(n, _)| {
        !joins(text[..n].chars().next_back()) && !joins(text[n + word.len()..].chars().next())
    })
}

/// Every line with which the compositor's config seems to start a program. Configs written in a
/// programming language can hide some, so this is a help to the reader and not a guarantee.
pub fn autostart(m: &Manifest, dir: &Path, adapters: &BTreeMap<String, Adapter>) -> Vec<Autostart> {
    let Some(adapter) = adapters.get(&m.environment.compositor) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for f in &m.environment.files {
        let Ok(path) = inside(dir, &f.source) else {
            continue;
        };
        for mut line in autostart_in(&path, adapter) {
            // Joining an empty path would add a slash.
            line.file = if line.file.is_empty() {
                f.source.clone()
            } else {
                format!("{}/{}", f.source, line.file)
            };
            out.push(line);
        }
    }
    out
}

/// The same for one file or folder. Paths are relative to it.
pub(crate) fn autostart_in(path: &Path, adapter: &Adapter) -> Vec<Autostart> {
    let words: Vec<&String> = adapter.config.iter().flat_map(|c| &c.autostart).collect();
    let files = if path.is_dir() {
        archive::files(path).unwrap_or_default()
    } else {
        vec![PathBuf::new()]
    };
    let mut out = Vec::new();
    for file in files {
        let full = if file.as_os_str().is_empty() {
            path.to_owned()
        } else {
            path.join(&file)
        };
        let Ok(text) = fs::read_to_string(&full) else {
            continue;
        };
        // In a file made for this, a function of the author's own may do the starting.
        let name = full
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let made_for_it = ["autostart", "startup", "execs"]
            .iter()
            .any(|n| name.contains(n));
        // labwc and Openbox run these as scripts, so every line in them counts.
        let script = full
            .file_name()
            .is_some_and(|n| ["autostart", "shutdown", "xinitrc"].iter().any(|s| n == *s));
        for (n, line) in text.lines().enumerate().filter(|(_, l)| !is_comment(l)) {
            let line = line.trim();
            // Sway and i3 use the same word for a key, which starts nothing until it is pressed.
            let key = ["bindsym ", "bindcode "]
                .iter()
                .any(|b| line.starts_with(b));
            let starts = !key
                && words
                    .iter()
                    .any(|w| line.starts_with(*w) || line.contains(&format!(" {w}")));
            if starts || (script && !line.is_empty()) || (made_for_it && line.contains(['"', '\'']))
            {
                out.push(Autostart {
                    file: file.display().to_string(),
                    line: n + 1,
                    text: line.to_owned(),
                });
            }
        }
    }
    out
}

/// Warns about components that both Donburi and the compositor would start.
fn started_twice(m: &Manifest, dir: &Path, adapters: &BTreeMap<String, Adapter>, r: &mut Report) {
    let lines = autostart(m, dir, adapters);
    for (name, c) in &m.components {
        let Some(a) = adapters.get(c.adapter.as_ref().unwrap_or(name)) else {
            continue;
        };
        if c.start.or(a.tool.default_start) != Some(Start::Session) {
            continue;
        }
        for l in lines
            .iter()
            .filter(|l| a.detect.binaries.iter().any(|b| has_word(&l.text, b)))
        {
            r.warn(
                format!("{}:{}", l.file, l.line),
                format!("starts {}, which Donburi also starts. Remove this line, or set start = \"compositor\"", a.tool.name),
            );
        }
    }
}

fn load_adapters(dir: &Path, r: &mut Report) -> BTreeMap<String, Adapter> {
    let mut all = adapter::built_in();
    let Ok(entries) = fs::read_dir(dir.join("adapters")) else {
        return all;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let stem = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let at = format!("adapters/{stem}.toml");
        let parsed = fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| toml::from_str::<Adapter>(&t).map_err(|e| e.to_string()));
        match parsed {
            Err(e) => r.error(at, e.trim_end()),
            Ok(a) => {
                for problem in check_adapter(&a) {
                    r.error(at.clone(), problem);
                }
                if a.tool.id != stem {
                    r.error(
                        at,
                        format!("tool.id is `{}`, but must match the file name", a.tool.id),
                    );
                } else if let Entry::Vacant(place) = all.entry(stem) {
                    place.insert(a);
                } else {
                    r.error(
                        at,
                        "Donburi already has this adapter; remove it or give it another id",
                    );
                }
            }
        }
    }
    all
}

/// Problems with an adapter that its types cannot rule out.
pub fn check_adapter(a: &Adapter) -> Vec<String> {
    let mut out = Vec::new();
    if a.format != FORMAT {
        out.push(format!(
            "format is {}, but this Donburi reads format {FORMAT}",
            a.format
        ));
    }
    if !is_slug(&a.tool.id) {
        out.push(format!(
            "tool.id `{}` must be lowercase letters, digits and single hyphens",
            a.tool.id
        ));
    }
    if a.detect.binaries.is_empty() {
        out.push("detect.binaries is empty".into());
    }
    match a.tool.kind {
        Kind::Compositor if a.session.is_none() => {
            out.push("a compositor needs a [session] table".into())
        }
        Kind::Component if a.session.is_some() => {
            out.push("[session] is only for kind = \"compositor\"".into())
        }
        Kind::Component if a.tool.default_start.is_none() => {
            out.push("a component needs tool.default-start".into())
        }
        _ => {}
    }
    if a.tool.default_start == Some(Start::Session) && a.commands.start.is_none() {
        out.push("default-start is \"session\", but there is no commands.start".into());
    }
    for path in a.config.iter().map(|c| &c.file).chain(&a.private.files) {
        if let Err(e) = target(path) {
            out.push(format!("`{path}` {e}"));
        }
    }
    for wrapper in a.config.iter().filter_map(|c| c.wrapper.as_ref()) {
        if !wrapper.contains("{path}") || !wrapper.contains("{command}") {
            out.push("a wrapper needs both {path} and {command}".into());
        }
        if a.direct.is_none() {
            out.push("a wrapper is only useful with a [direct] table".into());
        }
    }
    let startup = a.session.as_ref().and_then(|s| s.startup.as_ref());
    if startup.is_some_and(|all| !all.iter().any(|w| w.contains("{command}"))) {
        out.push("session.startup needs {command}".into());
    }
    let c = &a.commands;
    for command in [&c.start, &c.reload, &c.check, &c.stop]
        .into_iter()
        .flatten()
    {
        if command.is_empty() {
            out.push("a command is empty".into());
        }
    }
    out
}

pub(crate) fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.split('-').all(|w| {
            !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// Whether this is `author/package`.
pub(crate) fn is_id(s: &str) -> bool {
    s.split_once('/')
        .is_some_and(|(author, package)| is_slug(author) && is_slug(package))
}

fn identity(m: &Manifest, dir: &Path, publish: bool, r: &mut Report) {
    let p = &m.package;
    if !is_id(&p.id) {
        r.error("package.id", format!("`{}` must look like `author/package`, in lowercase letters, digits and single hyphens", p.id));
    }
    if semver::Version::parse(&p.version).is_err() {
        r.error(
            "package.version",
            format!("`{}` must look like `1.2.0`", p.version),
        );
    }
    if let Some(based) = &p.based_on {
        let ok = based
            .split_once('@')
            .is_some_and(|(id, v)| is_id(id) && semver::Version::parse(v).is_ok());
        if !ok {
            r.error(
                "package.based-on",
                format!("`{based}` must look like `author/package@1.2.0`"),
            );
        }
    }
    if p.summary.chars().count() > 120 {
        r.warn("package.summary", "is longer than 120 characters");
    }
    for tag in p.tags.iter().filter(|t| !is_slug(t)) {
        r.error(
            "package.tags",
            format!("`{tag}` must be lowercase letters, digits and single hyphens"),
        );
    }
    let named = p
        .description
        .iter()
        .map(|f| ("package.description", f))
        .chain(p.previews.iter().map(|x| ("package.previews", &x.file)))
        .chain(p.assets.iter().map(|x| ("package.assets", &x.file)));
    for (at, file) in named {
        if let Err(e) = inside(dir, file) {
            r.error(at, format!("`{file}` {e}"));
        }
    }
    if publish {
        if p.license.is_none() {
            r.error("package.license", "is needed to publish");
        }
        if p.authors.is_empty() {
            r.error("package.authors", "needs at least one author to publish");
        }
        if p.previews.is_empty() {
            r.error(
                "package.previews",
                "needs at least one screenshot to publish",
            );
        }
    }
}

fn compositor(m: &Manifest, adapters: &BTreeMap<String, Adapter>, r: &mut Report) {
    let id = &m.environment.compositor;
    let Some(a) = adapters.get(id) else {
        r.error(
            "environment.compositor",
            unknown(id, adapters, Kind::Compositor),
        );
        return;
    };
    if a.tool.kind != Kind::Compositor {
        r.error(
            "environment.compositor",
            format!("`{id}` is not a compositor; list it under `components`"),
        );
        return;
    }
    // Which of the compositor's config formats the package brings.
    let brings = |file: &str| {
        m.environment
            .files
            .iter()
            .any(|f| f.target == file || file.starts_with(&format!("{}/", f.target)))
    };
    if !a.config.is_empty() && !a.config.iter().any(|c| brings(&c.file)) {
        let wanted: Vec<_> = a.config.iter().map(|c| c.file.as_str()).collect();
        r.error(
            "environment.files",
            format!(
                "nothing is mapped to {}'s config, {}",
                a.tool.name,
                wanted.join(" or ")
            ),
        );
    }
}

fn unknown(id: &str, adapters: &BTreeMap<String, Adapter>, kind: Kind) -> String {
    let known: Vec<_> = adapters
        .values()
        .filter(|a| a.tool.kind == kind)
        .map(|a| a.tool.id.as_str())
        .collect();
    format!(
        "there is no adapter called `{id}`. Use one of {}, or add adapters/{id}.toml to the package",
        known.join(", ")
    )
}

fn components(m: &Manifest, adapters: &BTreeMap<String, Adapter>, r: &mut Report) {
    let mut doing: BTreeMap<Role, Vec<&str>> = BTreeMap::new();
    for (name, c) in &m.components {
        let at = format!("components.{name}");
        if !is_slug(name) {
            r.error(
                &at,
                "the name must be lowercase letters, digits and single hyphens",
            );
        }
        let id = c.adapter.as_ref().unwrap_or(name);
        let Some(a) = adapters.get(id) else {
            r.error(&at, unknown(id, adapters, Kind::Component));
            continue;
        };
        if a.tool.kind != Kind::Component {
            r.error(
                &at,
                format!("`{id}` is a compositor; name it in environment.compositor instead"),
            );
            continue;
        }
        let start = c.start.or(a.tool.default_start);
        let session = adapters
            .get(&m.environment.compositor)
            .and_then(|a| a.session.as_ref());
        if let (Some(needs), Some(session)) = (a.tool.display, session)
            && needs != session.display
        {
            let (only, is) = match needs {
                Display::X11 => ("X11", "Wayland"),
                Display::Wayland => ("Wayland", "X11"),
            };
            r.error(
                &at,
                format!(
                    "{} only works on {only}, and {} is for {is}",
                    a.tool.name, m.environment.compositor
                ),
            );
        }
        if start == Some(Start::Session) && c.command.is_none() && a.commands.start.is_none() {
            r.error(
                &at,
                "has nothing to start; set `command`, or use start = \"on-demand\"",
            );
        }
        if c.command.as_ref().is_some_and(Vec::is_empty) {
            r.error(format!("{at}.command"), "is empty");
        }
        if start == Some(Start::Compositor) && !c.enabled {
            r.warn(&at, "is disabled, but the compositor's config starts it, so it will run anyway. Use start = \"session\" and remove it from that config");
        }
        if a.commands
            .start
            .iter()
            .flatten()
            .any(|w| w.contains("{name}"))
            && c.config.is_none()
            && c.command.is_none()
        {
            r.error(
                format!("{at}.config"),
                format!("is needed: {} can hold several configs", a.tool.name),
            );
        }
        let provides = c.provides.as_ref().unwrap_or(&a.tool.provides);
        if provides.is_empty() && start == Some(Start::Session) {
            r.warn(
                format!("{at}.provides"),
                "is empty, so clashes with other components cannot be found. List the jobs it does",
            );
        }
        if c.enabled {
            for role in provides.iter().collect::<BTreeSet<_>>() {
                doing.entry(*role).or_default().push(name);
            }
        }
    }
    for (role, names) in doing
        .iter()
        .filter(|(role, names)| role.is_exclusive() && names.len() > 1)
    {
        r.error("components", format!("{} all provide `{role}`, but only one can. Set enabled = false on the others, or correct `provides`", names.join(", ")));
    }
}

/// Checks a path in the user's home and returns the part after the base folder.
fn target(path: &str) -> Result<&str, &'static str> {
    let rest = ["{config}/", "{data}/", "{home}/"]
        .iter()
        .find_map(|b| path.strip_prefix(b))
        .ok_or("must start with {config}/, {data}/ or {home}/")?;
    if rest
        .split('/')
        .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err("must name something in that folder, without empty parts, `.` or `..`");
    }
    Ok(rest)
}

/// Checks that a path names something in the package, and that no link leads outside it.
pub(crate) fn inside(dir: &Path, path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(path);
    if path.is_empty() || !relative.components().all(|p| matches!(p, Part::Normal(_))) {
        return Err(
            "must be a path inside the package, without a leading `/`, `./` or `..`".into(),
        );
    }
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    let full = root
        .join(relative)
        .canonicalize()
        .map_err(|_| "does not exist in the package".to_owned())?;
    if !full.starts_with(&root) {
        return Err("is a link that leads outside the package".into());
    }
    Ok(full)
}

/// Every file mapping, with the key it came from.
fn all_files(m: &Manifest) -> impl Iterator<Item = (String, &FileMap)> {
    let environment = m
        .environment
        .files
        .iter()
        .map(|f| ("environment.files".to_owned(), f));
    let shared = m.files.iter().map(|f| ("files".to_owned(), f));
    let components = m.components.iter().flat_map(|(n, c)| {
        c.files
            .iter()
            .map(move |f| (format!("components.{n}.files"), f))
    });
    environment.chain(components).chain(shared)
}

fn files(m: &Manifest, dir: &Path, r: &mut Report) {
    let mut claimed: Vec<(String, &str)> = Vec::new();
    for (at, f) in all_files(m) {
        match target(&f.target) {
            Err(e) => r.error(&at, format!("target `{}` {e}", f.target)),
            Ok(rest) => {
                // {config} and {data} normally sit inside {home}, so compare them there.
                let place = if f.target.starts_with("{config}") {
                    format!(".config/{rest}")
                } else if f.target.starts_with("{data}") {
                    format!(".local/share/{rest}")
                } else {
                    rest.to_owned()
                };
                let first = place.split('/').next().unwrap_or_default();
                if [".ssh", ".gnupg", ".pki"].contains(&first)
                    || [".config", ".local", ".local/share"].contains(&place.as_str())
                    || place.starts_with(".local/share/keyrings")
                {
                    r.error(
                        &at,
                        format!("target `{}` must not be replaced by a package", f.target),
                    );
                }
                if f.target.contains(['{', '}', '~', '$'])
                    && f.target[1..].contains(['{', '~', '$'])
                {
                    r.error(
                        &at,
                        format!(
                            "target `{}` may use braces only at the start, and no `~` or `$`",
                            f.target
                        ),
                    );
                }
                if let Some((_, other)) = claimed.iter().find(|(p, _)| {
                    *p == place
                        || p.starts_with(&format!("{place}/"))
                        || place.starts_with(&format!("{p}/"))
                }) {
                    r.error(&at, format!("target `{}` overlaps `{other}`", f.target));
                }
                claimed.push((place, &f.target));
            }
        }
        match inside(dir, &f.source) {
            Err(e) => r.error(&at, format!("source `{}` {e}", f.source)),
            Ok(path) => scan(&path, dir, f, m, r),
        }
    }
}

/// Looks through a mapped file or folder for bad placeholders, home paths and outside links.
fn scan(path: &Path, dir: &Path, f: &FileMap, m: &Manifest, r: &mut Report) {
    let root = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    let shown = path
        .strip_prefix(&root)
        .unwrap_or(path)
        .display()
        .to_string();
    if path.is_dir() {
        let mut entries: Vec<_> = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();
        for entry in entries {
            let link = entry.is_symlink();
            if link {
                let shown = entry
                    .strip_prefix(&root)
                    .unwrap_or(&entry)
                    .display()
                    .to_string();
                match entry.canonicalize() {
                    Ok(to) if to.starts_with(&root) => {}
                    Ok(_) => r.error(shown, "is a link that leads outside the package"),
                    Err(_) => r.error(shown, "is a broken link"),
                }
            } else {
                scan(&entry, dir, f, m, r);
            }
        }
        return;
    }
    if fs::metadata(path).map_or(true, |d| d.len() > SCAN_LIMIT) {
        return;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for (number, line) in text.lines().enumerate() {
        let at = format!("{shown}:{}", number + 1);
        for part in line.split("@DONBURI_").skip(1) {
            let name = part.split('@').next().unwrap_or_default();
            if !PLACEHOLDERS.contains(&name) {
                r.error(
                    &at,
                    format!(
                        "`@DONBURI_{name}@` is not a placeholder; use HOME, CONFIG, DATA or LOCAL"
                    ),
                );
            } else if !f.template {
                r.error(
                    &at,
                    format!(
                        "uses `@DONBURI_{name}@`, but the file map for `{}` lacks template = true",
                        f.source
                    ),
                );
            }
            if name == "LOCAL" {
                let rest = part.strip_prefix("LOCAL@/").unwrap_or_default();
                if !m.local.values().any(|l| rest.starts_with(&l.file)) {
                    r.error(&at, "uses a local file that no [local] table describes");
                }
            }
        }
        if let Some(home) = home_path(line) {
            r.warn(&at, format!("contains `{home}`, which only exists on one computer. Use @DONBURI_HOME@ with template = true"));
        }
    }
}

fn home_path(line: &str) -> Option<&str> {
    let start = line.find("/home/")?;
    let user = &line[start + 6..];
    let end = user
        .find(|c: char| !(c.is_alphanumeric() || "._-".contains(c)))
        .unwrap_or(user.len());
    (end > 0).then(|| &line[start..start + 6 + end])
}

fn locals(m: &Manifest, r: &mut Report) {
    let mut seen = BTreeSet::new();
    for (name, l) in &m.local {
        let at = format!("local.{name}.file");
        if l.file.is_empty() || l.file.contains('/') || l.file.starts_with('.') {
            r.error(&at, format!("`{}` must be a plain file name", l.file));
        }
        if !seen.insert(&l.file) {
            r.error(&at, format!("`{}` is used twice", l.file));
        }
    }
}
