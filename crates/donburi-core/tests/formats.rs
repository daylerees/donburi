use std::{
    fs,
    path::{Path, PathBuf},
};

use donburi_core::{
    adapter,
    check::{self, Severity},
    docs,
};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A package in a temporary folder, removed when dropped.
struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str, manifest: &str, files: &[(&str, &str)]) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        for (path, text) in files.iter().chain(&[("donburi.toml", manifest)]) {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Fixture(dir)
    }

    fn problems(&self) -> Vec<String> {
        check::check(&self.0, false)
            .problems
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[track_caller]
    fn finds(&self, wanted: &str) {
        let found = self.problems();
        assert!(
            found.iter().any(|p| p.contains(wanted)),
            "wanted `{wanted}` in {found:#?}"
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const BASE: &str = r#"
format = 1
[package]
id = "a/b"
name = "B"
version = "0.1.0"
summary = "Test."
authors = ["a"]
[environment]
compositor = "sway"
files = [{ source = "files/sway", target = "{config}/sway" }]
"#;
const SWAY: (&str, &str) = ("files/sway/config", "gaps inner 5\n");

fn with(extra: &str) -> String {
    format!("{BASE}{extra}")
}

#[test]
fn smallest_package_is_clean() {
    assert_eq!(
        Fixture::new("clean", BASE, &[SWAY]).problems(),
        Vec::<String>::new()
    );
}

#[test]
fn example_is_clean() {
    let report = check::check(&root().join("examples/quiet-forest"), false);
    assert!(report.problems.is_empty(), "{:#?}", report.problems);
}

#[test]
fn publishing_needs_a_preview() {
    let report = check::check(&root().join("examples/quiet-forest"), true);
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.at == "package.previews" && p.severity == Severity::Error)
    );
}

#[test]
fn shipped_adapters_are_valid_and_named_after_their_files() {
    let all = adapter::built_in();
    assert_eq!(
        all.len(),
        fs::read_dir(root().join("adapters")).unwrap().count()
    );
    for (id, a) in &all {
        assert_eq!(check::check_adapter(a), Vec::<String>::new(), "{id}");
        assert!(
            adapter::built_in_source(id).is_some(),
            "{id} is not in a file of that name"
        );
    }
}

#[test]
fn misspelled_keys_are_errors() {
    Fixture::new(
        "typo",
        &with("[components.waybar]\nenable = true\n"),
        &[SWAY],
    )
    .finds("unknown field `enable`");
}

#[test]
fn two_notification_daemons_clash_unless_one_is_off() {
    let shell = |on: bool| {
        with(&format!(
            "[components.mako]\nenabled = {on}\n[components.quickshell]\nconfig = \"x\"\nprovides = [\"bar\", \"notifications\"]\n"
        ))
    };
    Fixture::new("clash", &shell(true), &[SWAY]).finds("all provide `notifications`");
    assert!(
        Fixture::new("no-clash", &shell(false), &[SWAY])
            .problems()
            .is_empty()
    );
}

#[test]
fn unknown_programs_need_an_adapter() {
    let manifest = with("[components.mybar]\n");
    Fixture::new("unknown", &manifest, &[SWAY]).finds("no adapter called `mybar`");
    // The one in the guide, so this also proves that example works.
    let own = docs::GUIDE
        .rsplit("```toml\n")
        .next()
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let f = Fixture::new(
        "own-adapter",
        &manifest,
        &[SWAY, ("adapters/mybar.toml", own)],
    );
    assert_eq!(f.problems(), Vec::<String>::new());
}

#[test]
fn quickshell_must_say_which_config_and_what_it_does() {
    let f = Fixture::new("qs", &with("[components.quickshell]\n"), &[SWAY]);
    f.finds("components.quickshell.config: is needed");
    f.finds("components.quickshell.provides: is empty");
}

#[test]
fn files_stay_inside_the_package_and_away_from_private_folders() {
    let map = |s: &str, t: &str| {
        with(&format!(
            "[[components.mako.files]]\nsource = \"{s}\"\ntarget = \"{t}\"\n"
        ))
    };
    for (n, (source, target, wanted)) in [
        ("../secret", "{config}/mako", "inside the package"),
        ("/etc/passwd", "{config}/mako", "inside the package"),
        ("files/none", "{config}/mako", "does not exist"),
        ("files/sway", "{config}/../.ssh", "without empty parts"),
        ("files/sway", "/etc/mako", "must start with"),
        ("files/sway", "{home}/.ssh/config", "must not be replaced"),
        ("files/sway", "{home}/.config", "must not be replaced"),
        ("files/sway", "{config}/{name}", "braces only at the start"),
        ("files/sway", "{config}/sway/config", "overlaps"),
        ("files/sway", "{home}/.config/sway", "overlaps"),
    ]
    .into_iter()
    .enumerate()
    {
        Fixture::new(&format!("path-{n}"), &map(source, target), &[SWAY]).finds(wanted);
    }
}

#[test]
fn links_out_of_the_package_are_errors() {
    let f = Fixture::new("link", BASE, &[SWAY]);
    std::os::unix::fs::symlink("/etc/passwd", f.0.join("files/sway/extra")).unwrap();
    f.finds("files/sway/extra: is a link that leads outside");
}

#[test]
fn placeholders_and_home_paths_are_checked() {
    let f = Fixture::new(
        "scan",
        BASE,
        &[(
            "files/sway/config",
            "include @DONBURI_LOCAL@/m\nset $x @DONBURI_HOEM@\nexec /home/sam/x\n",
        )],
    );
    f.finds("config:1: uses `@DONBURI_LOCAL@`, but the file map for `files/sway` lacks template");
    f.finds("config:1: uses a local file that no [local] table describes");
    f.finds("config:2: `@DONBURI_HOEM@` is not a placeholder");
    f.finds("config:3: contains `/home/sam`");
}

#[test]
fn compositor_config_and_kind_are_checked() {
    Fixture::new(
        "no-config",
        &BASE.replace("{config}/sway", "{config}/other"),
        &[SWAY],
    )
    .finds("nothing is mapped to Sway's config");
    Fixture::new(
        "not-comp",
        &BASE.replace("\"sway\"\n", "\"waybar\"\n"),
        &[SWAY],
    )
    .finds("is not a compositor");
    Fixture::new("comp-comp", &with("[components.niri]\n"), &[SWAY])
        .finds("name it in environment.compositor");
}

#[test]
fn toml_in_the_guide_is_real() {
    let first = docs::GUIDE
        .split("```toml\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let f = Fixture::new("guide", first, &[SWAY]);
    assert_eq!(f.problems(), Vec::<String>::new());
}

/// Every key, table and value an author can write must be explained.
#[test]
fn everything_is_documented() {
    fn walk(at: &str, v: &Value, missing: &mut Vec<String>) {
        if let Some(properties) = v["properties"].as_object() {
            for (key, p) in properties {
                if p["description"]
                    .as_str()
                    .is_none_or(|d| d.trim().is_empty())
                {
                    missing.push(format!("{at}.{key}"));
                }
            }
        }
        for value in v["oneOf"].as_array().into_iter().flatten() {
            if value["description"].as_str().is_none_or(str::is_empty) {
                missing.push(format!("{at} = {}", value["const"]));
            }
        }
        if v["enum"].is_array() {
            missing.push(format!(
                "{at} has values without descriptions: {}",
                v["enum"]
            ));
        }
        if v["description"].as_str().is_none_or(str::is_empty) {
            missing.push(at.to_owned());
        }
        for (name, def) in v["$defs"].as_object().into_iter().flatten() {
            walk(name, def, missing);
        }
    }
    let mut missing = Vec::new();
    walk(
        "donburi.toml",
        docs::manifest_schema().as_value(),
        &mut missing,
    );
    walk("adapter", docs::adapter_schema().as_value(), &mut missing);
    assert!(missing.is_empty(), "undocumented: {missing:#?}");
}

#[test]
fn generated_docs_are_current() {
    for (path, wanted) in [
        ("docs/reference/manifest.md", docs::manifest_reference()),
        ("docs/reference/adapter.md", docs::adapter_reference()),
        (
            "schema/donburi.schema.json",
            docs::to_json(&docs::manifest_schema()),
        ),
        (
            "schema/adapter.schema.json",
            docs::to_json(&docs::adapter_schema()),
        ),
        ("docs/reference/pantry.md", docs::pantry_reference()),
        (
            "schema/pantry.schema.json",
            docs::to_json(&docs::entry_schema()),
        ),
    ] {
        let file = root().join(path);
        if std::env::var_os("UPDATE_DOCS").is_some() {
            fs::write(&file, &wanted).unwrap();
        }
        let found = fs::read_to_string(&file).unwrap_or_default();
        assert!(
            found == wanted,
            "{path} is out of date; run `UPDATE_DOCS=1 cargo test`"
        );
    }
}

#[test]
fn programs_for_another_display_system_are_errors() {
    Fixture::new("display", &with("[components.polybar]\n"), &[SWAY])
        .finds("Polybar only works on X11, and sway is for Wayland");
}

#[test]
fn every_line_of_a_startup_script_is_shown() {
    let manifest = BASE
        .replace("files/sway", "files/labwc")
        .replace("{config}/sway", "{config}/labwc")
        .replace("\"sway\"", "\"labwc\"");
    let script = "# hello\n\nwaybar &\n";
    let files = [
        ("files/labwc/rc.xml", "<labwc_config />"),
        ("files/labwc/autostart", script),
    ];
    let p = Fixture::new("script", &manifest, &files);
    let manifest = check::check(&p.0, false).manifest.unwrap();
    let found = check::autostart(&manifest, &p.0, &donburi_core::adapter::built_in());
    let lines: Vec<_> = found.iter().map(|l| (l.line, l.text.as_str())).collect();
    assert_eq!(lines, [(3, "waybar &")]);
}
