//! Pantries: public git repositories that list rices and say where to find them.
//!
//! A pantry holds one small [`Entry`] per rice. The rices stay in their authors' repositories.
//! [`shelve`](crate::shelve) makes one [`Catalog`] out of the entries, on a branch of the same
//! repository. This module fetches that branch, to search it and to import from it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    activation,
    check::{is_id, is_slug},
    git,
    manifest::ColorScheme,
    source,
    store::{Doing, Env, Error, Paths, Result, Temp, exists, read_toml, write_toml},
};

/// The pantry that everybody has, unless they choose otherwise.
const OFFICIAL: (&str, &str) = ("main", "https://github.com/daylerees/donburi-pantry");
/// The branch with the catalog, made by [`crate::shelve::build`].
pub const BRANCH: &str = "published";
pub const CATALOG: &str = "catalog.json";
/// The catalog format this build understands.
pub const FORMAT: u32 = 1;
/// Lists younger than this are not fetched again when somebody browses. Short, because fetching
/// takes about a second, and new rices that do not show up look like a fault.
pub const FRESH: Duration = Duration::from_secs(5 * 60);
/// Largest catalog and picture that are read.
const MAX_CATALOG: usize = 64 << 20;
const MAX_PICTURE: usize = 2 << 20;
const FETCHED: &str = "refs/donburi/published";
const NEW: &str = "refs/donburi/new";

/// `rices/<author>/<package>.toml` in a pantry: where one rice is.
///
/// Its name, summary, licence and pictures are read from its own `donburi.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Entry {
    /// Public address of the git repository, starting with `https://`. On GitHub, GitLab,
    /// Codeberg and SourceHut its owner must be the `author` of the rice.
    pub repository: String,
    /// The exact commit to use, as a full hash. People get this one, and nothing newer, until
    /// the entry changes.
    pub commit: String,
    /// Folder that holds `donburi.toml`, if it is not at the top of the repository.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// `removed/<author>/<package>.toml` in a pantry: a rice that was taken out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Removal {
    /// Why, in a sentence that people who have it can act on.
    pub reason: String,
    /// `true` if people should stop using it. Donburi then warns those who have it.
    #[serde(default)]
    pub harmful: bool,
}

/// Everything in a pantry, in one file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Catalog {
    pub format: u32,
    pub rices: Vec<Listing>,
    #[serde(default)]
    pub removed: Vec<Removed>,
}

/// One rice in a catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub version: String,
    pub summary: String,
    pub authors: Vec<String>,
    pub license: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub compositor: String,
    /// Adapter ids of the programs that are on by default.
    #[serde(default)]
    pub programs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<ColorScheme>,
    #[serde(default)]
    pub palette: BTreeMap<String, String>,
    #[serde(flatten)]
    pub entry: Entry,
    /// A small version of the first picture, in the same branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(default)]
    pub alt: String,
    /// The repository or commit could not be reached when the catalog was made.
    #[serde(default)]
    pub unavailable: bool,
}

/// A rice that was taken out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    pub id: String,
    pub reason: String,
    pub harmful: bool,
}

/// Hosts where the first part of the path is the account that owns the repository.
const HOSTS: [&str; 4] = ["github.com", "gitlab.com", "codeberg.org", "git.sr.ht"];

/// An account name as it looks in a package id.
fn as_author(owner: &str) -> String {
    let plain: String = owner
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let words: Vec<_> = plain.split('-').filter(|w| !w.is_empty()).collect();
    words.join("-")
}

impl Entry {
    /// The host and the account, if the address has both.
    pub fn owner(&self) -> Option<(&str, &str)> {
        let rest = self.repository.strip_prefix("https://")?;
        let mut parts = rest.split('/');
        Some((parts.next()?, parts.next()?))
    }

    /// Whether the address shows who the author is.
    pub fn shows_owner(&self) -> bool {
        self.owner().is_some_and(|(host, _)| HOSTS.contains(&host))
    }

