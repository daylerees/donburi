use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::*;

/// A throwaway home folder with two overlapping environments and some files of the user's own.
struct Home {
    dir: PathBuf,
    store: Store,
}

static COUNT: AtomicUsize = AtomicUsize::new(0);

impl Home {
    fn new() -> Self {
        let name = format!(
            "donburi-test-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        let home = Home {
            store: Store::new(Paths::under(&dir)),
            dir,
        };
        home.write(".config/sway/config", "my sway");
        home.write(".config/sway/extra", "my extra");
        home.write(".config/kitty/kitty.conf", "my kitty");
        home.write(".config/unrelated/file", "leave me");
        home.write("dotfiles/mako", "my mako");
        fs::create_dir_all(home.dir.join(".config/mako")).unwrap();
        symlink("../../dotfiles/mako", home.dir.join(".config/mako/config")).unwrap();
        // One claims whole folders where the other claims a file in them, both ways round.
        home.import(
            "t/one",
            r#"
files = [{ source = "files/sway", target = "{config}/sway" }]
[components.kitty]
files = [{ source = "files/kitty/kitty.conf", target = "{config}/kitty/kitty.conf" }]
[components.mako]
files = [{ source = "files/mako/config", target = "{config}/mako/config" }]
[components.fuzzel]
enabled = false
files = [{ source = "files/fuzzel", target = "{config}/fuzzel" }]
"#,
        );
        home.import(
            "t/two",
            r#"
files = [{ source = "files/sway/config", target = "{config}/sway/config", template = true }]
[components.kitty]
files = [{ source = "files/kitty", target = "{config}/kitty" }]
[components.waybar]
files = [{ source = "files/waybar/deep", target = "{config}/waybar/very/deep" }]
[components.mako]
files = [{ source = "files/mako/config", target = "{config}/mako/config" }]
[local.screen]
file = "screen.conf"
description = "Screens."
default = "ok"
"#,
        );
        home
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.dir.join(path)).unwrap()
    }

    fn import(&self, id: &str, rest: &str) {
        let package = format!("source/{id}");
        self.write(&format!("{package}/donburi.toml"), &format!(
            "format = 1\n[package]\nid = \"{id}\"\nname = \"T\"\nversion = \"1.0.0\"\nsummary = \"T.\"\nauthors = [\"t\"]\n[environment]\ncompositor = \"sway\"\n{rest}"));
        let include = if id == "t/two" {
            "include @DONBURI_LOCAL@/screen.conf"
        } else {
            ""
        };
        for file in [
            "sway/config",
            "kitty/kitty.conf",
            "mako/config",
            "fuzzel/fuzzel.ini",
            "waybar/deep/style.css",
        ] {
            let include = if file == "sway/config" { include } else { "" };
            self.write(
                &format!("{package}/files/{file}"),
                &format!("{id} {file} {include}"),
            );
        }
        self.store.import(&self.dir.join(&package)).unwrap();
        fs::remove_dir_all(self.dir.join("source")).unwrap();
    }

    fn open(&self) -> Switcher {
        Switcher::open(self.store.clone()).unwrap()
    }

    /// Everything in the home folder except Donburi's own folders. Links are not followed.
    fn snapshot(&self) -> BTreeMap<PathBuf, String> {
        fn walk(path: &Path, out: &mut BTreeMap<PathBuf, String>) {
            let kind = path.symlink_metadata().unwrap().file_type();
            if kind.is_symlink() {
                out.insert(
                    path.into(),
                    format!("-> {}", fs::read_link(path).unwrap().display()),
                );
            } else if kind.is_dir() {
                if path.ends_with(".local") {
                    return;
                }
                out.insert(path.into(), "folder".into());
                for entry in fs::read_dir(path).unwrap() {
                    walk(&entry.unwrap().path(), out);
                }
            } else {
                out.insert(path.into(), fs::read_to_string(path).unwrap());
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.dir, &mut out);
        out
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn env(id: &str) -> Desktop {
    Desktop::Environment(id.into())
}

#[test]
fn switches_and_returns_every_original() {
    let home = Home::new();
    let original = home.snapshot();
    let mut s = home.open();
    s.switch(&env("t/one")).unwrap();
    assert!(home.read(".config/sway/config").starts_with("t/one"));
    assert!(home.read(".config/mako/config").starts_with("t/one"));
    assert!(
        !home.dir.join(".config/fuzzel").exists(),
        "disabled components are not linked"
    );
    let one = home.snapshot();
    s.switch(&env("t/two")).unwrap();
    assert!(
        home.read(".config/waybar/very/deep/style.css")
            .starts_with("t/two")
    );
    assert_eq!(home.read(".config/sway/extra"), "my extra");
    assert_eq!(s.rollback().unwrap(), env("t/one"));
    assert_eq!(home.snapshot(), one);
    s.switch(&Desktop::Original).unwrap();
    assert_eq!(home.snapshot(), original);
    assert_eq!(home.read("dotfiles/mako"), "my mako");
}

#[test]
fn placeholders_are_filled_in_and_the_package_is_untouched() {
    let home = Home::new();
    home.open().switch(&env("t/two")).unwrap();
    let text = home.read(".config/sway/config");
    let path = text.split("include ").nth(1).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "ok");
    let kept = home
        .dir
        .join(".local/share/donburi/envs/t/two/package/files/sway/config");
    assert!(
        fs::read_to_string(kept)
            .unwrap()
            .contains("@DONBURI_LOCAL@")
    );
}

/// The desktops to switch between when interrupting at every step.
fn journeys() -> Vec<(Desktop, Desktop)> {
    let all = [Desktop::Original, env("t/one"), env("t/two")];
    all.iter()
        .flat_map(|a| {
            all.iter()
                .filter(move |b| a != *b)
                .map(move |b| (a.clone(), b.clone()))
        })
        .collect()
}

/// Sets up `from`, then switches to `to` with a fault at step `at`. `None` once past the end.
fn interrupted(
    from: &Desktop,
    to: &Desktop,
    at: usize,
    crash: bool,
) -> Option<(Home, [BTreeMap<PathBuf, String>; 2])> {
    let home = Home::new();
    let original = home.snapshot();
    let mut s = home.open();
    if *from != Desktop::Original {
        s.switch(from).unwrap();
    }
    let before = home.snapshot();
    s.fault = Some((at, crash));
    s.switch(to).is_err().then_some(())?;
    drop(s);
    Some((home, [original, before]))
}

#[test]
fn a_failure_at_any_step_changes_nothing() {
    let mut tried = 0;
    for (from, to) in journeys() {
        for at in 0.. {
            let Some((home, [original, before])) = interrupted(&from, &to, at, false) else {
                break;
            };
            assert_eq!(home.snapshot(), before, "{from:?} to {to:?}, step {at}");
            let mut s = home.open();
            assert!(!s.state.switching);
            assert_eq!(s.state.current, from);
            s.switch(&Desktop::Original).unwrap();
            assert_eq!(home.snapshot(), original);
            tried += 1;
        }
    }
    assert!(tried > 60, "only {tried} steps were tried");
}

#[test]
fn a_crash_at_any_step_is_recoverable_even_if_recovery_crashes_too() {
    let mut tried = 0;
    for (from, to) in journeys() {
        for at in 0.. {
            let mut past_the_end = false;
            for again in 0.. {
                let Some((home, [original, before])) = interrupted(&from, &to, at, true) else {
                    past_the_end = true;
                    break;
                };
                let mut s = home.open();
                s.fault = Some((again, true));
                let finished = s.recover().is_ok();
                drop(s);
                let mut s = home.open();
                s.recover().unwrap();
                assert_eq!(
                    home.snapshot(),
                    before,
                    "{from:?} to {to:?}, steps {at} and {again}"
                );
                assert_eq!(s.state.current, from);
                s.switch(&Desktop::Original).unwrap();
                assert_eq!(
                    home.snapshot(),
                    original,
                    "{from:?} to {to:?}, steps {at} and {again}"
                );
                tried += 1;
                if finished {
                    break;
                }
            }
            if past_the_end {
                break;
            }
        }
    }
    assert!(tried > 500, "only {tried} pairs were tried");
}

#[test]
fn nothing_else_runs_until_an_interrupted_switch_is_recovered() {
    let (home, _) = interrupted(&Desktop::Original, &env("t/one"), 5, true).unwrap();
    assert!(status(&home.store.paths).unwrap().interrupted);
    assert!(
        home.open()
            .switch(&env("t/two"))
            .unwrap_err()
            .to_string()
            .contains("donburi recover")
    );
}

#[test]
fn a_file_saved_over_its_link_stays_with_the_environment() {
    let home = Home::new();
    let original = home.snapshot();
    let mut s = home.open();
    s.switch(&env("t/one")).unwrap();
    let file = home.dir.join(".config/kitty/kitty.conf");
    fs::remove_file(&file).unwrap();
    fs::write(&file, "changed by kitty").unwrap();
    assert_eq!(
        status(&home.store.paths).unwrap().replaced,
        std::slice::from_ref(&file)
    );
    s.switch(&Desktop::Original).unwrap();
    assert_eq!(home.snapshot(), original);
    s.switch(&env("t/one")).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "changed by kitty");
    assert!(fs::read_link(&file).is_ok());
}

