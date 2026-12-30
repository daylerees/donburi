//! Sharing: export and import, other people's dotfiles, and the user's own desktop.

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

use donburi_core::{
    archive,
    convert::{self, Options},
    export,
    privacy::Identity,
    source,
    store::{Env, Paths, Store},
};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("share-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Home(dir)
    }

    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn paths(&self) -> Paths {
        Paths::under(&self.0)
    }

    fn store(&self) -> Store {
        Store::new(self.paths())
    }

    fn open(&self, from: &str, options: Options) -> donburi_core::store::Result<source::Package> {
        source::open(&self.paths(), from, options)
    }

    /// Imports a folder in this home.
    fn import(&self, from: &str) -> Env {
        let package = self
            .open(self.0.join(from).to_str().unwrap(), Options::default())
            .unwrap();
        self.store().import(&package.dir).unwrap()
    }

    fn no_leftovers(&self) {
        let left = fs::read_dir(self.paths().temp())
            .map(Iterator::count)
            .unwrap_or(0);
        assert_eq!(left, 0, "temporary folders were left behind");
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn nobody() -> Identity {
    Identity::new("", "", "")
}

const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/quiet-forest");

#[test]
fn the_example_survives_export_and_import_unchanged() {
    let (a, b) = (Home::new("trip-a"), Home::new("trip-b"));
    let env = a.store().import(Path::new(EXAMPLE)).unwrap();
    let draft = export::draft(&a.store(), &env, nobody(), false).unwrap();
    assert_eq!(draft.search.findings, []);
    let file = a.0.join("x.rice");
    draft.write(&file).unwrap();
    drop(draft);
    a.no_leftovers();

    let package = b.open(file.to_str().unwrap(), Options::default()).unwrap();
    for file in [
        "donburi.toml",
        "files/niri/config.kdl",
        "files/waybar/style.css",
        "README.md",
    ] {
        assert_eq!(
            read(package.dir.join(file)),
            read(Path::new(EXAMPLE).join(file)),
            "{file}"
        );
    }
    let env = b.store().import(&package.dir).unwrap();
    let config = read(env.dir.join("live/config/niri/config.kdl"));
    assert!(config.contains(b.0.to_str().unwrap()) && !config.contains("share-trip-a"));
    drop(package);
    b.no_leftovers();
}

const SMALL: &str = r#"# My comment stays.
format = 1
[package]
id = "sam/small"
name = "Small"
version = "1.0.0"
summary = "S."
authors = ["sam"]
[environment]
compositor = "sway"
files = [{ source = "files/sway", target = "{config}/sway" }]
[components.mako]
files = [{ source = "files/mako", target = "{config}/mako" }]
[local.screen]
file = "screen"
description = "Screens."
"#;

fn small(home: &Home) -> Env {
    home.write("p/donburi.toml", SMALL);
    home.write("p/files/sway/config", "gaps inner 5\n");
    home.write("p/files/mako/config", "default-timeout=5\n");
    home.import("p")
}

#[test]
fn edits_are_exported_and_this_computer_is_not() {
    let home = Home::new("edits");
    let env = small(&home);
    let live = env.dir.join("live/config/sway");
    let at = home.0.display();
    fs::write(
        live.join("config"),
        format!("include {at}/.config/sway/x\nbg {at}/pic.png\nhost watchtower {at}er\n"),
    )
    .unwrap();
    fs::write(live.join("config.bak"), "old").unwrap();
    fs::write(live.join(".donburi-session"), "wrapper").unwrap();
    fs::write(env.dir.join("local/screen"), "SECRET SCREEN").unwrap();
    let who = || Identity::new("sam", "watchtower", "");
    let draft = export::draft(&home.store(), &env, who(), false).unwrap();
    let config = read(draft.folder().join("files/sway/config"));
    assert!(
        config.starts_with("include @DONBURI_CONFIG@/sway/x\nbg @DONBURI_HOME@/pic.png\n"),
        "{config}"
    );
    assert!(
        config.contains(&format!("{at}er")),
        "a longer path is someone else's: {config}"
    );
    let manifest = read(draft.folder().join("donburi.toml"));
    assert!(
        manifest.contains("# My comment stays.") && manifest.contains("template = true"),
        "{manifest}"
    );
    let names: Vec<_> = draft.files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["donburi.toml", "files/mako/config", "files/sway/config"]
    );
    assert!(draft.left_out.iter().any(|f| f.ends_with("config.bak")));
    // `sam` is the public author name, but the computer's name is not public.
    let what: Vec<_> = draft.search.findings.iter().map(|f| f.what).collect();
    assert!(
        what.contains(&"your computer's name") && !what.contains(&"your username"),
        "{what:?}"
    );
    let all: String = archive_text(draft.folder());
    assert!(!all.contains("SECRET SCREEN"));
}