    /// What is wrong with the entry itself. `local` allows repositories on this computer.
    pub fn problems(&self, id: &str, local: bool) -> Vec<String> {
        let mut out = Vec::new();
        let url = &self.repository;
        let plain = |c: char| c.is_ascii_alphanumeric() || "-._~/:%+".contains(c);
        let path = url.strip_prefix("https://").and_then(|r| r.split_once('/'));
        let public = path.is_some_and(|(host, path)| !host.is_empty() && !path.is_empty());
        if !(public || (local && url.starts_with("file:///"))) || !url.chars().all(plain) {
            out.push(format!(
                "repository: `{url}` must be a plain https:// address"
            ));
        }
        if !git::is_commit(&self.commit) {
            out.push(format!(
                "commit: `{}` must be a full commit hash, in lowercase",
                self.commit
            ));
        }
        if let Some(folder) = &self.folder
            && !source::is_plain_path(folder)
        {
            out.push(format!(
                "folder: `{folder}` must be a path in the repository, without a leading `/`, `./` or `..`"
            ));
        }
        let author = id.split('/').next().unwrap_or_default();
        if let Some((host, owner)) = self.owner()
            && self.shows_owner()
            && as_author(owner) != author
        {
            out.push(format!(
                "repository: belongs to `{owner}` on {host}, so the author must be `{}` and not `{author}`",
                as_author(owner)
            ));
        }
        out
    }
}

/// A pantry that Donburi looks in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pantry {
    /// Short name, used to say which pantry a rice came from.
    pub name: String,
    /// Git address.
    pub address: String,
}

/// `pantries.toml` in Donburi's config folder.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default)]
    pantry: Vec<Pantry>,
}

fn settings(paths: &Paths) -> PathBuf {
    paths.config.join("donburi/pantries.toml")
}

/// Every pantry to look in. The user's choice, or else the official one.
pub fn pantries(paths: &Paths) -> Result<Vec<Pantry>> {
    let chosen: Option<Settings> = read_toml(&settings(paths))?;
    // Tests use other folders, and must not depend on what is online.
    let official = activation::is_real(paths).then(|| Pantry {
        name: OFFICIAL.0.into(),
        address: OFFICIAL.1.into(),
    });
    let all = chosen.map_or_else(|| official.into_iter().collect(), |s| s.pantry);
    // The name becomes a folder.
    if let Some(bad) = all.iter().find(|p| !is_slug(&p.name)) {
        return Err(Error::new(format!(
            "{}: `{}` is not a name for a pantry. Use lowercase letters, digits and single hyphens",
            settings(paths).display(),
            bad.name
        )));
    }
    Ok(all)
}

/// Adds a pantry after fetching it, so that a wrong address is noticed at once.
pub fn add(paths: &Paths, name: &str, address: &str) -> Result<Pantry> {
    if !is_slug(name) {
        return Err(Error::new(format!(
            "`{name}` is not a name for a pantry. Use lowercase letters, digits and single hyphens"
        )));
    }
    let mut all = pantries(paths)?;
    if all.iter().any(|p| p.name == name) {
        return Err(Error::new(format!(
            "there is a pantry called `{name}` already"
        )));
    }
    let address = if source::is_git(address) {
        address.to_owned()
    } else {
        let path = Path::new(address);
        let full = path.canonicalize().doing("find", path)?;
        format!("file://{}", full.display())
    };
    let new = Pantry {
        name: name.into(),
        address,
    };
    new.forget(paths)?;
    if let Err(e) = new.refresh(paths) {
        new.forget(paths)?;
        return Err(e);
    }
    all.push(new.clone());
    write_toml(&settings(paths), &Settings { pantry: all })?;
    Ok(new)
}

/// Stops looking in a pantry. Environments from it stay.
pub fn remove(paths: &Paths, name: &str) -> Result<()> {
    let mut all = pantries(paths)?;
    let Some(at) = all.iter().position(|p| p.name == name) else {
        return Err(Error::new(format!("there is no pantry called `{name}`")));
    };
    let old = all.remove(at);
    write_toml(&settings(paths), &Settings { pantry: all })?;
    old.forget(paths)
}

impl Pantry {
    /// Holds a bare repository with the last catalog that was fetched.
    fn dir(&self, paths: &Paths) -> PathBuf {
        paths.records().join("pantries").join(&self.name)
    }

    fn forget(&self, paths: &Paths) -> Result<()> {
        let dir = self.dir(paths);
        if exists(&dir) {
            fs::remove_dir_all(&dir).doing("remove", &dir)?;
        }
        Ok(())
    }

    /// Whether rices may be on this computer: only if the pantry is too.
    fn is_local(&self) -> bool {
        self.address.starts_with("file://")
    }

