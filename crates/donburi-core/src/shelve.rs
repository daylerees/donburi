//! Looking after a pantry: checking what is offered, and making the catalog. Also gets an
//! author's entry ready.
//!
//! Nothing from a rice is run. It is fetched, read, and its first picture is made smaller.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::de::DeserializeOwned;

use crate::{
    archive, check,
    check::{Severity, is_id},
    git::{self, git},
    manifest::Manifest,
    pantry::{BRANCH, CATALOG, Catalog, Entry, FORMAT, Listing, Removal, Removed, fetch},
    privacy::{self, Finding, Identity},
    source::{self, Review},
    store::{Doing, Error, Paths, Result, exists},
    update,
};

/// Larger rices are not listed.
const MAX_BYTES: u64 = 200 << 20;
const MAX_NAME: usize = 60;
const MAX_SUMMARY: usize = 120;
const MAX_TAGS: usize = 12;
/// Size of the small pictures, enough for a card on a dense screen.
const SMALL: (u32, u32) = (640, 400);
/// Pictures come from anyone, so their size is limited before they are read.
const MAX_SIDE: u32 = 16_384;
const MAX_MEMORY: u64 = 256 << 20;
/// How many rices are fetched at once.
const AT_ONCE: usize = 6;

/// What is written in a pantry.
#[derive(Debug, Default)]
struct Shelves {
    rices: BTreeMap<String, Entry>,
    removed: BTreeMap<String, Removal>,
    /// Mistakes, each starting with the file it is in.
    problems: Vec<String>,
}

/// Reads `<dir>/<author>/<package>.toml`, and reports everything else that is there.
fn read_all<T: DeserializeOwned>(
    dir: &Path,
    folder: &str,
    problems: &mut Vec<String>,
) -> Result<BTreeMap<String, T>> {
    let mut out = BTreeMap::new();
    let top = dir.join(folder);
    if !top.is_dir() {
        return Ok(out);
    }
    for file in archive::files(&top)? {
        let shown = format!("{folder}/{}", file.display());
        if file == Path::new(".gitkeep") {
            continue;
        }
        let id = file.to_str().and_then(|f| f.strip_suffix(".toml"));
        let Some(id) = id.filter(|id| is_id(id)) else {
            problems.push(format!(
                "{shown}: must be called `{folder}/<author>/<package>.toml`, in lowercase letters, digits and single hyphens"
            ));
            continue;
        };
        let full = top.join(&file);
        if full.is_symlink() {
            problems.push(format!("{shown}: must not be a link"));
            continue;
        }
        match fs::read_to_string(&full)
            .map_err(|e| e.to_string())
            .and_then(|t| toml::from_str(&t).map_err(|e| e.to_string()))
        {
            Ok(value) => {
                out.insert(id.to_owned(), value);
            }
            Err(e) => problems.push(format!("{shown}: {}", e.trim_end())),
        }
    }
    Ok(out)
}

impl Shelves {
    fn read(dir: &Path, local: bool) -> Result<Self> {
        let mut problems = Vec::new();
        let rices: BTreeMap<String, Entry> = read_all(dir, "rices", &mut problems)?;
        let removed: BTreeMap<String, Removal> = read_all(dir, "removed", &mut problems)?;
        for (id, entry) in &rices {
            let found = entry.problems(id, local).into_iter();
            problems.extend(found.map(|p| format!("rices/{id}.toml: {p}")));
            if removed.contains_key(id) {
                problems.push(format!("{id}: is in both `rices` and `removed`"));
            }
        }
        for (id, r) in &removed {
            if r.reason.trim().is_empty() {
                problems.push(format!("removed/{id}.toml: needs a reason"));
            }
        }
        Ok(Shelves {
            rices,
            removed,
            problems,
        })
    }
}

/// A rice that was fetched and read.
struct Examined {
    manifest: Option<Manifest>,
    review: Review,
    /// Why it cannot be listed.
    problems: Vec<String>,
    findings: Vec<Finding>,
    /// Files that are not text, so nobody has searched them.
    unread: Vec<String>,
    /// The first picture, made small.
    picture: Option<Vec<u8>>,
}

