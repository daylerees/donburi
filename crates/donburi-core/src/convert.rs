//! Working out a package from files that were not made for Donburi: someone's dotfiles, or the
//! desktop in use now.
//!
//! The result is a starting point. Everything that had to be guessed or left out is in `notes`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;

use crate::{
    adapter::{self, Adapter, Kind},
    appearance, archive,
    check::{self, Severity, has_word},
    common::{Role, Start},
    manifest::Appearance,
    store::{Doing, Error, Paths, Result, Temp, gather},
    switch::{self, Desktop},
};

/// What the person knows better than Donburi can guess.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `author/package`. Guessed from the address or folder if missing.
    pub id: Option<String>,
    /// Adapter id, needed if there are configs for several compositors.
    pub compositor: Option<String>,
    /// Address the files came from.
    pub origin: Option<String>,
}

/// A package worked out from other files.
pub struct Converted {
    pub folder: Temp,
    pub notes: Vec<String>,
}

/// Folders in `~/.config` that hold logins or personal data, never taken along on a mention.
const NEVER: [&str; 14] = [
    "gh",
    "git",
    "rclone",
    "1Password",
    "google-chrome",
    "chromium",
    "BraveSoftware",
    "mozilla",
    "thunderbird",
    "discord",
    "Slack",
    "Signal",
    "obsidian",
    "dconf",
];
/// Largest folder taken along only because something mentions it.
const MAX_EXTRA: u64 = 50 << 20;

/// A program's config that was found.
struct Found<'a> {
    adapter: &'a Adapter,
    /// The folder that stands for `~/.config`.
    base: PathBuf,
    /// Its folder in there, such as `waybar` or `quickshell/shell`, or its file if it has none.
    folder: String,
    /// The config's name, for programs that hold several.
    name: Option<String>,
}

/// Turns someone's dotfiles into a package.
pub fn dotfiles(paths: &Paths, from: &Path, options: &Options) -> Result<Converted> {
    let mut notes = Vec::new();
    let id = options
        .id
        .clone()
        .unwrap_or_else(|| guess_id(from, options.origin.as_deref()));
    let mut files = archive::files(from)?;
    // chezmoi keeps files under other names.
    let plain;
    let mut from = from;
    if files.iter().any(|f| f.iter().any(|p| p == "dot_config")) {
        plain = chezmoi(paths, from, &files, &mut notes)?;
        from = plain.path();
        files = archive::files(from)?;
    }
    let adapters = adapter::built_in();
    let mut found = Vec::new();
    for a in adapters.values() {
        let mut hits: Vec<Found> = Vec::new();
        for file in a
            .config
            .iter()
            .filter_map(|c| c.file.strip_prefix("{config}/"))
        {
            hits.extend(files.iter().filter_map(|f| matches(f, file)).map(
                |(base, folder, name)| Found {
                    adapter: a,
                    base: from.join(base),
                    folder,
                    name,
                },
            ));
        }
        // Repositories often keep old or other versions deeper down.
        let top = hits.iter().map(|h| h.base.components().count()).min();
        hits.retain(|h| Some(h.base.components().count()) == top);
        hits.dedup_by(|a, b| a.folder == b.folder);
        found.extend(hits);
    }
    let mut made = build(
        paths,
        &adapters,
        found,
        &id,
        options,
        Some(from),
        &Appearance::default(),
        notes,
    )?;
    for name in ["LICENSE", "LICENSE.md", "LICENSE.txt", "COPYING"] {
        if from.join(name).is_file() && !from.join(name).is_symlink() {
            let to = made.folder.path().join(name);
            fs::copy(from.join(name), &to).doing("write", &to)?;
            made.notes.push(format!(
                "Set package.license in donburi.toml to match {name} before sharing this"
            ));
            return Ok(made);
        }
    }
    made.notes
        .push("There is no licence, so ask the author before sharing this with others".into());
    Ok(made)
}