    /// Gets the newest catalog. Keeps the one from before if anything is wrong with the new one.
    pub fn refresh(&self, paths: &Paths) -> Result<()> {
        let dir = self.dir(paths);
        let what = format!("fetch the pantry `{}`", self.name);
        if !dir.join("HEAD").exists() {
            fs::create_dir_all(&dir).doing("create", &dir)?;
            git::run(
                git::git(&dir).args(["init", "--quiet", "--bare", "--template="]),
                &what,
            )?;
        }
        git::run(
            git::git(&dir)
                .args(["fetch", "--quiet", "--depth=1", "--no-tags", "--force"])
                .args(["--no-write-fetch-head", "--", &self.address])
                .arg(format!("refs/heads/{BRANCH}:{NEW}")),
            &what,
        )?;
        self.read(paths, NEW)?;
        git::run(git::git(&dir).args(["update-ref", FETCHED, NEW]), &what)?;
        let stamp = dir.join("fetched");
        fs::write(&stamp, "").doing("write", &stamp)
    }

    /// How long ago the catalog was fetched.
    pub fn age(&self, paths: &Paths) -> Option<Duration> {
        let stamp = self.dir(paths).join("fetched").metadata().ok()?;
        // A clock that was set back counts as long ago.
        Some(stamp.modified().ok()?.elapsed().unwrap_or(Duration::MAX))
    }

    fn file(&self, paths: &Paths, at: &str, file: &str, most: usize) -> Result<Vec<u8>> {
        let dir = self.dir(paths);
        let what = format!("read {file} in the pantry `{}`", self.name);
        let name = format!("{at}:{file}");
        let size = git::line(git::git(&dir).args(["cat-file", "-s", &name]), &what)?;
        if size.parse::<usize>().is_ok_and(|s| s <= most) {
            return git::run(git::git(&dir).args(["cat-file", "blob", &name]), &what);
        }
        Err(Error::new(format!("cannot {what}: it is too large")))
    }

    fn read(&self, paths: &Paths, at: &str) -> Result<Catalog> {
        let data = self.file(paths, at, CATALOG, MAX_CATALOG)?;
        let damaged = |e| Error::new(format!("the pantry `{}` is damaged: {e}", self.name));
        // The format comes first, because a newer one may look different.
        let value: serde_json::Value = serde_json::from_slice(&data).map_err(damaged)?;
        if value["format"] != FORMAT {
            return Err(Error::new(format!(
                "the pantry `{}` needs another version of Donburi",
                self.name
            )));
        }
        let mut catalog: Catalog = serde_json::from_value(value).map_err(damaged)?;
        catalog
            .rices
            .retain(|r| is_id(&r.id) && r.entry.problems(&r.id, self.is_local()).is_empty());
        Ok(catalog)
    }

    /// The catalog as it was last fetched, if it ever was.
    pub fn catalog(&self, paths: &Paths) -> Result<Option<Catalog>> {
        if self.age(paths).is_none() {
            return Ok(None);
        }
        self.read(paths, FETCHED).map(Some)
    }

    /// The small picture of a rice, as it is in the file.
    pub fn picture(&self, paths: &Paths, rice: &Listing) -> Option<Vec<u8>> {
        let file = rice.picture.as_ref().filter(|p| source::is_plain_path(p))?;
        self.file(paths, FETCHED, file, MAX_PICTURE).ok()
    }
}

/// Fetches catalogs that are older than `than`. Returns what went wrong, one line for each.
pub fn refresh(paths: &Paths, than: Duration) -> Result<Vec<String>> {
    let old = pantries(paths)?
        .into_iter()
        .filter(|p| p.age(paths).is_none_or(|age| age >= than));
    Ok(old
        .filter_map(|p| p.refresh(paths).err())
        .map(|e| e.to_string())
        .collect())
}

/// What to look for. Everything given must match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Each word must be the start of a word in the name, summary, tags or programs.
    pub words: String,
    pub compositor: Option<String>,
    pub scheme: Option<ColorScheme>,
    pub tag: Option<String>,
}