fn archive_text(dir: &Path) -> String {
    let mut out = String::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        if entry.path().is_dir() {
            out += &archive_text(&entry.path());
        } else {
            out += &read(entry.path());
        }
    }
    out
}

#[test]
fn choices_are_exported_only_when_asked() {
    let home = Home::new("choices");
    let mut env = small(&home);
    env.settings.components.insert("mako".into(), false);
    let text = |keep| {
        read(
            export::draft(&home.store(), &env, nobody(), keep)
                .unwrap()
                .folder()
                .join("donburi.toml"),
        )
    };
    assert!(!text(false).contains("enabled"));
    assert!(text(true).contains("enabled = false"));
}

/// Dotfiles as people keep them, with the config folder at `config`.
fn dots(home: &Home, config: &str) {
    home.write(&format!("d/{config}/hypr/hyprland.conf"), "source = ~/.config/hypr/look.conf\nexec-once = waybar & ~/.config/scripts/go.sh\n# exec-once = dunst\nbind = SUPER, D, exec, fuzzel\n");
    home.write(
        &format!("d/{config}/hypr/look.conf"),
        "env = X,/home/author/.config/hypr\nenv = Y,/home/author/pics\n",
    );
    home.write(&format!("d/{config}/waybar/config.jsonc"), "{}");
    home.write(&format!("d/{config}/fuzzel/fuzzel.ini"), "[main]\n");
    home.write(&format!("d/{config}/kitty/kitty.conf"), "");
    home.write(
        &format!("d/{config}/scripts/go.sh"),
        "#!/bin/sh\nmako & swaybg -i ~/Pictures/wall.png\n",
    );
    home.write(&format!("d/{config}/unrelated/file"), "x");
}

#[test]
fn common_dotfile_layouts_are_understood() {
    for (n, config) in [".config", "config", "", "dots/.config", "dot_config"]
        .into_iter()
        .enumerate()
    {
        let home = Home::new(&format!("dots-{n}"));
        dots(&home, config);
        home.write("d/LICENSE", "MIT");
        let package = home
            .open(home.0.join("d").to_str().unwrap(), Options::default())
            .unwrap();
        let text = read(package.dir.join("donburi.toml"));
        for wanted in [
            "id = \"local/d\"",
            "compositor = \"hyprland\"",
            "[components.waybar]\nstart = \"compositor\"",
            "[components.kitty]\nenabled = false",
            "{config}/scripts",
        ] {
            assert!(
                text.contains(wanted),
                "{config}: wanted {wanted} in\n{text}"
            );
        }
        assert!(!text.contains("unrelated"));
        assert_eq!(
            read(package.dir.join("files/hypr/look.conf")),
            "env = X,@DONBURI_CONFIG@/hypr\nenv = Y,@DONBURI_HOME@/pics\n"
        );
        assert!(
            package
                .notes
                .iter()
                .any(|n| n.contains("~/Pictures/wall.png")),
            "{:?}",
            package.notes
        );
        assert!(package.dir.join("LICENSE").exists());
        let (_, review) = source::review(&package.dir).unwrap();
        assert_eq!(review.autostart.len(), 1, "{:?}", review.autostart);
        assert_eq!(review.scripts, ["files/scripts/go.sh"]);
        home.store().import(&package.dir).unwrap();
    }
}

#[test]
fn stow_keeps_each_program_apart() {
    let home = Home::new("stow");
    home.write("d/sway/.config/sway/config", "exec waybar\n");
    home.write("d/waybar/.config/waybar/config.jsonc", "{}");
    let package = home
        .open(home.0.join("d").to_str().unwrap(), Options::default())
        .unwrap();
    assert!(package.dir.join("files/waybar/config.jsonc").exists());
}

