//! A pantry from an author's offer to a user's update, with real git repositories on this computer.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use donburi_core::{
    convert::Options as Guess,
    export,
    pantry::{self, News, Query},
    privacy::Identity,
    shelve::{self, Options},
    source,
    store::{Paths, Store},
    update,
};

struct World {
    dir: PathBuf,
    paths: Paths,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {said}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn write(path: PathBuf, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn commit(dir: &Path) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "x"]);
    git(dir, &["rev-parse", "HEAD"])
}

fn nobody() -> Identity {
    Identity::new("", "", "")
}

impl World {
    /// A rice by sam in a repository, and an empty pantry.
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("pantry-{name}"));
        let _ = fs::remove_dir_all(&dir);
        let w = World {
            paths: Paths::under(&dir.join("home")),
            dir,
        };
        for repository in ["rice", "pantry"] {
            fs::create_dir_all(w.dir.join(repository)).unwrap();
            git(&w.dir.join(repository), &["init", "-q", "-b", "main"]);
        }
        let public = format!("file://{}", w.rice().display());
        git(&w.rice(), &["remote", "add", "origin", &public]);
        w.release("1.0.0", "bindsym a exec one\n");
        commit(&w.dir.join("pantry"));
        w
    }

    fn rice(&self) -> PathBuf {
        self.dir.join("rice")
    }

    /// Commits a version of the rice, in a folder of its repository.
    fn release(&self, version: &str, config: &str) -> String {
        let to = self.rice().join("donburi");
        write(
            to.join("donburi.toml"),
            &format!(
                "format = 1\n[package]\nid = \"sam/moss\"\nname = \"Moss\"\nversion = \"{version}\"\nsummary = \"Soft and green.\"\nauthors = [\"sam\"]\nlicense = \"MIT\"\ntags = [\"calm\"]\n[[package.previews]]\nfile = \"shot.png\"\nalt = \"Moss\"\n[environment]\ncompositor = \"sway\"\nfiles = [{{ source = \"sway\", target = \"{{config}}/sway\" }}]\n[components.waybar]\n[appearance]\ncolor-scheme = \"dark\"\n"
            ),
        );
        write(to.join("sway/config"), config);
        image::RgbImage::new(1200, 800)
            .save(to.join("shot.png"))
            .unwrap();
        commit(&self.rice())
    }

    /// The author offers what is in the repository now.
    fn offer(&self) -> String {
        let to = self.rice().join("donburi");
        let ready = shelve::ready(&self.paths, &to, nobody(), true).unwrap();
        assert_eq!(ready.file, "rices/sam/moss.toml");
        write(self.dir.join("pantry").join(&ready.file), &ready.text);
        ready.text
    }

    /// What the pantry's own job does after a merge.
    fn publish(&self, all: bool) -> shelve::Built {
        let pantry = self.dir.join("pantry");
        commit(&pantry);
        let (last, out) = (self.dir.join("last"), self.dir.join("out"));
        let options = Options {
            previous: last.exists().then(|| last.clone()),
            all,
            local: true,
        };
        let built = shelve::build(&pantry, &out, &options).unwrap();
        let _ = fs::remove_dir_all(&last);
        fs::rename(&out, &last).unwrap();
        let site = self.dir.join("site");
        let _ = fs::remove_dir_all(&site);
        fs::create_dir(&site).unwrap();
        for file in ["catalog.json", "README.md"] {
            fs::copy(last.join(file), site.join(file)).unwrap();
        }
        let picture = last.join("pictures/sam/moss.jpg");
        if picture.exists() {
            fs::create_dir_all(site.join("pictures/sam")).unwrap();
            fs::copy(picture, site.join("pictures/sam/moss.jpg")).unwrap();
        }
        git(&site, &["init", "-q", "-b", "published"]);
        commit(&site);
        let to = pantry.display().to_string();
        git(&site, &["push", "-q", "-f", &to, "published"]);
        built
    }

    fn add(&self) {
        let folder = self.dir.join("pantry");
        pantry::add(&self.paths, "main", folder.to_str().unwrap()).unwrap();
    }

    fn open(&self, from: &str) -> donburi_core::store::Result<source::Package> {
        source::open(&self.paths, from, Guess::default())
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_rice_goes_from_its_author_to_a_user_and_is_updated() {
    let w = World::new("trip");
    w.offer();
    let offer = shelve::check(&w.dir.join("pantry"), Some("HEAD"), Some("sam"), true).unwrap();
    assert!(offer.passes, "{}", offer.report);
    for seen in [
        "NEW sam/moss",
        "Moss 1.0.0 by sam",
        "waybar: starts with",
        "Check by hand",
    ] {
        assert!(offer.report.contains(seen), "{seen}\n{}", offer.report);
    }
    assert_eq!(w.publish(false).trouble, [""; 0]);
    w.add();

    // Words may be in any place, and everything asked for must match.
    let all = pantry::all(&w.paths).unwrap();
    let count = |words: &str, compositor: Option<&str>| {
        let query = Query {
            words: words.into(),
            compositor: compositor.map(Into::into),
            ..Query::default()
        };
        query.pick(&all).len()
    };
    assert_eq!(
        (count("", None), count("mos CALM wayb dark", Some("sway"))),
        (1, 1)
    );
    assert_eq!(
        (count("moss loud", None), count("moss", Some("niri"))),
        (0, 0)
    );
    let small = all[0].pantry.picture(&w.paths, &all[0].rice).unwrap();
    let small = image::load_from_memory(&small).unwrap();
    assert_eq!((small.width(), small.height()), (600, 400));

    let store = Store::new(w.paths.clone());
    let env = w.open("sam/moss").unwrap().import(&store).unwrap();
    assert_eq!(env.origin.as_deref(), Some("main:sam/moss"));
    assert!(env.commit.is_some());
    let news = || pantry::news(&w.paths, &store.list().unwrap()).unwrap();
    assert!(news().is_empty());

    // The author's new work does not reach anybody until the entry changes.
    w.release("1.1.0", "bindsym a exec one\nexec two\n");
    assert_eq!(w.open("sam/moss").unwrap().commit, env.commit);
    w.offer();
    let offer = shelve::check(&w.dir.join("pantry"), Some("HEAD"), None, true).unwrap();
    assert!(offer.report.contains("CHANGED sam/moss") && offer.report.contains("exec two"));
    assert!(!offer.report.contains("exec one"), "{}", offer.report);
    w.publish(false);
    assert_eq!(pantry::refresh(&w.paths, Duration::ZERO).unwrap(), [""; 0]);
    assert_eq!(news()["sam/moss"], News::Newer("1.1.0".into()));
    let new = update::prepare(&store, &env, None).unwrap();
    update::apply(&store, &new, &Default::default()).unwrap();
    assert!(news().is_empty());

    // A new commit with the same package is not announced for ever.
    write(w.rice().join("notes"), "x");
    commit(&w.rice());
    w.offer();
    w.publish(false);
    pantry::refresh(&w.paths, Duration::ZERO).unwrap();
    assert_eq!(news().len(), 1);
    let env = store.find("moss").unwrap();
    assert!(update::prepare(&store, &env, None).unwrap().same);
    assert!(news().is_empty());
}

#[test]
fn harmful_rices_are_taken_out_and_reported_to_those_who_have_them() {
    let w = World::new("harm");
    w.offer();
    w.publish(false);
    w.add();
    let store = Store::new(w.paths.clone());
    // Also for a copy that did not come from the pantry.
    let folder = w.rice().join("donburi");
    store.import(&folder).unwrap();
    let pantry = w.dir.join("pantry");
    fs::remove_file(pantry.join("rices/sam/moss.toml")).unwrap();
    write(
        pantry.join("removed/sam/moss.toml"),
        "reason = \"It reads your keys.\"\nharmful = true\n",
    );
    let offer = shelve::check(&pantry, Some("HEAD"), None, true).unwrap();
    assert!(
        offer.report.contains("TAKEN OUT sam/moss") && offer.report.contains("reads your keys")
    );
    w.publish(false);
    let refused = w.open("sam/moss").err().unwrap().to_string();
    assert!(refused.contains("reads your keys"), "{refused}");
    let news = pantry::news(&w.paths, &store.list().unwrap()).unwrap();
    assert_eq!(
        news["sam/moss"],
        News::Harmful("It reads your keys.".into())
    );
}

#[test]
fn a_repository_that_is_gone_is_marked_and_returns() {
    let w = World::new("gone");
    w.offer();
    w.publish(false);
    w.add();
    let away = w.dir.join("away");
    fs::rename(w.rice(), &away).unwrap();
    assert!(w.publish(false).trouble.is_empty(), "it did not change");
    assert_eq!(w.publish(true).trouble.len(), 1);
    pantry::refresh(&w.paths, Duration::ZERO).unwrap();
    let all = pantry::all(&w.paths).unwrap();
    assert!(all[0].rice.unavailable && all[0].rice.picture.is_some());
    assert!(w.open("sam/moss").is_err());
    fs::rename(&away, w.rice()).unwrap();
    assert!(w.publish(false).trouble.is_empty());
    pantry::refresh(&w.paths, Duration::ZERO).unwrap();
    assert!(!pantry::all(&w.paths).unwrap()[0].rice.unavailable);
}

#[test]
fn wrong_offers_are_refused() {
    let w = World::new("wrong");
    let pantry = w.dir.join("pantry");
    let text = w.offer();
    let refused = |file: &str, text: &str, why: &str| {
        let _ = fs::remove_dir_all(pantry.join("rices"));
        write(pantry.join(file), text);
        let offer = shelve::check(&pantry, Some("HEAD"), None, true).unwrap();
        assert!(
            !offer.passes && offer.report.contains(why),
            "{why}\n{}",
            offer.report
        );
    };
    refused(
        "rices/eve/moss.toml",
        &text,
        "is `sam/moss`, and not `eve/moss`",
    );
    refused("rices/sam/Moss.toml", &text, "must be called");
    refused(
        "rices/sam/moss.toml",
        &(text.clone() + "x = 1\n"),
        "unknown field",
    );
    refused(
        "rices/sam/moss.toml",
        &text.replace("folder = \"donburi\"", "folder = \"..\""),
        "without a leading",
    );
    refused(
        "rices/sam/moss.toml",
        &text.replace("folder = \"donburi\"\n", ""),
        "no donburi.toml",
    );
    let there = git(&w.rice(), &["rev-parse", "HEAD"]);
    refused(
        "rices/sam/moss.toml",
        &text.replace(&there, &"0".repeat(40)),
        "cannot fetch",
    );
    // A folder that is a link must not lead out of the repository.
    std::os::unix::fs::symlink("/", w.rice().join("out")).unwrap();
    let there = commit(&w.rice());
    refused(
        "rices/sam/moss.toml",
        &format!(
            "repository = \"file://{}\"\ncommit = \"{there}\"\nfolder = \"out\"\n",
            w.rice().display()
        ),
        "leads outside",
    );
    // Local repositories are only for trying things out.
    assert!(!shelve::check(&pantry, None, None, false).unwrap().passes);
}

#[test]
fn an_author_hears_what_is_missing_before_offering() {
    let w = World::new("author");
    let to = w.rice().join("donburi");
    let ready = || shelve::ready(&w.paths, &to, nobody(), true);
    write(to.join("sway/config"), "changed\n");
    assert!(ready().unwrap_err().to_string().contains("not committed"));
    let text = fs::read_to_string(to.join("donburi.toml")).unwrap();
    write(
        to.join("donburi.toml"),
        &text.replace("license = \"MIT\"\n", ""),
    );
    commit(&w.rice());
    assert!(ready().unwrap_err().to_string().contains("license"));
    write(to.join("donburi.toml"), &text);
    write(to.join("sway/config"), "# me@sam.org\n");
    commit(&w.rice());
    assert_eq!(ready().unwrap().findings.len(), 1);
    // Not pushed: the published copy does not have the commit.
    let old = w.dir.join("old");
    git(&w.dir, &["clone", "-q", "rice", "old"]);
    let url = format!("file://{}", old.display());
    git(&w.rice(), &["remote", "set-url", "origin", &url]);
    w.release("2.0.0", "x\n");
    assert!(ready().unwrap_err().to_string().contains("Push it"));
}

#[test]
fn a_new_catalog_that_is_damaged_does_not_replace_the_old_one() {
    let w = World::new("damaged");
    w.offer();
    w.publish(false);
    w.add();
    let site = w.dir.join("site");
    for (text, why) in [
        ("{", "damaged"),
        ("{\"format\": 2}", "another version of Donburi"),
    ] {
        write(site.join("catalog.json"), text);
        commit(&site);
        let to = w.dir.join("pantry").display().to_string();
        git(&site, &["push", "-q", "-f", &to, "published"]);
        let problems = pantry::refresh(&w.paths, Duration::ZERO).unwrap();
        assert!(problems[0].contains(why), "{problems:?}");
        assert_eq!(pantry::all(&w.paths).unwrap().len(), 1);
    }
    pantry::remove(&w.paths, "main").unwrap();
    assert!(pantry::pantries(&w.paths).unwrap().is_empty());
    assert!(pantry::add(&w.paths, "x", "/nowhere").is_err());
}

#[test]
fn a_package_is_written_into_a_repository_without_losing_anything() {
    let w = World::new("folder");
    let store = Store::new(w.paths.clone());
    let env = store.import(&w.rice().join("donburi")).unwrap();
    let draft = export::draft(&store, &env, nobody(), false).unwrap();
    let to = w.dir.join("mine");
    assert_eq!(draft.write_folder(&to).unwrap(), [""; 0]);
    assert!(to.join("sway/config").exists());
    // Not under git, so what is there could be lost.
    assert!(draft.write_folder(&to).is_err());
    git(&to, &["init", "-q"]);
    write(to.join("LICENSE"), "MIT");
    commit(&to);
    assert_eq!(draft.write_folder(&to).unwrap(), ["LICENSE"]);
    write(to.join("sway/config"), "not saved");
    assert!(draft.write_folder(&to).is_err());
    let other = w.dir.join("other");
    write(other.join("x"), "x");
    assert!(draft.write_folder(&other).is_err() && other.join("x").exists());
}

#[test]
fn keys_are_not_reported_as_starting_by_themselves() {
    let w = World::new("keys");
    let to = w.rice().join("donburi");
    w.release(
        "1.0.0",
        "bindsym a exec one\n  bindcode 9 exec two\nexec three\n",
    );
    let folder = source::review(&to).unwrap().1.autostart;
    assert_eq!(folder, ["sway/config:3: exec three"]);
    // The same when the package names the file itself.
    let toml = fs::read_to_string(to.join("donburi.toml")).unwrap();
    let toml = toml.replace(
        "source = \"sway\", target = \"{config}/sway\"",
        "source = \"sway/config\", target = \"{config}/sway/config\"",
    );
    write(to.join("donburi.toml"), &toml);
    assert_eq!(source::review(&to).unwrap().1.autostart, folder);
}
