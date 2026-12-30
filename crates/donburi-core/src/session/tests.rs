use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

static COUNT: AtomicUsize = AtomicUsize::new(0);

struct Home(PathBuf, Store);

impl Home {
    /// Imports a niri package with these `donburi.toml` lines and extra files.
    fn new(rest: &str, files: &[(&str, &str)]) -> (Self, Env) {
        let name = format!(
            "donburi-session-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        let manifest = format!(
            "format = 1\n[package]\nid = \"t/t\"\nname = \"T\"\nversion = \"1.0.0\"\nsummary = \"T.\"\nauthors = [\"t\"]\n[environment]\ncompositor = \"niri\"\nfiles = [{{ source = \"niri\", target = \"{{config}}/niri\" }}]\n{rest}"
        );
        for (path, text) in [("donburi.toml", manifest.as_str()), ("niri/config.kdl", "")]
            .iter()
            .chain(files)
        {
            let path = dir.join("package").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let home = Home(dir.clone(), Store::new(Paths::under(&dir)));
        let env = home.1.import(&dir.join("package")).unwrap();
        (home, env)
    }

    fn linked(&self, env: &Env) -> Vec<String> {
        let config = self.1.paths.config.clone();
        let links = links(env, &self.1.paths).unwrap();
        links
            .iter()
            .map(|l| {
                l.target
                    .strip_prefix(&config)
                    .unwrap()
                    .display()
                    .to_string()
            })
            .collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const PARTS: &str = r#"
[components.waybar]
files = [{ source = "waybar", target = "{config}/waybar" }]
[components.kitty]
files = [{ source = "kitty", target = "{config}/kitty" }]
[components.fuzzel]
files = [{ source = "fuzzel", target = "{config}/fuzzel" }]
"#;
const FILES: [(&str, &str); 4] = [
    ("waybar/config.jsonc", "{}"),
    ("waybar/style.css", ""),
    ("kitty/kitty.conf", ""),
    ("fuzzel/fuzzel.ini", ""),
];

#[test]
fn only_what_cannot_be_pointed_elsewhere_is_linked() {
    let (home, env) = Home::new(PARTS, &FILES);
    // fuzzel is opened by a keybind and has no variable for its config.
    assert_eq!(home.linked(&env), ["fuzzel"]);
    let p = placement(&env, &home.1.paths).unwrap();
    let live = env.live("{config}");
    assert_eq!(
        p.variables["KITTY_CONFIG_DIRECTORY"],
        live.join("kitty").to_string_lossy()
    );
    assert_eq!(
        p.commands.keys().collect::<Vec<_>>(),
        ["waybar"],
        "the others are on demand"
    );
    let bar = |f: &str| live.join("waybar").join(f).to_string_lossy().into_owned();
    assert_eq!(
        p.commands["waybar"],
        [
            "waybar",
            "--config",
            &bar("config.jsonc"),
            "--style",
            &bar("style.css")
        ]
    );
}

#[test]
fn files_mentioned_by_their_usual_path_are_linked() {
    for text in [
        "cat ~/.config/waybar/x",
        "$XDG_CONFIG_HOME/waybar",
        "${XDG_CONFIG_HOME}/waybar/x",
    ] {
        let mut files = FILES.to_vec();
        files.push(("niri/script.sh", text));
        let (home, env) = Home::new(PARTS, &files);
        assert_eq!(home.linked(&env), ["fuzzel", "waybar"], "{text}");
    }
    let mut files = FILES.to_vec();
    files.push(("niri/script.sh", "~/.config/waybar-other ~/.config/kitty2"));
    let (home, env) = Home::new(PARTS, &files);
    assert_eq!(
        home.linked(&env),
        ["fuzzel"],
        "longer names are something else"
    );
}

#[test]
fn authors_can_decide_what_is_linked() {
    let parts = PARTS
        .replace(
            "target = \"{config}/waybar\"",
            "target = \"{config}/waybar\", link = true",
        )
        .replace(
            "target = \"{config}/fuzzel\"",
            "target = \"{config}/fuzzel\", link = false",
        );
    let (home, env) = Home::new(&parts, &FILES);
    assert_eq!(home.linked(&env), ["waybar"]);
}

#[test]
fn a_command_of_the_authors_own_needs_its_config_linked() {
    let parts = PARTS.replace(
        "[components.waybar]",
        "[components.waybar]\ncommand = [\"waybar\", \"-b\", \"x\"]",
    );
    let (home, env) = Home::new(&parts, &FILES);
    assert_eq!(home.linked(&env), ["fuzzel", "waybar"]);
    assert_eq!(
        placement(&env, &home.1.paths).unwrap().commands["waybar"],
        ["waybar", "-b", "x"]
    );
}

#[test]
fn quickshell_is_started_by_path() {
    let (home, env) = Home::new(
        "[components.quickshell]\nconfig = \"s\"\nprovides = [\"bar\"]\nfiles = [{ source = \"qs\", target = \"{config}/quickshell/s\" }]\n",
        &[("qs/shell.qml", "")],
    );
    let folder = env
        .live("{config}/quickshell/s")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        placement(&env, &home.1.paths).unwrap().commands["quickshell"],
        ["qs", "-p", &folder]
    );
    assert!(home.linked(&env).is_empty());
}

#[test]
fn login_entries_are_one_line_per_key() {
    let (home, env) = Home::new("", &[]);
    let mut env = env;
    env.manifest.package.name = "Evil\nExec=rm".into();
    let entry = login_entry(&home.1.paths, Some(&env), Path::new("/usr/bin/donburi")).unwrap();
    let text = fs::read_to_string(entry.file).unwrap();
    assert_eq!(
        text.lines()
            .filter(|l| l.starts_with("Exec="))
            .collect::<Vec<_>>(),
        ["Exec=/usr/bin/donburi session t/t"]
    );
}

#[test]
fn a_shared_folder_is_linked_for_the_program_that_needs_it() {
    let rest = "[components.hyprlock]\n[components.hypridle]\n[[files]]\nsource = \"hypr\"\ntarget = \"{config}/hypr\"\nlink = false\n";
    let files = [("hypr/hyprlock.conf", ""), ("hypr/hypridle.conf", "")];
    let (home, env) = Home::new(&rest.replace("link = false\n", ""), &files);
    assert_eq!(home.linked(&env), ["hypr"]);
    let p = placement(&env, &home.1.paths).unwrap();
    assert!(p.commands["hypridle"][2].ends_with("live/config/hypr/hypridle.conf"));
    // Inside the compositor's own folder, which is otherwise not linked.
    let (home, env) = Home::new(
        "[components.starship]\n[components.swaylock]\n",
        &[("niri/x", "")],
    );
    assert!(home.linked(&env).is_empty());
}

#[test]
fn commands_can_name_files_from_the_package() {
    let rest = "[components.swaybg]\nstart = \"session\"\ncommand = [\"swaybg\", \"-i\", \"{data}/backgrounds/a.jpg\", \"--x={config}/none\"]\n[[files]]\nsource = \"walls\"\ntarget = \"{data}/backgrounds\"\nlink = false\n";
    let (home, env) = Home::new(rest, &[("walls/a.jpg", "")]);
    let command = &placement(&env, &home.1.paths).unwrap().commands["swaybg"];
    assert_eq!(
        command[2],
        env.live("{data}/backgrounds/a.jpg").to_string_lossy()
    );
    assert_eq!(command[3], format!("--x={}/.config/none", home.0.display()));
}