#[test]
fn chezmoi_names_and_templates_are_handled() {
    let home = Home::new("chezmoi");
    home.write("d/private_dot_config/sway/config", "exec waybar\n");
    home.write("d/dot_config/sway/config", "exec waybar\n");
    home.write("d/dot_config/sway/executable_x.sh", "#!/bin/sh\n");
    home.write("d/dot_config/sway/y.tmpl", "{{ .email }}");
    let package = home
        .open(home.0.join("d").to_str().unwrap(), Options::default())
        .unwrap();
    let mode = fs::metadata(package.dir.join("files/sway/x.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert!(mode & 0o100 != 0);
    assert!(!package.dir.join("files/sway/y.tmpl").exists());
    assert!(package.notes.iter().any(|n| n.contains("chezmoi template")));

    let home = Home::new("chezmoi-bad");
    home.write("d/dot_config/sway/config", "");
    home.write("d/dot_config/dot_./dot_./dot_./escaped", "x");
    assert!(
        home.open(home.0.join("d").to_str().unwrap(), Options::default())
            .is_err()
    );
    home.no_leftovers();
}

#[test]
fn strangers_links_to_private_files_are_not_followed() {
    let home = Home::new("links");
    let secret = home.write(".ssh/id", "PRIVATE");
    home.write("d/.config/sway/config", "exec waybar\n");
    symlink(&secret, home.0.join("d/.config/sway/key")).unwrap();
    symlink(home.0.join(".ssh"), home.0.join("d/.config/sway/dir")).unwrap();
    let package = home
        .open(home.0.join("d").to_str().unwrap(), Options::default())
        .unwrap();
    assert!(!archive_text(&package.dir).contains("PRIVATE"));

    fs::remove_dir_all(home.0.join("d/.config/sway")).unwrap();
    fs::write(home.0.join(".ssh/config"), "PRIVATE").unwrap();
    symlink(home.0.join(".ssh"), home.0.join("d/.config/sway")).unwrap();
    assert!(
        home.open(home.0.join("d").to_str().unwrap(), Options::default())
            .is_err()
    );
}

#[test]
fn several_compositors_need_a_choice() {
    let home = Home::new("several");
    dots(&home, ".config");
    home.write("d/.config/niri/config.kdl", "");
    let from = home.0.join("d").to_str().unwrap().to_owned();
    let error = home
        .open(&from, Options::default())
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("hyprland, niri") && error.contains("--compositor"),
        "{error}"
    );
    let options = Options {
        compositor: Some("niri".into()),
        ..Options::default()
    };
    assert!(
        read(home.open(&from, options).unwrap().dir.join("donburi.toml"))
            .contains("compositor = \"niri\"")
    );
}

#[test]
fn git_repositories_are_fetched_without_running_anything() {
    let home = Home::new("git");
    dots(&home, ".config");
    let dir = home.0.join("d");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "x"]);
    git(&["branch", "other"]);
    let url = format!("file://{}#other", dir.display());
    let package = home.open(&url, Options::default()).unwrap();
    assert!(read(package.dir.join("donburi.toml")).contains("id = \"share-git/d\""));
    drop(package);
    assert!(
        home.open(
            &format!("file://{}#none", dir.display()),
            Options::default()
        )
        .is_err()
    );
    assert!(
        home.open("ftp://example.com/x", Options::default())
            .is_err()
    );
    home.no_leftovers();
}

#[test]
fn the_desktop_in_use_is_captured_without_changing_it() {
    let home = Home::new("capture");
    dots(&home, "../.config");
    let shared = home.write("dotfiles/mako/config", "default-timeout=1\n");
    symlink(shared.parent().unwrap(), home.0.join(".config/mako")).unwrap();
    home.write(".config/gh/hosts.yml", "oauth_token: x");
    home.write(".config/hypr/more.conf", &format!("# ~/.config/gh/hosts.yml\nexec-once = cat ~/.config/gh/hosts.yml\nexec-once = {}/.config/scripts/go.sh\nexec-once = mako\n", home.0.display()));
    let before = tree(&home.0.join(".config"));
    let options = Options {
        id: Some("local/mine".into()),
        compositor: Some("hyprland".into()),
        origin: None,
    };
    let made = convert::capture(&home.paths(), &options).unwrap();
    let env = home.store().import(made.folder.path()).unwrap();
    let live = env.dir.join("live/config");
    assert_eq!(
        read(live.join("mako/config")),
        "default-timeout=1\n",
        "links are followed"
    );
    assert!(!live.join("gh").exists(), "logins are never taken");
    assert!(live.join("scripts/go.sh").exists());
    drop(made);
    home.no_leftovers();
    assert_eq!(tree(&home.0.join(".config")), before);
}

