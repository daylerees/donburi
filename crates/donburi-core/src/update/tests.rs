use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::{store::Paths, switch::Desktop};

struct Home(PathBuf, Store);

const LINES: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

impl Home {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("donburi-upd-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Home(dir.clone(), Store::new(Paths::under(&dir)))
    }

    /// Writes the package, in place of the version that was there.
    fn package(&self, version: &str, extra: &str, files: &[(&str, &str)]) -> String {
        let dir = self.0.join("p");
        let _ = fs::remove_dir_all(&dir);
        let toml = format!(
            "format = 1\n[package]\nid = \"t/t\"\nname = \"T\"\nversion = \"{version}\"\nsummary = \"T.\"\nauthors = [\"t\"]\n[environment]\ncompositor = \"sway\"\nfiles = [{{ source = \"sway\", target = \"{{config}}/sway\", template = true }}]\n{extra}"
        );
        for (name, text) in files.iter().chain(&[("donburi.toml", toml.as_str())]) {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir.display().to_string()
    }

    fn import(&self, from: &str) -> Env {
        source::open(&self.1.paths, from, Options::default())
            .unwrap()
            .import(&self.1)
            .unwrap()
    }

    fn update(&self, env: &Env, take: &[&str]) -> (Update, Env) {
        let update = prepare(&self.1, env, None).unwrap();
        let take = take.iter().map(ToString::to_string).collect();
        let env = apply(&self.1, &update, &take).unwrap();
        (update, env)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sway(env: &Env, name: &str) -> PathBuf {
    env.dir.join("live/config/sway").join(name)
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn each_kind_of_change_goes_the_right_way() {
    let home = Home::new();
    let old = [
        ("sway/config", "a\n"),
        ("sway/mine", "a\n"),
        ("sway/theirs", "a\n"),
        ("sway/both", LINES),
        ("sway/clash", "a\n"),
        ("sway/gone", "a\n"),
        ("sway/gone-but-mine", "a\n"),
        ("sway/deleted", "a\n"),
        ("sway/path", "@DONBURI_CONFIG@/x\n"),
    ];
    let env = home.import(&home.package("1.0.0", "", &old));
    fs::write(sway(&env, "mine"), "mine\n").unwrap();
    fs::write(sway(&env, "both"), LINES.replace("one", "ONE")).unwrap();
    fs::write(sway(&env, "clash"), "mine\n").unwrap();
    fs::write(sway(&env, "gone-but-mine"), "mine\n").unwrap();
    fs::write(sway(&env, "extra"), "mine\n").unwrap();
    fs::remove_file(sway(&env, "deleted")).unwrap();

    let both = LINES.replace("seven", "SEVEN");
    let new = [
        ("sway/config", "a\n"),
        ("sway/mine", "a\n"),
        ("sway/theirs", "new\n"),
        ("sway/both", both.as_str()),
        ("sway/clash", "new\n"),
        ("sway/deleted", "a\n"),
        ("sway/path", "@DONBURI_CONFIG@/x\n"),
        ("sway/sub/added", "new\n"),
    ];
    home.package("1.1.0", "", &new);
    let (u, env) = home.update(&env, &[]);
    let at = |names: &[&str]| -> Vec<String> {
        names.iter().map(|n| format!("config/sway/{n}")).collect()
    };
    assert_eq!(u.added, at(&["sub/added"]));
    assert_eq!(u.changed, at(&["theirs"]));
    assert_eq!(u.removed, at(&["gone"]));
    assert_eq!(u.merged, at(&["both"]));
    assert_eq!(u.conflicts, at(&["clash"]));
    assert_eq!(u.kept, at(&["deleted", "extra", "gone-but-mine", "mine"]));
    assert_eq!(
        (&*u.from_version, &*env.manifest.package.version),
        ("1.0.0", "1.1.0")
    );

    assert_eq!(read(sway(&env, "mine")), "mine\n");
    assert_eq!(read(sway(&env, "extra")), "mine\n");
    assert_eq!(read(sway(&env, "clash")), "mine\n");
    assert_eq!(
        read(sway(&env, "both")),
        LINES.replace("one", "ONE").replace("seven", "SEVEN")
    );
    assert!(!sway(&env, "gone").exists() && !sway(&env, "deleted").exists());
    assert_eq!(read(env.dir.join("conflicts/config/sway/clash")), "new\n");
    let config = home.1.paths.config.display().to_string();
    assert_eq!(read(sway(&env, "path")), format!("{config}/x\n"));

    // What was decided once does not come up again.
    let again = prepare(&home.1, &env, None).unwrap();
    assert!(again.same && again.conflicts.is_empty());
}

#[test]
fn an_update_can_be_undone_and_done_again() {
    let home = Home::new();
    let env = home.import(&home.package("1.0.0", "", &[("sway/config", "old\n")]));
    assert!(!can_undo(&env) && undo(&home.1, &env).is_err());
    home.package("2.0.0", "", &[("sway/config", "new\n")]);
    let (_, env) = home.update(&env, &[]);
    for text in ["old\n", "new\n"] {
        let env = undo(&home.1, &env).unwrap();
        assert_eq!(read(sway(&env, "config")), text);
        assert_eq!(home.1.list().unwrap().len(), 1);
    }
    home.1.delete(&env).unwrap();
    assert!(!home.1.paths.envs().join("t").exists(), "nothing is left");
}

#[test]
fn the_new_file_can_be_chosen_even_over_a_folder() {
    let home = Home::new();
    let env = home.import(&home.package("1.0.0", "", &[("sway/config", "a\n")]));
    fs::write(sway(&env, "config"), "mine\n").unwrap();
    fs::create_dir(sway(&env, "x")).unwrap();
    fs::write(sway(&env, "x/y"), "mine\n").unwrap();
    home.package(
        "1.0.1",
        "",
        &[("sway/config", "new\n"), ("sway/x", "file\n")],
    );
    let (u, env) = home.update(&env, &["config/sway/config", "config/sway/x"]);
    assert_eq!(u.conflicts, ["config/sway/config", "config/sway/x"]);
    assert_eq!(
        (read(sway(&env, "config")), read(sway(&env, "x"))),
        ("new\n".into(), "file\n".into())
    );
}

#[test]
fn choices_details_and_settings_for_this_computer_are_kept() {
    let home = Home::new();
    let extra = "[components.foot]\n[components.kitty]\nenabled = false\n[components.mako]\n[local.m]\nfile = \"m.conf\"\ndescription = \"M.\"\ndefault = \"# old\\n\"\n[local.n]\nfile = \"n.conf\"\ndescription = \"N.\"\ndefault = \"# old\\n\"\n";
    let files = [("sway/config", "a\n")];
    let env = home.import(&home.package("1.0.0", extra, &files));
    for (part, on) in [("foot", false), ("kitty", true), ("mako", false)] {
        let env = home.1.load("t/t").unwrap();
        Switcher::open(home.1.clone())
            .unwrap()
            .set_enabled(&env, part, on)
            .unwrap();
    }
    fs::write(env.dir.join("local/m.conf"), "output DP-1\n").unwrap();
    let shot = home.0.join("s.png");
    fs::write(&shot, b"\x89PNG\r\n\x1a\n\0\0\0\0IEND\0\0\0\0").unwrap();
    let env = details::add_picture(&home.1, &home.1.load("t/t").unwrap(), &shot, "Mine").unwrap();
    let to = Details {
        name: "My T".into(),
        ..Details::of(&env)
    };
    let env = details::save(&home.1, &env, &to, &[]).unwrap();
    assert!(
        prepare(&home.1, &env, None).unwrap().same,
        "only the user changed things"
    );

    // The new version drops mako, and turns kitty on itself.
    let extra = extra
        .replace("[components.mako]\n", "")
        .replace("enabled = false\n", "")
        .replace("old", "new");
    let from = home.package("1.1.0", &extra, &files);
    let toml = Path::new(&from).join("donburi.toml");
    let text = read(&toml).replace("summary = \"T.\"", "summary = \"New.\"");
    fs::write(&toml, text).unwrap();
    let (_, env) = home.update(&env, &[]);
    assert!(!env.is_enabled("foot") && env.is_enabled("kitty"));
    assert_eq!(env.settings.components.len(), 1);
    assert_eq!(read(env.dir.join("local/m.conf")), "output DP-1\n");
    assert_eq!(read(env.dir.join("local/n.conf")), "# new\n");
    let p = &env.manifest.package;
    assert_eq!(
        (&*p.name, &*p.summary, &*p.version),
        ("My T", "New.", "1.1.0")
    );
    assert_eq!(p.previews[0].alt, "Mine");
    assert!(env.dir.join("package").join(&p.previews[0].file).is_file());
    assert!(prepare(&home.1, &env, None).unwrap().same);
}

#[test]
fn an_environment_in_use_gets_its_new_links() {
    let home = Home::new();
    let files = [("sway/config", "a\n"), ("foot/foot.ini", "x\n")];
    let env = home.import(&home.package("1.0.0", "", &files));
    let on = Desktop::Environment("t/t".into());
    Switcher::open(home.1.clone()).unwrap().switch(&on).unwrap();
    let foot = home.1.paths.config.join("foot");
    fs::create_dir_all(&foot).unwrap();
    fs::write(foot.join("foot.ini"), "own\n").unwrap();
    let extra = "[components.foot]\nfiles = [{ source = \"foot\", target = \"{config}/foot\" }]\n";
    home.package("1.1.0", extra, &files);
    let (_, env) = home.update(&env, &[]);
    assert_eq!(read(foot.join("foot.ini")), "x\n");
    undo(&home.1, &env).unwrap();
    assert_eq!(
        read(foot.join("foot.ini")),
        "own\n",
        "the user's own is back"
    );
    assert_eq!(read(home.1.paths.config.join("sway/config")), "a\n");
}

#[test]
fn what_cannot_be_an_update_changes_nothing() {
    let home = Home::new();
    let files = [("sway/config", "a\n")];
    let from = home.package("1.0.0", "", &files);
    let env = home.import(&from);
    // Another package.
    let toml = Path::new(&from).join("donburi.toml");
    fs::write(&toml, read(&toml).replace("t/t", "t/other")).unwrap();
    assert!(prepare(&home.1, &env, None).is_err());
    // A broken one.
    fs::write(&toml, "x").unwrap();
    assert!(prepare(&home.1, &env, None).is_err());
    // Files that change between looking and updating.
    home.package("1.1.0", "", &[("sway/config", "new\n")]);
    let update = prepare(&home.1, &env, None).unwrap();
    fs::write(sway(&env, "config"), "just now\n").unwrap();
    assert!(apply(&home.1, &update, &BTreeSet::new()).is_err());
    assert_eq!(read(sway(&env, "config")), "just now\n");
    assert_eq!(
        home.1.load("t/t").unwrap().manifest.package.version,
        "1.0.0"
    );
}

#[test]
fn new_scripts_are_pointed_out() {
    let home = Home::new();
    let same = ("sway/same.sh", "#!/bin/sh\necho a\n");
    let env = home.import(&home.package("1.0.0", "", &[("sway/config", "exec a\n"), same]));
    let new = [
        ("sway/config", "gaps inner 1\nexec a\nexec b\n"),
        same,
        ("sway/new.sh", "#!/bin/sh\n"),
    ];
    home.package("1.1.0", "[components.foot]\n", &new);
    let runs = prepare(&home.1, &env, None).unwrap().runs;
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert!(runs[0].ends_with("exec b") && runs[1].starts_with("foot") && runs[2] == "sway/new.sh");
}