/// Makes a package from the user's own desktop. Only reads their files.
pub fn capture(paths: &Paths, options: &Options) -> Result<Converted> {
    let status = switch::status(paths)?;
    if status.current != Desktop::Original || status.interrupted {
        return Err(Error::new(
            "your own files are not all in place. Log out of the Donburi session or run `donburi off` first",
        ));
    }
    let adapters = adapter::built_in();
    let mut found = Vec::new();
    for a in adapters.values() {
        for file in a
            .config
            .iter()
            .filter_map(|c| c.file.strip_prefix("{config}/"))
        {
            let mut add = |file: String, name: Option<String>| {
                let folder = file
                    .rsplit_once('/')
                    .map_or(file.as_str(), |(folder, _)| folder);
                if paths.config.join(&file).is_file()
                    && !found
                        .iter()
                        .any(|f: &Found| f.folder == folder && f.adapter.tool.id == a.tool.id)
                {
                    found.push(Found {
                        adapter: a,
                        base: paths.config.clone(),
                        folder: folder.to_owned(),
                        name,
                    });
                }
            };
            match file.split_once("/{name}/") {
                None => add(file.to_owned(), None),
                Some((folder, _)) => {
                    for entry in fs::read_dir(paths.config.join(folder))
                        .into_iter()
                        .flatten()
                        .flatten()
                    {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        add(file.replace("{name}", &name), Some(name));
                    }
                }
            }
        }
    }
    let id = options
        .id
        .clone()
        .ok_or_else(|| Error::new("the package needs a name"))?;
    let mut options = options.clone();
    if options.compositor.is_none() {
        let now = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase();
        let session = |a: &Adapter| a.session.as_ref().map(|s| s.desktop_name.to_lowercase());
        options.compositor = found
            .iter()
            .find(|f| session(f.adapter).is_some_and(|s| s == now))
            .map(|f| f.adapter.tool.id.clone());
    }
    let look = appearance::current();
    build(
        paths,
        &adapters,
        found,
        &id,
        &options,
        None,
        &look,
        Vec::new(),
    )
}

/// Matches a file in a repository against a config path such as `waybar/config.jsonc` or
/// `quickshell/{name}/shell.qml`. Gives the folder that stands for `~/.config`, the program's
/// folder in it, and the name.
fn matches(file: &Path, wanted: &str) -> Option<(PathBuf, String, Option<String>)> {
    let have: Vec<_> = file.iter().map(|p| p.to_str()).collect::<Option<_>>()?;
    let want: Vec<_> = wanted.split('/').collect();
    let start = have.len().checked_sub(want.len())?;
    let mut name = None;
    for (h, w) in have[start..].iter().zip(&want) {
        if *w == "{name}" {
            name = Some((*h).to_owned());
        } else if h != w {
            return None;
        }
    }
    let base: PathBuf = have[..start].iter().collect();
    if want.len() == 1 {
        // A lone file, such as starship.toml, is only a config if it is in a config folder.
        let place = base
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(".config");
        return [".config", "config"]
            .contains(&place)
            .then(|| (base, wanted.to_owned(), name));
    }
    Some((base, have[start..have.len() - 1].join("/"), name))
}

/// Copies a chezmoi repository with the names its files would have at home.
fn chezmoi(paths: &Paths, from: &Path, files: &[PathBuf], notes: &mut Vec<String>) -> Result<Temp> {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new(&paths.temp())?;
    for file in files.iter().filter(|f| !from.join(f).is_symlink()) {
        if file.extension().is_some_and(|e| e == "tmpl") {
            notes.push(format!(
                "{} is a chezmoi template, which only chezmoi can fill in. It was left out",
                file.display()
            ));
            continue;
        }
        let mut runs = false;
        let mut to = temp.path().to_owned();
        for part in file {
            let mut part = part.to_string_lossy().into_owned();
            for prefix in [
                "encrypted_",
                "private_",
                "readonly_",
                "empty_",
                "exact_",
                "executable_",
            ] {
                if let Some(rest) = part.strip_prefix(prefix) {
                    runs |= prefix == "executable_";
                    part = rest.to_owned();
                }
            }
            let part = part
                .strip_prefix("dot_")
                .map_or(part.clone(), |rest| format!(".{rest}"));
            if ["", ".", ".."].contains(&part.as_str()) {
                return Err(Error::new(format!(
                    "{} has a name that is not safe to use",
                    file.display()
                )));
            }
            to.push(part);
        }
        let parent = to.parent().expect("it is inside a folder");
        fs::create_dir_all(parent).doing("create", parent)?;
        fs::copy(from.join(file), &to).doing("copy", &to)?;
        if runs {
            fs::set_permissions(&to, fs::Permissions::from_mode(0o755)).doing("write", &to)?;
        }
    }
    Ok(temp)
}