/// Checks a package as it would be listed.
fn examine(id: &str, dir: &Path, who: Identity) -> Result<Examined> {
    let report = check::check(dir, true);
    let mut problems: Vec<_> = report
        .problems
        .iter()
        .filter(|p| p.severity == Severity::Error)
        .map(ToString::to_string)
        .collect();
    let mut out = Examined {
        manifest: None,
        review: Review::default(),
        problems: Vec::new(),
        findings: Vec::new(),
        unread: Vec::new(),
        picture: None,
    };
    let bytes: u64 = archive::files(dir)?
        .iter()
        .filter_map(|f| dir.join(f).symlink_metadata().ok())
        .map(|m| m.len())
        .sum();
    if bytes > MAX_BYTES {
        problems.push(format!(
            "is {} MB, and the most is {} MB",
            bytes >> 20,
            MAX_BYTES >> 20
        ));
    }
    if let Some(m) = &report.manifest {
        let p = &m.package;
        if p.id != id {
            problems.push(format!("package.id: is `{}`, and not `{id}`", p.id));
        }
        for (what, text, most) in [
            ("name", &p.name, MAX_NAME),
            ("summary", &p.summary, MAX_SUMMARY),
        ] {
            let long = text.chars().count();
            if text.trim().is_empty() || long > most || text.contains(char::is_control) {
                problems.push(format!(
                    "package.{what}: must be one line of 1 to {most} characters"
                ));
            }
        }
        if p.tags.len() > MAX_TAGS {
            problems.push(format!("package.tags: has more than {MAX_TAGS}"));
        }
        if let Some(first) = p.previews.first()
            && let Ok(file) = check::inside(dir, &first.file)
        {
            match small(&file) {
                Ok(data) => out.picture = Some(data),
                Err(e) => problems.push(format!("{}: {e}", first.file)),
            }
        }
        let public: Vec<&str> = p
            .authors
            .iter()
            .map(String::as_str)
            .chain(id.split('/').next())
            .collect();
        let adapters = check::adapters(dir);
        let keys: Vec<_> = adapters
            .values()
            .flat_map(|a| a.private.keys.clone())
            .collect();
        let search = privacy::search(dir, &who.except(&public), &keys)?;
        out.findings = search.findings;
        out.unread = search.unread;
        if !report.has_errors() {
            out.review = source::review(dir)?.1;
        }
    }
    out.manifest = report.manifest;
    out.problems = problems;
    Ok(out)
}

/// A picture as a small JPEG, without anything else that was in the file.
fn small(file: &Path) -> std::result::Result<Vec<u8>, String> {
    let cannot = |e: &dyn std::fmt::Display| format!("cannot be read as a picture: {e}");
    let mut reader = image::ImageReader::open(file)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|e| cannot(&e))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);
    let picture = reader.decode().map_err(|e| cannot(&e))?;
    let mut out = Cursor::new(Vec::new());
    let coder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
    picture
        .thumbnail(SMALL.0, SMALL.1)
        .into_rgb8()
        .write_with_encoder(coder)
        .map_err(|e| cannot(&e))?;
    Ok(out.into_inner())
}

fn listing(id: &str, entry: &Entry, m: &Manifest) -> Listing {
    let p = &m.package;
    Listing {
        id: id.into(),
        name: p.name.clone(),
        version: p.version.clone(),
        summary: p.summary.clone(),
        authors: p.authors.clone(),
        license: p.license.clone().unwrap_or_default(),
        tags: p.tags.clone(),
        compositor: m.environment.compositor.clone(),
        programs: m
            .components
            .iter()
            .filter(|(_, c)| c.enabled)
            .map(|(name, c)| c.adapter.clone().unwrap_or_else(|| name.clone()))
            .collect(),
        color_scheme: m.appearance.color_scheme,
        palette: m.appearance.palette.clone(),
        entry: entry.clone(),
        picture: Some(format!("pictures/{id}.jpg")),
        alt: p
            .previews
            .first()
            .map(|p| p.alt.clone())
            .unwrap_or_default(),
        unavailable: false,
    }
}

