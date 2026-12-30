use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x04tEXtHome\0\0\0\0\0\0\0\0IEND\0\0\0\0";

struct Home(PathBuf, Store);

impl Home {
    fn new() -> (Self, Env) {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("donburi-det-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let home = Home(dir.clone(), Store::new(Paths::under(&dir)));
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quiet-forest");
        let env = home.1.import(&example).unwrap();
        (home, env)
    }

    fn text(&self, env: &Env) -> String {
        fs::read_to_string(env.dir.join("package/donburi.toml")).unwrap()
    }

    fn picture(&self, data: &[u8]) -> PathBuf {
        let path = self.0.join("shot");
        fs::write(&path, data).unwrap();
        path
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn details_are_changed_and_comments_are_kept() {
    let (home, env) = Home::new();
    let before = home.text(&env);
    let same = save(&home.1, &env, &Details::of(&env), &[]).unwrap();
    assert_eq!(home.text(&same), before, "nothing was changed");

    let to = Details {
        name: "Loud  \"Forest\"\n".into(),
        license: String::new(),
        tags: split("bright, , green"),
        homepage: "https://example.com".into(),
        ..Details::of(&env)
    };
    let env = save(&home.1, &env, &to, &[]).unwrap();
    let p = &env.manifest.package;
    assert_eq!(p.name, "Loud \"Forest\"");
    assert_eq!((p.license.as_deref(), p.tags.len()), (None, 2));
    let text = home.text(&env);
    assert!(text.contains("# permanent: updates are matched by it"));
    assert!(text.contains("compositor = \"niri\"") && text.contains("[components.waybar]"));
}

#[test]
fn mistakes_are_refused_and_change_nothing() {
    let (home, env) = Home::new();
    let before = home.text(&env);
    let good = Details::of(&env);
    for bad in [
        Details {
            version: "one".into(),
            ..good.clone()
        },
        Details {
            name: " ".into(),
            ..good.clone()
        },
        Details {
            tags: vec!["Not A Tag".into()],
            ..good
        },
    ] {
        assert!(save(&home.1, &env, &bad, &[]).is_err());
        assert_eq!(home.text(&env), before);
    }
}

#[test]
fn pictures_are_added_described_and_removed() {
    let (home, env) = Home::new();
    assert_eq!(missing(&env), ["A picture"]);
    let shot = home.picture(PNG);
    let env = add_picture(&home.1, &env, &shot, "").unwrap();
    let env = add_picture(&home.1, &env, &shot, "A bar").unwrap();
    let names = |e: &Env| -> Vec<String> {
        let all = &e.manifest.package.previews;
        all.iter()
            .map(|p| format!("{}={}", p.file, p.alt))
            .collect()
    };
    assert_eq!(
        names(&env),
        [
            "previews/1.png=The Quiet Forest desktop",
            "previews/2.png=A bar"
        ]
    );
    assert!(missing(&env).is_empty(), "{:?}", missing(&env));
    let saved = fs::read(env.dir.join("package/previews/1.png")).unwrap();
    assert!(
        !saved.windows(4).any(|w| w == b"Home"),
        "hidden text stays out"
    );

    let alts = [("previews/1.png".to_owned(), "Trees".to_owned())];
    let env = save(&home.1, &env, &Details::of(&env), &alts).unwrap();
    let env = remove_picture(&home.1, &env, "previews/2.png").unwrap();
    assert_eq!(names(&env), ["previews/1.png=Trees"]);
    assert!(!env.dir.join("package/previews/2.png").exists());
    assert!(remove_picture(&home.1, &env, "../../settings.toml").is_err());
    let env = remove_picture(&home.1, &env, "previews/1.png").unwrap();
    assert!(!home.text(&env).contains("previews"));
}

#[test]
fn files_that_are_not_pictures_are_refused() {
    let (home, env) = Home::new();
    let before = home.text(&env);
    let file = home.picture(b"#!/bin/sh\n");
    assert!(add_picture(&home.1, &env, &file, "x").is_err());
    assert!(add_picture(&home.1, &env, Path::new("/nowhere"), "x").is_err());
    assert_eq!(home.text(&env), before);
}

#[test]
fn the_launcher_entry_can_be_added_and_removed() {
    let (home, _) = Home::new();
    let paths = &home.1.paths;
    let file = add_launcher(paths, Path::new("/opt/my $apps/100%/donburi-gui")).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("\nExec=\"/opt/my \\\\$apps/100%%/donburi-gui\"\n"),
        "{text}"
    );
    assert!(launcher_files(paths).iter().all(|f| f.is_file()));
    assert!(remove_launcher(paths).unwrap() && !remove_launcher(paths).unwrap());
}