impl Query {
    /// How well a rice matches: lower is better. Nothing if it does not.
    fn rank(&self, r: &Listing) -> Option<usize> {
        if self.compositor.as_ref().is_some_and(|c| *c != r.compositor)
            || self.scheme.is_some_and(|s| r.color_scheme != Some(s))
            || self.tag.as_ref().is_some_and(|t| !r.tags.contains(t))
        {
            return None;
        }
        let words = |text: &str| -> Vec<String> {
            let text = text.to_lowercase();
            let split = text.split(|c: char| !c.is_alphanumeric());
            split.filter(|w| !w.is_empty()).map(str::to_owned).collect()
        };
        let scheme = match r.color_scheme {
            Some(ColorScheme::Dark) => "dark",
            Some(ColorScheme::Light) => "light",
            None => "",
        };
        let name = words(&format!("{} {}", r.name, r.id));
        let rest = words(&format!(
            "{} {} {} {} {} {scheme}",
            r.summary,
            r.authors.join(" "),
            r.tags.join(" "),
            r.programs.join(" "),
            r.compositor
        ));
        let mut rank = 0;
        for wanted in words(&self.words) {
            let has = |all: &[String]| all.iter().any(|w| w.starts_with(&wanted));
            if !has(&name) {
                if !has(&rest) {
                    return None;
                }
                rank += 1;
            }
        }
        Some(rank)
    }

    /// Those that match, best first.
    pub fn pick<'a>(&self, all: impl IntoIterator<Item = &'a Found>) -> Vec<&'a Found> {
        let mut out: Vec<_> = all
            .into_iter()
            .filter_map(|f| self.rank(&f.rice).map(|rank| (rank, f)))
            .collect();
        out.sort_by_cached_key(|(rank, f)| (*rank, f.rice.name.to_lowercase(), f.address()));
        out.into_iter().map(|(_, f)| f).collect()
    }
}

/// A rice, and the pantry it is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub pantry: Pantry,
    pub rice: Listing,
}

impl Found {
    /// What to import, such as `main:sam/quiet-forest`.
    pub fn address(&self) -> String {
        format!("{}:{}", self.pantry.name, self.rice.id)
    }
}

/// Every rice in the catalogs that were fetched.
pub fn all(paths: &Paths) -> Result<Vec<Found>> {
    let mut out = Vec::new();
    for pantry in pantries(paths)? {
        let Some(catalog) = pantry.catalog(paths)? else {
            continue;
        };
        out.extend(catalog.rices.into_iter().map(|rice| Found {
            pantry: pantry.clone(),
            rice,
        }));
    }
    Ok(out)
}

/// `pantry:author/package` or `author/package`, in its parts.
pub(crate) fn parse(from: &str) -> Option<(Option<&str>, &str)> {
    match from.split_once(':') {
        Some((pantry, id)) => (is_slug(pantry) && is_id(id)).then_some((Some(pantry), id)),
        None => is_id(from).then_some((None, from)),
    }
}

/// Finds a rice by its address, in newly fetched catalogs. Also returns things to know.
pub(crate) fn find(paths: &Paths, pantry: Option<&str>, id: &str) -> Result<(Found, Vec<String>)> {
    let mut among = pantries(paths)?;
    among.retain(|p| pantry.is_none_or(|name| p.name == name));
    if among.is_empty() {
        return Err(Error::new(match pantry {
            Some(name) => format!("there is no pantry called `{name}`"),
            None => format!(
                "`{id}` is not a folder here, and there is no pantry to look in. Add one with `donburi pantry add`"
            ),
        }));
    }
    let mut notes = Vec::new();
    let mut found = Vec::new();
    for p in among {
        if let Err(e) = p.refresh(paths) {
            notes.push(format!("This may be out of date: {e}"));
        }
        let Some(catalog) = p.catalog(paths)? else {
            continue;
        };
        if let Some(r) = catalog.removed.iter().find(|r| r.id == id) {
            return Err(Error::new(format!(
                "`{id}` was taken out of the pantry `{}`: {}",
                p.name, r.reason
            )));
        }
        let rice = catalog.rices.into_iter().find(|r| r.id == id);
        found.extend(rice.map(|rice| Found { pantry: p, rice }));
    }
    match found.len() {
        0 => Err(Error::new(
            [format!("no pantry has `{id}`")]
                .into_iter()
                .chain(notes)
                .collect::<Vec<_>>()
                .join("\n"),
        )),
        1 => Ok((found.remove(0), notes)),
        _ => {
            let names: Vec<_> = found.iter().map(Found::address).collect();
            Err(Error::new(format!(
                "several pantries have it. Say which: {}",
                names.join(" or ")
            )))
        }
    }
}