/// Does something for each of many, a few at a time. Keeps the order.
fn each<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = Mutex::new(0..all.len());
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(all.len()) {
            s.spawn(|| {
                loop {
                    let Some(n) = next.lock().expect("no panics").next() else {
                        break;
                    };
                    let result = work(&all[n]);
                    done.lock().expect("no panics").push((n, result));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no panics");
    done.sort_by_key(|(n, _)| *n);
    done.into_iter().map(|(_, r)| r).collect()
}

/// How to make a catalog.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The catalog from last time. What has not changed is taken from it.
    pub previous: Option<PathBuf>,
    /// Look at every rice again, to notice those that are gone.
    pub all: bool,
    /// Allow repositories on this computer.
    pub local: bool,
}

/// What was made.
#[derive(Debug, Default)]
pub struct Built {
    pub rices: usize,
    /// Rices that could not be reached, or no longer pass, with the reason.
    pub trouble: Vec<String>,
}

/// Makes the catalog and the small pictures of the pantry in `dir`. Writes them to `out`, which
/// must not exist yet. Its contents belong on the pantry's `published` branch.
pub fn build(dir: &Path, out: &Path, options: &Options) -> Result<Built> {
    let shelves = Shelves::read(dir, options.local)?;
    if !shelves.problems.is_empty() {
        return Err(Error::new(shelves.problems.join("\n")));
    }
    if exists(out) {
        return Err(Error::new(format!("{} already exists", out.display())));
    }
    let mut before: BTreeMap<String, Listing> = BTreeMap::new();
    if let Some(folder) = &options.previous {
        let file = folder.join(CATALOG);
        if file.exists() {
            let text = fs::read(&file).doing("read", &file)?;
            let old: Catalog = serde_json::from_slice(&text)
                .map_err(|e| Error::new(format!("{} is damaged: {e}", file.display())))?;
            before.extend(old.rices.into_iter().map(|r| (r.id.clone(), r)));
        }
    }
    let old_picture = |rice: &Listing| -> Option<Vec<u8>> {
        let file = rice.picture.as_ref()?;
        fs::read(options.previous.as_ref()?.join(file)).ok()
    };
    let temp = std::env::temp_dir();
    let all: Vec<_> = shelves.rices.iter().collect();
    let made = each(&all, |(id, entry)| {
        let old = before.get(*id);
        let same = old.filter(|o| o.entry == **entry);
        if let Some(old) = same.filter(|o| !options.all && !o.unavailable)
            && let Some(picture) = old_picture(old)
        {
            return (Some((old.clone(), Some(picture))), None);
        }
        let looked = fetch(&temp, entry, true)
            .and_then(|(_temp, dir)| examine(id, &dir, Identity::default()));
        let why = match looked {
            Ok(x) => match (x.manifest, x.picture) {
                (Some(m), Some(picture)) if x.problems.is_empty() => {
                    return (Some((listing(id, entry, &m), Some(picture))), None);
                }
                _ => x.problems.join("; "),
            },
            Err(e) => e.to_string(),
        };
        // It stays visible as unavailable, and returns by itself once it can be reached.
        let kept = old.map(|old| {
            let picture = old_picture(old);
            let gone = Listing {
                entry: (*entry).clone(),
                unavailable: true,
                ..old.clone()
            };
            (gone, picture)
        });
        (kept, Some(format!("{id}: {why}")))
    });

    let mut built = Built::default();
    let mut catalog = Catalog {
        format: FORMAT,
        ..Catalog::default()
    };
    fs::create_dir_all(out).doing("create", out)?;
    for (rice, trouble) in made {
        built.trouble.extend(trouble);
        let Some((mut rice, picture)) = rice else {
            continue;
        };
        rice.picture = picture
            .is_some()
            .then(|| format!("pictures/{}.jpg", rice.id));
        if let (Some(data), Some(name)) = (picture, &rice.picture) {
            let file = out.join(name);
            let folder = file.parent().expect("is in a folder");
            fs::create_dir_all(folder).doing("create", folder)?;
            fs::write(&file, data).doing("write", &file)?;
        }
        catalog.rices.push(rice);
    }
    built.rices = catalog.rices.len();
    catalog.removed = shelves
        .removed
        .into_iter()
        .map(|(id, r)| Removed {
            id,
            reason: r.reason,
            harmful: r.harmful,
        })
        .collect();
    let text = serde_json::to_string_pretty(&catalog).expect("is valid JSON") + "\n";
    let file = out.join(CATALOG);
    fs::write(&file, text).doing("write", &file)?;
    let about = format!(
        "This branch is made by `donburi pantry build`. Do not edit it.\n\nDonburi reads `{CATALOG}` and the pictures from the `{BRANCH}` branch. The entries are on the main branch.\n"
    );
    let file = out.join("README.md");
    fs::write(&file, about).doing("write", &file)?;
    Ok(built)
}

/// What a reviewer needs to know about a change to a pantry.
#[derive(Debug, Default)]
pub struct Offer {
    /// Plain text. Parts of it come from the rices, so do not treat it as Markdown.
    pub report: String,
    /// Whether everything that a computer can check is fine.
    pub passes: bool,
}

fn section(out: &mut String, title: &str, lines: &[String]) {
    if !lines.is_empty() {
        let _ = writeln!(out, "  {title}:");
        for line in lines {
            // Nothing in a rice may look like part of the report.
            let line: String = line
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let _ = writeln!(out, "    {line}");
        }
    }
}

/// Checks a pantry. With `since`, a git commit of the pantry, also fetches every rice that is new
/// or changed after it, and describes them. `by` is the GitHub account that offers the change.
pub fn check(dir: &Path, since: Option<&str>, by: Option<&str>, local: bool) -> Result<Offer> {
    let shelves = Shelves::read(dir, local)?;
    let mut out = String::new();
    section(&mut out, "MUST BE FIXED", &shelves.problems);
    let mut passes = shelves.problems.is_empty();
    let Some(since) = since else {
        let _ = writeln!(
            out,
            "{} rices and {} removed",
            shelves.rices.len(),
            shelves.removed.len()
        );
        return Ok(Offer {
            report: out,
            passes,
        });
    };
    let since = git::line(
        git(dir)
            .args(["rev-parse", "--verify", "--end-of-options"])
            .arg(format!("{since}^{{commit}}")),
        "find where the change starts",
    )?;
    let old_files = git::run(
        git(dir).args(["ls-tree", "-r", "-z", "--name-only", "--full-tree", &since]),
        "read the pantry as it was",
    )?;
    let old_files: Vec<_> = String::from_utf8_lossy(&old_files)
        .split('\0')
        .map(str::to_owned)
        .collect();
    let mut old: BTreeMap<String, Entry> = BTreeMap::new();
    for file in &old_files {
        let id = file
            .strip_prefix("rices/")
            .and_then(|f| f.strip_suffix(".toml"));
        let Some(id) = id.filter(|id| is_id(id)) else {
            continue;
        };
        // Only those that may have changed.
        let text = git::run(
            git(dir).args(["cat-file", "blob", &format!("{since}:{file}")]),
            "read the pantry as it was",
        )?;
        if let Ok(entry) = toml::from_str(&String::from_utf8_lossy(&text)) {
            old.insert(id.to_owned(), entry);
        }
    }

    let changed: Vec<_> = shelves
        .rices
        .iter()
        .filter(|(id, e)| old.get(*id) != Some(e) && e.problems(id, local).is_empty())
        .collect();
    let described = each(&changed, |(id, entry)| {
        describe(id, entry, old.get(*id), by)
    });
    for (text, good) in described {
        out += &text;
        passes &= good;
    }
    for id in old.keys().filter(|id| !shelves.rices.contains_key(*id)) {
        let _ = writeln!(out, "TAKEN OUT {id}");
        let why = shelves.removed.get(id).map(|r| r.reason.clone());
        let why = why.unwrap_or_else(|| {
            "without a reason in `removed`, so people who have it are told nothing".into()
        });
        section(&mut out, "Why", &[why]);
    }
    let others = git::run(
        git(dir).args(["diff", "--name-only", "-z", "--no-ext-diff", &since, "--"]),
        "compare with the pantry as it was",
    )?;
    let others: Vec<_> = String::from_utf8_lossy(&others)
        .split('\0')
        .filter(|f| !f.is_empty() && !f.starts_with("rices/"))
        .map(str::to_owned)
        .collect();
    if !others.is_empty() {
        let _ = writeln!(out, "OTHER FILES");
        section(&mut out, "Also changed, so read these yourself", &others);
    }
    if out.is_empty() {
        out = "No rice is new or changed\n".into();
    }
    Ok(Offer {
        report: out,
        passes,
    })
}

/// One new or changed rice, for a reviewer, and whether it passes.
fn describe(id: &str, entry: &Entry, old: Option<&Entry>, by: Option<&str>) -> (String, bool) {
    let mut out = String::new();
    let word = if old.is_some() { "CHANGED" } else { "NEW" };
    let _ = writeln!(out, "{word} {id}");
    let mut place = vec![entry.repository.clone(), entry.commit.clone()];
    place.extend(entry.folder.clone());
    section(&mut out, "Where", &place);
    let mut hand = Vec::new();
    match (entry.owner(), by) {
        (Some(("github.com", owner)), Some(by)) if owner.eq_ignore_ascii_case(by) => {}
        (_, Some(by)) => hand.push(format!(
            "That `{by}`, who offers this, controls the repository"
        )),
        (_, None) => hand.push("That whoever offers this controls the repository".into()),
    }
    if let Some(old) = old.filter(|o| o.repository != entry.repository) {
        hand.push(format!("The repository was {} before", old.repository));
    }
    let temp = std::env::temp_dir();
    let looked = fetch(&temp, entry, true)
        .and_then(|(t, dir)| Ok((examine(id, &dir, Identity::default())?, t, dir)));
    let (x, _temp, dir) = match looked {
        Ok(x) => x,
        Err(e) => {
            section(&mut out, "MUST BE FIXED", &[e.to_string()]);
            return (out, false);
        }
    };
    if let Some(m) = &x.manifest {
        let p = &m.package;
        let mut about = vec![
            format!("{} {} by {}", p.name, p.version, p.authors.join(", ")),
            p.summary.clone(),
            format!("Licence: {}", p.license.as_deref().unwrap_or("none")),
        ];
        about.extend(p.based_on.iter().map(|b| format!("Based on {b}")));
        about.extend(
            p.assets
                .iter()
                .map(|a| format!("{}: {} by {}", a.file, a.license, a.credit)),
        );
        section(&mut out, "About", &about);
    }
    section(&mut out, "MUST BE FIXED", &x.problems);

    let mut runs: Vec<String> = x
        .review
        .components
        .iter()
        .map(|(name, how)| format!("{name}: {how}"))
        .chain(x.review.autostart.clone())
        .chain(x.review.scripts.clone())
        .collect();
    let mut title = "Runs, so read these";
    if let Some(old) = old {
        // Compared with what reviewers saw last time.
        match fetch(&temp, old, true)
            .and_then(|(_temp, before)| update::new_programs(&before, &dir, &x.review))
        {
            Ok(new) => {
                runs = new;
                title = "New or changed things that run, so read these";
                if runs.is_empty() {
                    section(&mut out, title, &["none".into()]);
                }
            }
            Err(_) => hand.push("Everything, because the version before is gone".into()),
        }
    }
    section(&mut out, title, &runs);
    let findings: Vec<_> = x.findings.iter().map(ToString::to_string).collect();
    section(&mut out, "Looks private, so ask the author", &findings);
    section(&mut out, "Not text, so not searched", &x.unread);
    section(&mut out, "Warnings", &x.review.warnings);
    section(&mut out, "Check by hand", &hand);
    (out, x.problems.is_empty())
}

/// An entry that an author can offer to a pantry.
#[derive(Debug)]
pub struct Ready {
    pub id: String,
    /// Where the entry goes in the pantry.
    pub file: String,
    pub text: String,
    /// What looks private. The author decides.
    pub findings: Vec<Finding>,
    pub unread: Vec<String>,
}

/// A repository address that everybody can use, without a login.
fn public_address(remote: &str) -> Option<String> {
    let clean = |host: &str, path: &str| {
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        (!host.is_empty() && !path.is_empty()).then(|| format!("https://{host}/{path}"))
    };
    if let Some(rest) = remote.strip_prefix("https://") {
        let (host, path) = rest.split_once('/')?;
        return clean(host, path);
    }
    if let Some(rest) = remote.strip_prefix("ssh://") {
        let (host, path) = rest.split_once('/')?;
        return clean(host.split(':').next()?, path);
    }
    if remote.contains("://") {
        return None;
    }
    let (host, path) = remote.split_once(':')?;
    (!host.contains('/')).then(|| clean(host, path))?
}

/// Gets an entry ready for the package in `dir`, which must be in a git repository and be
/// published already. Fetches it again as a stranger, so that what is checked is what others
/// get. Changes and sends nothing.
pub fn ready(paths: &Paths, dir: &Path, who: Identity, local: bool) -> Result<Ready> {
    let dir = dir.canonicalize().doing("find", dir)?;
    if !dir.join("donburi.toml").is_file() {
        return Err(Error::new(format!(
            "{} has no donburi.toml. Make a folder from an environment with `donburi export <name> --folder <folder>`",
            dir.display()
        )));
    }
    let ask = |args: &[&str], what: &str| git::line(git(&dir).args(args), what);
    let folder = ask(
        &["rev-parse", "--show-prefix"],
        "find the git repository of this folder",
    )?;
    let changes = ask(&["status", "--porcelain", "--", "."], "look for changes")?;
    if !changes.is_empty() {
        return Err(Error::new(format!(
            "some files are not committed yet:\n{changes}"
        )));
    }
    let commit = ask(&["rev-parse", "HEAD"], "find the commit")?;
    let remote = ask(
        &["remote", "get-url", "origin"],
        "find where this repository is published",
    )?;
    let repository = if local && remote.starts_with("file:///") {
        remote
    } else {
        public_address(&remote).ok_or_else(|| {
            Error::new(format!("`{remote}` is not an address that others can use"))
        })?
    };
    let folder = folder.trim_end_matches('/');
    let entry = Entry {
        repository,
        commit,
        folder: (!folder.is_empty()).then(|| folder.to_owned()),
    };
    let (_temp, public) = fetch(&paths.temp(), &entry, true).map_err(|e| {
        Error::new(format!(
            "others cannot get this commit. Push it, and check that the repository is public.\n{e}"
        ))
    })?;
    let id = check::check(&public, true)
        .manifest
        .map(|m| m.package.id)
        .unwrap_or_default();
    let x = examine(&id, &public, who)?;
    let mut problems = x.problems;
    problems.extend(entry.problems(&id, local));
    if !problems.is_empty() {
        return Err(Error::new(format!(
            "this must be fixed first:\n{}",
            problems.join("\n")
        )));
    }
    let text =
        toml::to_string(&entry).map_err(|e| Error::new(format!("cannot write the entry: {e}")))?;
    Ok(Ready {
        file: format!("rices/{id}.toml"),
        id,
        text,
        findings: x.findings,
        unread: x.unread,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_made_public() {
        for (remote, public) in [
            ("git@github.com:sam/x.git", "https://github.com/sam/x"),
            (
                "ssh://git@codeberg.org:22/sam/x",
                "https://codeberg.org/sam/x",
            ),
            (
                "https://me:pw@gitlab.com/sam/x.git",
                "https://gitlab.com/sam/x",
            ),
            ("git@git.sr.ht:~sam/x", "https://git.sr.ht/~sam/x"),
        ] {
            assert_eq!(public_address(remote).as_deref(), Some(public));
        }
        for not in ["/home/sam/x", "file:///x", "../x", "http://x.org/a"] {
            assert_eq!(public_address(not), None, "{not}");
        }
    }
}