pub(crate) fn slug(text: &str) -> String {
    let text: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let words: Vec<_> = text.split('-').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        "unnamed".into()
    } else {
        words.join("-")
    }
}

fn guess_id(from: &Path, origin: Option<&str>) -> String {
    if let Some(origin) = origin {
        let path = origin.trim_end_matches('/').trim_end_matches(".git");
        let mut parts = path.rsplit(['/', ':']);
        if let (Some(name), Some(author)) = (parts.next(), parts.next()) {
            return format!("{}/{}", slug(author), slug(name));
        }
    }
    let name = from
        .canonicalize()
        .ok()
        .and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
    format!("local/{}", slug(&name.unwrap_or_default()))
}

/// Every line of text in some files that is not a comment.
fn lines(dir: &Path) -> Vec<String> {
    let files = archive::files(dir).unwrap_or_default();
    let texts = files
        .iter()
        .filter_map(|f| fs::read_to_string(dir.join(f)).ok());
    texts
        .flat_map(|t| {
            t.lines()
                .filter(|l| !check::is_comment(l))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A component that will be written.
struct Part<'a> {
    found: &'a Found<'a>,
    enabled: bool,
    start: Option<&'static str>,
    /// Whether it maps its own folder. Not if another program has the same one.
    maps: bool,
}

#[allow(clippy::too_many_arguments)]
fn build(
    paths: &Paths,
    adapters: &BTreeMap<String, Adapter>,
    found: Vec<Found>,
    id: &str,
    options: &Options,
    inside: Option<&Path>,
    look: &Appearance,
    mut notes: Vec<String>,
) -> Result<Converted> {
    let compositor = choose(&found, options.compositor.as_deref())?;
    let temp = Temp::new(&paths.temp())?;
    let dir = temp.path().to_owned();
    let mut left_out = Vec::new();
    let inside = inside
        .map(|p| p.canonicalize().doing("read", p))
        .transpose()?;
    // A stranger's repository may link to private files here, so nothing outside it is read.
    let outside = |p: &Path| {
        p.is_symlink()
            && match (&inside, p.canonicalize()) {
                (_, Err(_)) => true,
                (Some(root), Ok(real)) => !real.starts_with(root),
                (None, Ok(_)) => false,
            }
    };
    let mut take = |base: &Path, folder: &str| -> Result<()> {
        let from = base.join(folder);
        if outside(&from) {
            return Err(Error::new(format!(
                "{} is a link that leads outside the repository",
                from.display()
            )));
        }
        gather(
            &from,
            &dir.join("files").join(folder),
            &outside,
            &mut left_out,
        )
    };
    take(&compositor.base, &compositor.folder)?;
    let config = dir.join("files").join(&compositor.folder);

    // What the compositor's config and its scripts start.
    let all = lines(&config);
    let mut starts: Vec<String> = check::autostart_in(&config, compositor.adapter)
        .into_iter()
        .map(|l| l.text)
        .collect();
    for script in archive::files(&config)?
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "sh"))
    {
        starts.extend(
            fs::read_to_string(config.join(script))
                .iter()
                .flat_map(|t| t.lines())
                .filter(|l| !check::is_comment(l))
                .map(str::to_owned),
        );
    }

    let mut parts: Vec<Part> = Vec::new();
    let mut doing: BTreeMap<Role, &str> = BTreeMap::new();
    for f in found
        .iter()
        .filter(|f| f.adapter.tool.kind == Kind::Component)
    {
        let tool = &f.adapter.tool;
        let has = |lines: &[String]| {
            lines
                .iter()
                .any(|l| f.adapter.detect.binaries.iter().any(|b| has_word(l, b)))
        };
        let named = |lines: &[String]| {
            f.name
                .as_ref()
                .is_none_or(|n| lines.iter().any(|l| has_word(l, n)))
        };
        let started = has(&starts) && named(&starts);
        let several = found
            .iter()
            .filter(|o| o.adapter.tool.id == tool.id)
            .count()
            > 1;
        if several && !started {
            notes.push(format!(
                "{} has several configs. {} is not started, so it was left out",
                tool.name, f.folder
            ));
            continue;
        }
        if parts.iter().any(|p| p.found.adapter.tool.id == tool.id) {
            notes.push(format!(
                "{} is started more than once. Only the first config was taken",
                tool.name
            ));
            continue;
        }
        let service = tool.default_start == Some(Start::Session);
        let mut enabled = if service { started } else { has(&all) };
        if !enabled {
            let why = if service {
                "nothing seems to start it"
            } else {
                "no keybind seems to use it"
            };
            notes.push(format!(
                "{} is included but turned off, because {why}",
                tool.name
            ));
        }
        for role in tool.provides.iter().filter(|r| enabled && r.is_exclusive()) {
            if let Some(other) = doing.insert(*role, &tool.name) {
                notes.push(format!(
                    "{} is turned off, because {other} also does {role}",
                    tool.name
                ));
                doing.insert(*role, other);
                enabled = false;
                break;
            }
        }
        take(&f.base, &f.folder)?;
        parts.push(Part {
            found: f,
            enabled,
            start: started.then_some("compositor"),
            maps: f.folder != compositor.folder,
        });
    }

    // Known programs that are started, but whose config is missing or in an unusual place.
    let mut bare = Vec::new();
    for a in adapters.values().filter(|a| a.tool.kind == Kind::Component) {
        let id = &a.tool.id;
        let known = found.iter().any(|f| f.adapter.tool.id == *id);
        let named = a.config.iter().any(|c| c.file.contains("{name}"));
        if !known
            && !named
            && starts
                .iter()
                .any(|l| a.detect.binaries.iter().any(|b| has_word(l, b)))
        {
            let mut jobs = a.tool.provides.iter().filter(|r| r.is_exclusive());
            if let Some((role, other)) = jobs.find_map(|r| doing.get_key_value(r)) {
                notes.push(format!(
                    "{} seems to be started too, but is not listed as a component, because {other} also does {role}",
                    a.tool.name
                ));
                continue;
            }
            for role in a.tool.provides.iter().filter(|r| r.is_exclusive()) {
                doing.insert(*role, &a.tool.name);
            }
            notes.push(format!(
                "{} is started, but its config was not found in the usual place",
                a.tool.name
            ));
            bare.push(id.clone());
        }
    }

    // Folders that the files mention, such as ~/.config/scripts, and what those mention.
    let mut have: BTreeSet<String> = parts
        .iter()
        .map(|p| p.found)
        .chain([compositor])
        .map(|f| f.folder.clone())
        .collect();
    let mut extra = Vec::new();
    // hyprlock and hypridle share a folder, which can only be mapped once.
    for n in 0..parts.len() {
        let folder = parts[n].found.folder.clone();
        let shared = parts.iter().filter(|p| p.found.folder == folder).count() > 1;
        if parts[n].maps && shared {
            parts
                .iter_mut()
                .filter(|p| p.found.folder == folder)
                .for_each(|p| p.maps = false);
            extra.push(folder);
        }
    }
    let mut again = true;
    while again {
        again = false;
        for name in mentions(&dir) {
            let covered = have.iter().any(|h| h.split('/').next() == Some(&name));
            let from = compositor.base.join(&name);
            if covered || NEVER.contains(&name.as_str()) || !from.exists() || outside(&from) {
                continue;
            }
            have.insert(name.clone());
            if size(&from, 0) > MAX_EXTRA {
                notes.push(format!(
                    "~/.config/{name} is mentioned but very large, so it was left out"
                ));
                continue;
            }
            take(&compositor.base, &name)?;
            extra.push(name);
            again = true;
        }
    }
    drop(take);
    for file in left_out {
        notes.push(format!("{file} was left out"));
    }
    elsewhere(&dir, &mut notes);

    let text = manifest(&dir, id, options, compositor, &parts, &bare, &extra, look)?;
    let file = dir.join("donburi.toml");
    fs::write(&file, text).doing("write", &file)?;
    let errors: Vec<_> = check::check(&dir, false)
        .problems
        .into_iter()
        .filter(|p| p.severity == Severity::Error)
        .map(|p| p.to_string())
        .collect();
    if !errors.is_empty() {
        return Err(Error::new(format!(
            "these files could not be made into a package:\n{}",
            errors.join("\n")
        )));
    }
    Ok(Converted {
        folder: temp,
        notes,
    })
}