#[test]
fn components_turn_on_and_off() {
    let home = Home::new();
    let mut s = home.open();
    s.switch(&env("t/one")).unwrap();
    let before = home.snapshot();
    let one = || home.store.find("one").unwrap();
    s.set_enabled(&one(), "fuzzel", true).unwrap();
    assert!(home.read(".config/fuzzel/fuzzel.ini").starts_with("t/one"));
    s.set_enabled(&one(), "kitty", false).unwrap();
    assert_eq!(home.read(".config/kitty/kitty.conf"), "my kitty");
    assert_eq!(
        s.state.previous,
        Some(Desktop::Original),
        "not counted as a switch"
    );
    s.set_enabled(&one(), "kitty", true).unwrap();
    s.set_enabled(&one(), "fuzzel", false).unwrap();
    assert_eq!(home.snapshot(), before);
    assert_eq!(
        one().settings,
        Default::default(),
        "defaults are not written down"
    );
    assert!(
        s.set_enabled(&one(), "kity", true)
            .unwrap_err()
            .to_string()
            .contains("It has: fuzzel, kitty, mako")
    );
}

#[test]
fn files_in_the_way_are_refused_not_overwritten() {
    let home = Home::new();
    home.write(".config/kitty/.kitty.conf.donburi-original", "precious");
    let before = home.snapshot();
    let error = home.open().switch(&env("t/one")).unwrap_err().to_string();
    assert!(
        error.contains("already exists") && error.contains("Nothing was changed"),
        "{error}"
    );
    assert_eq!(home.snapshot(), before);
}

