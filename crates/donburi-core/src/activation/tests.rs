use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

const PACKAGE: &str = r#"format = 1
[package]
id = "t/ID"
name = "T"
version = "1.0.0"
summary = "T."
authors = ["t"]
[environment]
compositor = "sway"
files = [{ source = "sway", target = "{config}/sway" }]
[components.mako]
"#;

struct Home(PathBuf, Store);

impl Home {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("donburi-act-{}-{n}", std::process::id()));
        let home = Home(dir.clone(), Store::new(Paths::under(&dir)));
        home.write(
            ".local/share/dbus-1/services/any-name.service",
            "[D-BUS Service]\nName=org.freedesktop.Notifications\nExec=/usr/bin/mako\nSystemdService=mako.service\n",
        );
        home
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn import(&self, id: &str, extra: &str) -> Env {
        let text = PACKAGE.replace("ID", id) + extra;
        self.write(&format!("{id}/donburi.toml"), &text);
        self.write(&format!("{id}/sway/config"), "gaps inner 5\n");
        self.1.import(&self.0.join(id)).unwrap()
    }

    fn state(&self, env: &Env) -> State {
        self_starters(env, &self.1.paths)[0].state.clone()
    }

    fn unit(&self) -> PathBuf {
        user_unit(&self.1.paths, "mako.service")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_program_is_stopped_only_when_asked_and_can_be_let_go() {
    let home = Home::new();
    let env = home.import("a", "");
    assert_eq!(home.state(&env), State::Free("mako.service".into()));
    assert!(!home.unit().is_symlink());
    assert_eq!(isolate(&home.1, &env).unwrap(), ["mako"]);
    assert!(is_nothing(&home.unit()));
    assert_eq!(home.state(&env), State::Stopped { by_donburi: true });
    assert!(isolate(&home.1, &env).unwrap().is_empty());
    assert!(allow(&home.1, &env).unwrap() && !home.unit().is_symlink());
    assert!(!allow(&home.1, &env).unwrap());
}

#[test]
fn what_the_user_uses_or_stopped_is_left_alone() {
    for (path, text) in [
        (".config/mako/config", "font=x"),
        (
            ".config/systemd/user/graphical-session.target.wants/mako.service",
            "",
        ),
        (".config/systemd/user/mako.service", "[Service]"),
    ] {
        let home = Home::new();
        let env = home.import("a", "");
        home.write(path, text);
        assert_eq!(home.state(&env), State::Yours, "{path}");
        assert!(isolate(&home.1, &env).unwrap().is_empty());
        assert_eq!(fs::read_to_string(home.0.join(path)).unwrap(), text);
    }
    let home = Home::new();
    let env = home.import("a", "");
    make_folder(&home.unit()).unwrap();
    symlink("/dev/null", home.unit()).unwrap();
    assert_eq!(home.state(&env), State::Stopped { by_donburi: false });
    assert!(!allow(&home.1, &env).unwrap() && is_nothing(&home.unit()));
}

#[test]
fn removing_the_last_environment_with_it_lets_a_program_go() {
    let home = Home::new();
    let (a, b) = (home.import("a", ""), home.import("b", ""));
    isolate(&home.1, &a).unwrap();
    let remove = |env| Switcher::open(home.1.clone()).unwrap().remove(env).unwrap();
    remove(&a);
    assert!(is_nothing(&home.unit()), "b has it too");
    remove(&b);
    assert!(!home.unit().is_symlink());
}

#[test]
fn a_session_holds_programs_back_and_cleans_up() {
    let home = Home::new();
    let paths = &home.1.paths;
    let name = paths
        .runtime
        .join("dbus-1/services/org.freedesktop.Notifications.service");
    let unit = |u: &str| paths.runtime.join("systemd/user").join(u);
    // Somebody else's file stays as it is.
    let other = unit("waybar.service");
    make_folder(&other).unwrap();
    fs::write(&other, "x").unwrap();

    let env = home.import("a", "");
    hold_back(&env, paths).unwrap();
    assert!(
        name.exists() && is_nothing(&unit("mako.service")) && is_nothing(&unit("dunst.service"))
    );
    // Opened by the user, not a desktop program.
    assert!(!unit("foot-server.service").is_symlink());
    assert!(let_go(paths).unwrap() && !let_go(paths).unwrap());
    assert!(!name.exists() && !unit("mako.service").is_symlink());
    assert_eq!(fs::read_to_string(&other).unwrap(), "x");
}

#[test]
fn an_environment_that_counts_on_the_system_is_not_held_back() {
    let home = Home::new();
    let env = home.import("a", "start = \"compositor\"\n");
    let runtime = &home.1.paths.runtime;
    hold_back(&env, &home.1.paths).unwrap();
    let service = |n: &str| runtime.join("dbus-1/services").join(n);
    assert!(!service("org.freedesktop.Notifications.service").exists());
    assert!(!runtime.join("systemd/user/mako.service").is_symlink());
    assert!(is_nothing(&runtime.join("systemd/user/dunst.service")));
}