fn choose<'a>(found: &'a [Found<'a>], wanted: Option<&str>) -> Result<&'a Found<'a>> {
    let all: Vec<_> = found
        .iter()
        .filter(|f| f.adapter.tool.kind == Kind::Compositor)
        .collect();
    let ids: Vec<_> = all.iter().map(|f| f.adapter.tool.id.as_str()).collect();
    match (wanted, all.as_slice()) {
        (_, []) => Err(Error::new(
            "there is no donburi.toml, and no config for a compositor Donburi knows",
        )),
        (None, [one]) => Ok(one),
        (None, _) => Err(Error::choose(
            format!(
                "there are configs for {}. Choose one with --compositor <name>",
                ids.join(", ")
            ),
            ids.iter().map(ToString::to_string).collect(),
        )),
        (Some(id), _) => all
            .iter()
            .find(|f| f.adapter.tool.id == id)
            .copied()
            .ok_or_else(|| {
                Error::new(format!(
                    "there is no config for `{id}`, only for {}",
                    ids.join(", ")
                ))
            }),
    }
}

/// Names of folders in `~/.config` that any file mentions.
fn mentions(dir: &Path) -> BTreeSet<String> {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:\.config|CONFIG_HOME\}?|@DONBURI_CONFIG@)/([\w-][\w.-]*)").expect("tested")
    });
    lines(dir)
        .iter()
        .flat_map(|l| {
            PATTERN
                .captures_iter(l)
                .map(|c| c[1].to_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn size(path: &Path, depth: usize) -> u64 {
    if depth > 32 {
        return u64::MAX / 4;
    }
    match fs::read_dir(path) {
        Ok(entries) => entries
            .flatten()
            .map(|e| size(&e.path(), depth + 1))
            .fold(0, u64::saturating_add),
        Err(_) => fs::metadata(path).map_or(0, |m| m.len()),
    }
}

/// Notes files outside `~/.config` that the package will not have, such as wallpapers.
fn elsewhere(dir: &Path, notes: &mut Vec<String>) {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:~|\$HOME|\$\{HOME\}|/home/[\w.-]+)/[\w.-][\w./-]*").expect("tested")
    });
    let all: BTreeSet<String> = lines(dir)
        .iter()
        .flat_map(|l| {
            PATTERN
                .find_iter(l)
                .map(|m| m.as_str().to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|p| !p.contains("/.config"))
        .collect();
    let shown = 10;
    notes.extend(
        all.iter()
            .take(shown)
            .map(|p| format!("{p} is mentioned but not included")),
    );
    if all.len() > shown {
        notes.push(format!(
            "{} more paths are mentioned but not included",
            all.len() - shown
        ));
    }
}

/// Replaces anyone's home folder with placeholders. Returns whether there were any.
fn placeholders(path: &Path) -> Result<bool> {
    static HOME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"/home/[\w.-]+(/\.config\b)?").expect("tested"));
    let mut any = false;
    let files = if path.is_dir() {
        archive::files(path)?.iter().map(|f| path.join(f)).collect()
    } else {
        vec![path.to_owned()]
    };
    for file in files.iter().filter(|f| !f.is_symlink()) {
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };
        let new = HOME.replace_all(&text, |c: &regex::Captures| {
            if c.get(1).is_some() {
                "@DONBURI_CONFIG@"
            } else {
                "@DONBURI_HOME@"
            }
        });
        if new != text {
            fs::write(file, new.as_ref()).doing("write", file)?;
            any = true;
        }
    }
    Ok(any)
}