#[test]
fn nix_managed_files_are_refused() {
    let home = Home::new();
    let file = home.dir.join(".config/kitty/kitty.conf");
    fs::remove_file(&file).unwrap();
    symlink("/nix/store/abc/kitty.conf", &file).unwrap();
    let before = home.snapshot();
    assert!(
        home.open()
            .switch(&env("t/one"))
            .unwrap_err()
            .to_string()
            .contains("Home Manager")
    );
    assert_eq!(home.snapshot(), before);
}

#[test]
fn only_one_command_runs_at_a_time() {
    let home = Home::new();
    let _first = home.open();
    assert!(Switcher::open(home.store.clone()).is_err());
}

#[test]
fn environments_in_use_are_not_removed() {
    let home = Home::new();
    let mut s = home.open();
    s.switch(&env("t/one")).unwrap();
    let one = home.store.find("t/one").unwrap();
    assert!(s.remove(&one).is_err());
    s.switch(&env("t/two")).unwrap();
    s.remove(&one).unwrap();
    assert_eq!(home.store.list().unwrap().len(), 1);
    assert!(
        s.rollback().is_err(),
        "the removed one is no longer there to go back to"
    );
}

#[test]
fn plan_matches_and_changes_nothing() {
    let home = Home::new();
    let mut s = home.open();
    s.switch(&env("t/one")).unwrap();
    let before = home.snapshot();
    let c = |p: &str| home.dir.join(".config").join(p);
    assert_eq!(
        s.plan(&env("t/two")).unwrap(),
        [
            Change::Restore(c("sway")),
            Change::Restore(c("kitty/kitty.conf")),
            Change::Link {
                target: c("sway/config"),
                moves_original: true
            },
            Change::Link {
                target: c("kitty"),
                moves_original: true
            },
            Change::Repoint(c("mako/config")),
            Change::Link {
                target: c("waybar/very/deep"),
                moves_original: false
            },
        ]
    );
    assert_eq!(home.snapshot(), before);
}

#[test]
fn import_refuses_bad_packages_and_leaves_nothing() {
    let home = Home::new();
    home.write("bad/donburi.toml", "format = 1\n");
    assert!(home.store.import(&home.dir.join("bad")).is_err());
    let again = home.dir.join(".local/share/donburi/envs/t/one/package");
    assert!(
        home.store
            .import(&again)
            .unwrap_err()
            .to_string()
            .contains("already imported")
    );
    assert_eq!(home.store.list().unwrap().len(), 2);
}

/// Interrupts starting and ending a session at every step, over the user's own files and over
/// an environment that was already linked.
#[test]
fn a_crash_at_any_step_of_a_session_is_recoverable() {
    let mut tried = 0;
    for under in [Desktop::Original, env("t/one")] {
        for at in 0.. {
            let home = Home::new();
            let mut s = home.open();
            s.switch(&under).unwrap();
            let before = home.snapshot();
            let previous = s.state.previous.clone();
            s.fault = Some((at, true));
            let two = home.store.find("t/two").unwrap();
            let ended = s.begin_session(&two).and_then(|()| s.end_session());
            drop(s);
            let mut s = home.open();
            s.end_session().unwrap();
            assert_eq!(home.snapshot(), before, "over {under:?}, step {at}");
            assert_eq!(s.state.current, under);
            assert_eq!(
                s.state.previous, previous,
                "sessions are not something to roll back to"
            );
            tried += 1;
            if ended.is_ok() {
                break;
            }
        }
    }
    assert!(tried > 15, "only {tried} steps were tried");
}

#[test]
fn a_session_that_crashed_blocks_switching_until_recovered() {
    let home = Home::new();
    let original = home.snapshot();
    let two = home.store.find("t/two").unwrap();
    home.open().begin_session(&two).unwrap();
    assert!(status(&home.store.paths).unwrap().interrupted);
    let error = home.open().switch(&env("t/one")).unwrap_err().to_string();
    assert!(error.contains("donburi recover"), "{error}");
    assert!(session::recover(&home.store).unwrap());
    assert_eq!(home.snapshot(), original);
    assert!(!session::recover(&home.store).unwrap());
}