fn tree(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let m = e.path().symlink_metadata().unwrap();
        out.push((e.path(), m.len()));
        if m.is_dir() {
            out.extend(tree(&e.path()));
        }
    }
    out.sort();
    out
}

#[test]
fn a_damaged_file_is_refused() {
    let home = Home::new("damaged");
    let env = small(&home);
    let file = home.0.join("x.rice");
    export::draft(&home.store(), &env, nobody(), false)
        .unwrap()
        .write(&file)
        .unwrap();
    let mut data = fs::read(&file).unwrap();
    data.truncate(data.len() / 2);
    fs::write(&file, data).unwrap();
    assert!(
        home.open(file.to_str().unwrap(), Options::default())
            .is_err()
    );
    home.no_leftovers();
    assert!(archive::unpack(&home.0.join("none"), &home.0.join("y")).is_err());
}

#[test]
fn starting_a_program_twice_is_noticed() {
    let home = Home::new("twice");
    home.write("p/donburi.toml", SMALL);
    home.write(
        "p/files/sway/config",
        "# exec mako\nexec mako\nexec mako-other\n",
    );
    home.write("p/files/mako/config", "");
    let (_, review) = source::review(&home.0.join("p")).unwrap();
    assert_eq!(review.warnings.len(), 1, "{:?}", review.warnings);
    assert!(
        review.warnings[0].contains("files/sway/config:2") && review.warnings[0].contains("mako")
    );
}

#[test]
fn tools_that_share_a_folder_and_lone_files_are_converted() {
    let home = Home::new("shared");
    home.write(
        "d/.config/hypr/hyprland.lua",
        "hl.exec_cmd(\"hypridle\")\nhl.bind(\"L\", hl.dsp.exec_cmd(\"hyprlock\"))\n",
    );
    home.write("d/.config/hypr/hypridle.conf", "");
    home.write("d/.config/hypr/hyprlock.conf", "");
    home.write("d/.config/starship.toml", "");
    home.write("d/other/starship.toml", "");
    home.write("d/.config/secret/file", "x");
    let from = home.0.join("d").to_str().unwrap().to_owned();
    let package = home.open(&from, Options::default()).unwrap();
    let text = read(package.dir.join("donburi.toml"));
    assert_eq!(text.matches("{config}/hypr\"").count(), 1, "{text}");
    assert!(
        text.contains("[components.hypridle]\nstart = \"compositor\"")
            && text.contains("[components.hyprlock]\n")
    );
    assert!(
        text.contains("target = \"{config}/starship.toml\""),
        "{text}"
    );
    assert!(!package.dir.join("files/secret").exists());

    // The same without Hyprland: the folder is shared by two components.
    home.write(
        "e/.config/niri/config.kdl",
        "spawn-at-startup \"hypridle\"\nbinds { Mod+L { spawn \"hyprlock\"; } }\n",
    );
    home.write("e/.config/hypr/hypridle.conf", "");
    home.write("e/.config/hypr/hyprlock.conf", "");
    let from = home.0.join("e").to_str().unwrap().to_owned();
    let text = read(
        home.open(&from, Options::default())
            .unwrap()
            .dir
            .join("donburi.toml"),
    );
    assert_eq!(text.matches("{config}/hypr\"").count(), 1, "{text}");
}

#[test]
fn two_started_programs_with_one_job_are_converted() {
    let home = Home::new("same-job");
    home.write(
        "d/.config/hypr/hyprland.conf",
        "exec-once = awww-daemon\nexec-once = hyprpaper\nexec-once = ~/.config/hypr/go.sh\n",
    );
    home.write(
        "d/.config/hypr/go.sh",
        "# never start dunst here\nwaybar &\n",
    );
    let from = home.0.join("d").to_str().unwrap().to_owned();
    let package = home.open(&from, Options::default()).unwrap();
    let text = read(package.dir.join("donburi.toml"));
    let wallpapers = ["awww", "hyprpaper"].map(|n| text.contains(&format!("[components.{n}]")));
    assert_eq!(wallpapers.iter().filter(|w| **w).count(), 1, "{text}");
    assert!(text.contains("[components.waybar]") && !text.contains("[components.dunst]"));
    assert!(
        package
            .notes
            .iter()
            .any(|n| n.contains("also does wallpaper")),
        "{:?}",
        package.notes
    );
}