fn quote(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

#[allow(clippy::too_many_arguments)]
fn manifest(
    dir: &Path,
    id: &str,
    options: &Options,
    compositor: &Found,
    parts: &[Part],
    bare: &[String],
    extra: &[String],
    look: &Appearance,
) -> Result<String> {
    let map = |folder: &str| -> Result<String> {
        let template = if placeholders(&dir.join("files").join(folder))? {
            ", template = true"
        } else {
            ""
        };
        Ok(format!(
            "{{ source = {}, target = {}{template} }}",
            quote(&format!("files/{folder}")),
            quote(&format!("{{config}}/{folder}"))
        ))
    };
    let (author, name) = id.split_once('/').unwrap_or(("local", id));
    let id = format!("{}/{}", slug(author), slug(name));
    let title: Vec<String> = slug(name)
        .split('-')
        .map(|w| w[..1].to_uppercase() + &w[1..])
        .collect();
    let mut out = format!(
        "# Made by Donburi from files that were not a package. Check it before sharing.\n# Every key: `donburi docs manifest`\n\nformat = 1\n\n[package]\nid = {}\nname = {}\nversion = \"0.1.0\"\nsummary = {}\nauthors = [{}]\n",
        quote(&id),
        quote(&title.join(" ")),
        quote(&format!("A {} desktop.", compositor.adapter.tool.name)),
        quote(&slug(author)),
    );
    let web = options
        .origin
        .as_ref()
        .filter(|o| o.starts_with("https://") && !o.contains('@'));
    if let Some(origin) = web {
        let _ = writeln!(out, "repository = {}", quote(origin));
    }
    let _ = write!(
        out,
        "\n[environment]\ncompositor = {}\nfiles = [{}]\n",
        quote(&compositor.adapter.tool.id),
        map(&compositor.folder)?
    );
    for p in parts {
        let _ = write!(out, "\n[components.{}]\n", p.found.adapter.tool.id);
        if !p.enabled {
            out.push_str("enabled = false\n");
        } else if let Some(start) = p.start {
            let _ = writeln!(
                out,
                "start = \"{start}\"  # to let Donburi turn it off, remove this and the line that starts it"
            );
        }
        if let Some(name) = &p.found.name {
            let _ = writeln!(out, "config = {}", quote(name));
        }
        if p.found.adapter.tool.provides.is_empty()
            && p.found.adapter.tool.default_start == Some(Start::Session)
        {
            out.push_str("provides = [\"widgets\"]  # list what it really does, such as \"bar\" or \"notifications\"\n");
        }
        if p.maps {
            let _ = writeln!(out, "files = [{}]", map(&p.found.folder)?);
        }
    }
    for id in bare {
        let _ = write!(out, "\n[components.{id}]\nstart = \"compositor\"\n");
    }
    for folder in extra {
        let map = map(folder)?;
        let _ = write!(out, "\n[[files]]  # used or mentioned by several files\n");
        for part in map.trim_matches(['{', '}', ' ']).split(", ") {
            let _ = writeln!(out, "{part}");
        }
    }
    let look = toml::to_string(look).map_err(|e| Error::new(e.to_string()))?;
    let look: String = look
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('['))
        .map(|l| format!("{l}\n"))
        .collect();
    if !look.is_empty() {
        let _ = write!(out, "\n[appearance]\n{look}");
    }
    Ok(out)
}