/// Fetches the files of an entry. The folder with `donburi.toml` is the second value.
pub(crate) fn fetch(temp: &Path, entry: &Entry, as_stranger: bool) -> Result<(Temp, PathBuf)> {
    let temp = Temp::new(temp)?;
    let to = temp.path().join("repository");
    git::commit(&entry.repository, &entry.commit, &to, as_stranger)?;
    let dir = match &entry.folder {
        Some(folder) => source::inside(&to, folder)
            .map_err(|e| Error::new(format!("the folder `{folder}` {e}")))?,
        None => to,
    };
    if !dir.join("donburi.toml").is_file() {
        return Err(Error::new(format!(
            "{} has no donburi.toml there",
            entry.repository
        )));
    }
    Ok((temp, dir))
}

/// Something the user should know about an environment they have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// There is another version in the pantry it came from.
    Newer(String),
    /// It was taken out as harmful, with the reason.
    Harmful(String),
}

impl News {
    pub fn sentence(&self) -> String {
        match self {
            News::Newer(version) => format!("Version {version} is available"),
            News::Harmful(reason) => {
                format!("Stop using this. It was reported as harmful: {reason}")
            }
        }
    }
}

/// News about environments, by id, from the catalogs that were fetched. Uses no network.
pub fn news(paths: &Paths, envs: &[Env]) -> Result<BTreeMap<String, News>> {
    let mut out = BTreeMap::new();
    if envs.is_empty() {
        return Ok(out);
    }
    for pantry in pantries(paths)? {
        let Some(catalog) = pantry.catalog(paths)? else {
            continue;
        };
        for env in envs {
            let id = env.id();
            // Also for those that were imported another way.
            if let Some(r) = catalog.removed.iter().find(|r| r.id == id && r.harmful) {
                out.insert(id.into(), News::Harmful(r.reason.clone()));
                continue;
            }
            let from = format!("{}:{id}", pantry.name);
            if env.origin.as_ref() != Some(&from) || out.contains_key(id) {
                continue;
            }
            let listed = catalog.rices.iter().find(|r| r.id == id && !r.unavailable);
            if let Some(r) = listed.filter(|r| env.commit.as_ref() != Some(&r.entry.commit)) {
                out.insert(id.into(), News::Newer(r.version.clone()));
            }
        }
    }
    Ok(out)
}

/// The compositors in a list of rices, for choosing one.
pub fn compositors(all: &[Found]) -> Vec<String> {
    let set: BTreeSet<_> = all.iter().map(|f| f.rice.compositor.clone()).collect();
    set.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(repository: &str) -> Entry {
        Entry {
            repository: repository.into(),
            commit: "a".repeat(40),
            folder: None,
        }
    }

    #[test]
    fn entries_must_be_public_exact_and_the_authors_own() {
        let good = [
            ("sam/x", "https://github.com/Sam/dots"),
            ("sam-lee/x", "https://github.com/Sam_Lee/dots.git"),
            ("sam/x", "https://git.sr.ht/~sam/dots"),
            ("sam/x", "https://git.example.org/dots"),
        ];
        for (id, url) in good {
            assert_eq!(entry(url).problems(id, false), [""; 0], "{url}");
        }
        for url in [
            "https://github.com/eve/dots",
            "https://me:pass@example.org/dots",
            "http://example.org/dots",
            "git@github.com:sam/dots",
            "file:///home/sam/dots",
            "https://example.org",
            "https://example.org/a b",
            "https://example.org/a#main",
            "--upload-pack=x",
        ] {
            assert!(!entry(url).problems("sam/x", false).is_empty(), "{url}");
        }
        for commit in ["main", "abc123", &"A".repeat(40), &"-".repeat(40)] {
            let mut e = entry("https://github.com/sam/dots");
            e.commit = commit.into();
            assert_eq!(e.problems("sam/x", false).len(), 1, "{commit}");
        }
        for folder in ["../x", "/x", ".", "", "a/../b"] {
            let mut e = entry("https://github.com/sam/dots");
            e.folder = Some(folder.into());
            assert_eq!(e.problems("sam/x", false).len(), 1, "{folder}");
        }
    }

    #[test]
    fn names_are_told_apart_from_addresses() {
        assert_eq!(parse("sam/x"), Some((None, "sam/x")));
        assert_eq!(parse("main:sam/x"), Some((Some("main"), "sam/x")));
        for not in [
            "x",
            "./sam/x",
            "/sam/x",
            "sam/x/y",
            "git@h:sam/x",
            "https://a/b",
            "a.rice",
        ] {
            assert_eq!(parse(not), None, "{not}");
        }
    }
}
