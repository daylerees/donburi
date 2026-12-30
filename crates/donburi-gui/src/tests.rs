//! Presses the real buttons, against a throwaway home folder.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use donburi_core::{store::Paths, switch::Desktop};
use iced::Size;
use iced_test::Simulator;

use crate::{
    app::{App, Before, Browse, Effect, Field, Go, Kind, Message, Page, Picture, Tab},
    jobs::{Done, Job, Shelf},
};

struct Gui {
    home: PathBuf,
    app: App,
    copied: Vec<String>,
    browsed: Vec<Browse>,
}

impl Gui {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("donburi-gui-{}-{n}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let mut gui = Gui {
            app: App::new(Paths::under(&home)),
            home,
            copied: Vec::new(),
            browsed: Vec::new(),
        };
        gui.run(vec![Effect::Run(
            Box::new(Job::Load),
            crate::app::Kind::Quiet,
        )]);
        gui
    }

    fn with_example() -> Self {
        let mut gui = Gui::new();
        gui.click("Import");
        gui.send(Message::Field(example()));
        gui.click("Look inside");
        gui.click("Add it");
        gui.click("Close");
        gui
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Run(job, _) if matches!(*job, Job::Open(_)) => {}
                Effect::Run(job, kind) => {
                    let result = job.run(&self.app.paths);
                    self.send(Message::Done(Box::new(result), kind));
                }
                Effect::Browse(what) => self.browsed.push(what),
                Effect::Upload(key, handle) => self.send(Message::Uploaded(key, handle, None)),
                Effect::Copy(text) => self.copied.push(text),
            }
        }
    }

    fn send(&mut self, message: Message) {
        let effects = self.app.step(message);
        self.run(effects);
    }

    fn sees(&self, words: &str) -> bool {
        self.window().find(words).is_ok()
    }

    /// Tall enough that nothing has to be scrolled to.
    fn window(&self) -> Simulator<'_, Message> {
        Simulator::with_size(
            iced::Settings::default(),
            Size::new(1040.0, 6000.0),
            self.app.view(),
        )
    }

    fn click(&mut self, words: &str) {
        let mut window = self.window();
        window
            .click(words)
            .unwrap_or_else(|_| panic!("there is no `{words}` to press"));
        let messages: Vec<_> = window.into_messages().collect();
        for message in messages {
            self.send(message);
        }
    }

    /// Draws the window, which asks for the pictures that are in view.
    fn look(&mut self, height: f32) {
        let mut window = Simulator::with_size(
            iced::Settings::default(),
            Size::new(1160.0, height),
            self.app.view(),
        );
        let now = iced::Event::Window(iced::window::Event::RedrawRequested(
            std::time::Instant::now(),
        ));
        let _ = window.simulate([now]);
        let messages: Vec<_> = window.into_messages().collect();
        for message in messages {
            self.send(message);
        }
    }

    fn ready(&self) -> usize {
        let all = self.app.pictures.values();
        all.filter(|p| matches!(p, Picture::Ready(..))).count()
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

impl Drop for Gui {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn example() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/quiet-forest")
        .display()
        .to_string()
}

#[test]
fn an_import_is_shown_before_it_is_added() {
    let mut gui = Gui::new();
    assert!(gui.sees("No environments yet"));
    gui.click("Import");
    gui.click("Look inside");
    assert!(matches!(gui.app.page, Page::Import), "nothing was typed");
    gui.send(Message::Field(example()));
    gui.click("Look inside");
    assert!(gui.sees("Quiet Forest") && gui.app.items.is_empty());
    gui.click("Add it");
    assert_eq!(gui.app.items.len(), 1);
    assert!(gui.sees("Add to login screen") && gui.sees("Waybar"));
}

#[test]
fn a_bad_address_is_explained_and_can_be_corrected() {
    let mut gui = Gui::new();
    gui.click("Import");
    gui.send(Message::Field("/nowhere/at/all".into()));
    gui.click("Look inside");
    assert!(gui.app.notice.as_ref().is_some_and(|n| n.bad));
    assert!(gui.app.busy.is_none() && matches!(gui.app.page, Page::Import));
    assert_eq!(gui.app.field, "/nowhere/at/all");
}

#[test]
fn several_compositors_are_offered_as_buttons() {
    let mut gui = Gui::new();
    gui.write("dots/.config/sway/config", "gaps inner 5\n");
    gui.write("dots/.config/niri/config.kdl", "// x\n");
    gui.click("Import");
    gui.send(Message::Field("~/dots".into()));
    gui.click("Look inside");
    assert!(gui.sees("Which desktop do you want?") && gui.app.notice.is_none());
    gui.click("sway");
    gui.click("Add it");
    assert_eq!(gui.app.items[0].env.manifest.environment.compositor, "sway");
}

#[test]
fn parts_can_be_turned_off() {
    let mut gui = Gui::with_example();
    let on = |gui: &Gui| gui.app.items[0].env.is_enabled("waybar");
    assert!(on(&gui));
    gui.send(Message::Toggle("waybar".into(), false));
    assert!(!on(&gui) && gui.app.busy.is_none());
}

#[test]
fn using_an_environment_and_going_back_keeps_the_users_files() {
    let mut gui = Gui::with_example();
    gui.write(".config/waybar/style.css", "mine");
    let file = gui.home.join(".config/waybar/style.css");
    gui.click("Use on this desktop");
    assert!(gui.sees("Set aside, and returned when you go back"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "mine", "only asked");
    gui.click("Use it");
    assert_ne!(fs::read_to_string(&file).unwrap(), "mine");
    assert!(gui.sees("In use"));
    // It cannot be removed while it is in use.
    gui.click("Remove");
    assert!(matches!(gui.app.page, Page::Home));
    gui.click("Use my own files");
    assert!(gui.sees("Returned to how it was"));
    gui.send(Message::Submit);
    assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
    assert_eq!(gui.app.status.as_ref().unwrap().current, Desktop::Original);
}

#[test]
fn programs_can_be_kept_off_the_normal_desktop() {
    let mut gui = Gui::new();
    gui.write(
        ".local/share/dbus-1/services/mako.service",
        "[D-BUS Service]\nName=org.freedesktop.Notifications\nExec=/usr/bin/mako\nSystemdService=mako.service\n",
    );
    gui.click("Import");
    gui.send(Message::Field(example()));
    gui.click("Look inside");
    gui.click("Add it");
    let link = gui.home.join(".config/systemd/user/mako.service");
    gui.click("Programs");
    assert!(gui.sees("Your normal desktop") && link.symlink_metadata().is_err());
    gui.click("Keep them off my normal desktop");
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("/dev/null"));
    gui.click("Let them start again");
    assert!(link.symlink_metadata().is_err());
}

#[test]
fn details_and_pictures_are_edited() {
    let mut gui = Gui::with_example();
    gui.click("Edit details");
    assert!(gui.sees("Needed before it can be listed publicly"));
    gui.send(Message::Edit(Field::Name, "Loud Forest".into()));
    gui.click("GPL-3.0-or-later");
    // A picture is added at once, and leaves what was typed alone.
    let shot = gui.home.join("shot.png");
    image::RgbaImage::new(30, 20).save(&shot).unwrap();
    gui.click("Add a picture");
    assert_eq!(gui.browsed, [Browse::Picture]);
    gui.send(Message::Browsed(Some(shot)));
    assert_eq!(gui.app.form.name, "Loud Forest");
    assert_eq!(gui.app.form.alts.len(), 1);
    assert!(gui.ready() == 1);
    assert!(!gui.sees("Needed before it can be listed publicly"));
    gui.send(Message::Edit(Field::Picture(0), "Trees".into()));
    // Leaving by accident does not lose anything.
    for message in [
        Message::Escape,
        Message::Go(Go::Import),
        Message::Choose("donburi/quiet-forest".into()),
    ] {
        gui.send(message);
        assert!(matches!(gui.app.page, Page::Details));
    }
    gui.click("Save");
    let p = &gui.app.items[0].env.manifest.package;
    assert_eq!(
        (&*p.name, p.license.as_deref()),
        ("Loud Forest", Some("GPL-3.0-or-later"))
    );
    assert_eq!(p.previews[0].alt, "Trees");
    gui.click("Edit details");
    gui.send(Message::Escape);
    assert!(matches!(gui.app.page, Page::Home), "nothing was changed");
    gui.click("Edit details");
    gui.click("Remove");
    assert!(
        gui.app.form.alts.is_empty() && gui.app.items[0].env.manifest.package.previews.is_empty()
    );
}

#[test]
fn a_mistake_in_the_details_can_be_corrected() {
    let mut gui = Gui::with_example();
    gui.click("Edit details");
    gui.send(Message::Edit(Field::Version, "one".into()));
    gui.click("Save");
    assert!(gui.app.notice.as_ref().is_some_and(|n| n.bad));
    assert_eq!(gui.app.form.version, "one");
    gui.click("Cancel");
    assert_eq!(gui.app.items[0].env.manifest.package.version, "0.1.0");
}

#[test]
fn an_update_keeps_changes_and_can_be_undone() {
    let mut gui = Gui::new();
    let toml = "format = 1\n[package]\nid = \"t/t\"\nname = \"T\"\nversion = \"1.0.0\"\nsummary = \"T.\"\nauthors = [\"t\"]\n[environment]\ncompositor = \"sway\"\nfiles = [{ source = \"sway\", target = \"{config}/sway\" }]\n";
    gui.write("p/donburi.toml", toml);
    gui.write("p/sway/config", "a\n");
    gui.click("Import");
    gui.send(Message::Field("~/p".into()));
    gui.click("Look inside");
    gui.click("Add it");
    gui.click("Update");
    gui.click("Look for changes");
    assert!(gui.sees("There is nothing newer"));

    let file = gui.app.items[0].env.dir.join("live/config/sway/config");
    fs::write(&file, "mine\n").unwrap();
    gui.write("p/donburi.toml", &toml.replace("1.0.0", "1.1.0"));
    gui.write("p/sway/config", "new\n");
    for (take, text) in [(false, "mine\n"), (true, "new\n")] {
        gui.click("Update");
        gui.click("Look for changes");
        assert!(gui.sees("You both changed these") && gui.sees("Yours stays"));
        gui.send(Message::Take("config/sway/config".into(), take));
        gui.send(Message::Submit);
        assert!(gui.sees("Updated"));
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        gui.click("Update");
        gui.click("Return to it");
        assert!(gui.sees("Went back to the other version"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine\n");
    }
}

#[test]
fn removing_asks_first() {
    let mut gui = Gui::with_example();
    gui.click("Remove");
    gui.click("Cancel");
    assert_eq!(gui.app.items.len(), 1);
    gui.click("Remove");
    gui.send(Message::Submit);
    assert!(gui.app.items.is_empty() && gui.sees("No environments yet"));
}

#[test]
fn an_export_that_looks_private_needs_a_yes() {
    let mut gui = Gui::with_example();
    let live = gui.app.items[0]
        .env
        .dir
        .join("live/config/kitty/kitty.conf");
    let text = fs::read_to_string(&live).unwrap();
    fs::write(
        &live,
        text + "\n# api_key = \"sk-9f8a7b6c5d4e3f2a1b0c9d8e\"\n",
    )
    .unwrap();
    gui.click("Export");
    assert!(gui.sees("Looks private"));
    gui.click("Write the file");
    let file = PathBuf::from(&gui.app.field);
    assert!(!file.exists() && file.starts_with(&gui.home));
    gui.send(Message::Submit);
    assert!(!file.exists(), "the Enter key asks too");
    gui.send(Message::PrivateIsFine(true));
    gui.click("Write the file");
    assert!(file.exists());
}

#[test]
fn a_clean_export_is_written_once() {
    let mut gui = Gui::with_example();
    gui.click("Export");
    assert!(!gui.sees("Looks private"));
    gui.click("Choose");
    assert_eq!(gui.browsed, [Browse::Save]);
    let file = PathBuf::from(&gui.app.field);
    gui.click("Write the file");
    let first = fs::read(&file).unwrap();
    gui.click("Export");
    gui.click("Write the file");
    assert!(gui.app.notice.as_ref().is_some_and(|n| n.bad));
    assert_eq!(fs::read(&file).unwrap(), first);
}

#[test]
fn nothing_else_starts_while_something_is_being_done() {
    let mut gui = Gui::with_example();
    let first = gui.app.step(Message::Toggle("mako".into(), false));
    assert_eq!(first.len(), 1);
    for message in [
        Message::Toggle("waybar".into(), false),
        Message::Go(Go::Use),
        Message::Submit,
        Message::Back,
        Message::Recover,
    ] {
        assert!(gui.app.step(message).is_empty());
    }
    gui.run(first);
    assert!(gui.app.busy.is_none());
}

#[test]
fn pictures_are_shown_and_broken_ones_are_not() {
    let mut gui = Gui::new();
    let from = gui.home.join("p");
    let copy = |name: &str| {
        let to = from.join(name);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(Path::new(&example()).join(name), to).unwrap();
    };
    for name in [
        "README.md",
        "files/niri/config.kdl",
        "files/waybar/config.jsonc",
        "files/waybar/style.css",
        "files/mako/config",
        "files/fuzzel/fuzzel.ini",
        "files/kitty/kitty.conf",
    ] {
        copy(name);
    }
    let text = fs::read_to_string(Path::new(&example()).join("donburi.toml")).unwrap();
    let text = text.replace(
        "\n[environment]",
        "\n[[package.previews]]\nfile = \"shot.png\"\nalt = \"A green desktop\"\n\n[environment]",
    );
    for (n, good) in [true, false].into_iter().enumerate() {
        let id = format!("donburi/pic-{n}");
        gui.write("p/donburi.toml", &text.replace("donburi/quiet-forest", &id));
        if good {
            image::RgbaImage::new(3000, 2000)
                .save(from.join("shot.png"))
                .unwrap();
        } else {
            gui.write("p/shot.png", "not a picture");
        }
        gui.click("Import");
        gui.send(Message::Field(from.display().to_string()));
        gui.click("Look inside");
        gui.click("Add it");
        assert_eq!(gui.app.chosen.as_ref(), Some(&id));
        // The good one was shown before it was added, too.
        assert_eq!(gui.ready(), n + 2, "only the good one");
        gui.look(800.0);
        assert_eq!(gui.ready(), 3, "and its small one in the list");
        assert_eq!(gui.sees("See the picture"), good);
        if good {
            gui.click("See the picture");
            assert!(gui.sees("A green desktop"));
            gui.send(Message::Escape);
            assert!(!gui.sees("A green desktop"));
        }
    }
}

/// A pantry in a folder, with two rices in it. Only the first can be fetched.
fn pantry(gui: &Gui) -> String {
    let git = |dir: &Path, args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let save = |dir: &Path| {
        git(dir, &["init", "-q", "-b", "published"]);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "x"]);
        git(dir, &["rev-parse", "HEAD"])
    };
    gui.write("rice/donburi.toml", "format = 1\n[package]\nid = \"sam/moss\"\nname = \"Moss\"\nversion = \"1.0.0\"\nsummary = \"Soft.\"\nauthors = [\"sam\"]\n[environment]\ncompositor = \"sway\"\nfiles = [{ source = \"sway\", target = \"{config}/sway\" }]\n");
    gui.write("rice/sway/config", "x\n");
    let commit = save(&gui.home.join("rice"));
    let rice = |id: &str, name: &str, compositor: &str, commit: &str, version: &str| {
        format!(
            "{{\"id\": \"{id}\", \"name\": \"{name}\", \"version\": \"{version}\", \"summary\": \"Words.\", \"authors\": [\"sam\"], \"license\": \"MIT\", \"compositor\": \"{compositor}\", \"repository\": \"file://{}\", \"commit\": \"{commit}\", \"picture\": \"p.jpg\"}}",
            gui.home.join("rice").display()
        )
    };
    let list = |version: &str, commit: &str| {
        format!(
            "{{\"format\": 1, \"rices\": [{}, {}]}}",
            rice("sam/moss", "Moss", "sway", commit, version),
            rice("sam/dune", "Dune", "niri", &"0".repeat(40), "1.0.0")
        )
    };
    gui.write("pantry/catalog.json", &list("1.0.0", &commit));
    image::RgbImage::new(64, 40)
        .save(gui.home.join("pantry/p.jpg"))
        .unwrap();
    save(&gui.home.join("pantry"));
    // For later: a newer version.
    gui.write("newer.json", &list("2.0.0", &"1".repeat(40)));
    gui.home.join("pantry").display().to_string()
}

#[test]
fn a_rice_is_found_in_the_pantry_and_imported() {
    let mut gui = Gui::new();
    let address = pantry(&gui);
    gui.click("Open the pantry");
    assert!(gui.sees("Donburi has no pantry to look in. Give the git address of one."));
    gui.send(Message::Field("/nowhere".into()));
    gui.click("Look in it");
    assert!(gui.app.notice.as_ref().is_some_and(|n| n.bad));
    gui.send(Message::Field(address));
    gui.click("Look in it");
    assert!(gui.sees("Moss") && gui.sees("Dune"));
    gui.look(800.0);
    assert_eq!(gui.ready(), 2);
    gui.click("niri");
    assert!(gui.sees("Dune") && !gui.sees("Moss"));
    // Its commit does not exist. Its page stays, with the reason.
    gui.click("Look inside");
    assert!(gui.app.notice.as_ref().is_some_and(|n| n.bad) && gui.sees("Dune"));
    gui.click("Try again");
    assert!(gui.sees("Try again") && !gui.sees("Getting the files…"));
    gui.click("Cancel");
    gui.click("niri");
    gui.send(Message::Words("mos".into()));
    assert!(gui.sees("Moss") && !gui.sees("Dune"));
    gui.click("Look inside");
    gui.click("Cancel");
    assert!(matches!(gui.app.page, Page::Pantry), "back to the list");
    gui.click("Look inside");
    gui.click("Add it");
    assert_eq!(gui.app.items.len(), 1);
    gui.click("Pantry");
    gui.click("You have it");
    assert!(matches!(gui.app.page, Page::Home) && !gui.sees("Update to it"));

    // A newer version is announced.
    let newer = fs::read(gui.home.join("newer.json")).unwrap();
    fs::write(gui.home.join("pantry/catalog.json"), newer).unwrap();
    let git = |args: &[&str]| {
        let dir = gui.home.join("pantry");
        let mut git = std::process::Command::new("git");
        git.args(["-c", "user.name=t", "-c", "user.email=t@example.com"]);
        git.args(["-c", "commit.gpgsign=false"]).args(args);
        assert!(git.current_dir(dir).status().unwrap().success());
    };
    git(&["commit", "-qam", "x"]);
    // The list was fetched a moment ago, so only the button gets the new one.
    gui.click("Pantry");
    assert!(!gui.sees("Newer version available"));
    gui.click("Refresh");
    assert!(gui.sees("Newer version available"));
    gui.click("You have it");
    assert!(gui.sees("Version 2.0.0 is available") && gui.sees("Newer version available"));
    gui.click("Update to it");
    assert_eq!(gui.app.field, "main:sam/moss");
}

#[test]
fn environments_go_on_and_off_the_login_screen() {
    let mut gui = Gui::with_example();
    let entry = gui
        .home
        .join("system/wayland-sessions/donburi-donburi-quiet-forest.desktop");
    gui.click("Add to login screen");
    assert!(entry.exists() && gui.sees("Quiet Forest is on the login screen"));
    gui.click("Take off login screen");
    assert!(!entry.exists() && gui.sees("Quiet Forest is no longer on the login screen"));
    gui.click("Add to login screen");
    // Donburi has moved, or the environment has another name now.
    fs::write(&entry, "old").unwrap();
    gui.send(Message::Focused);
    gui.click("Repair login screen entry");
    assert!(fs::read_to_string(&entry).unwrap().contains("Exec="));
    gui.click("Remove");
    gui.send(Message::Submit);
    assert!(
        !entry.exists() && gui.app.items.is_empty(),
        "no dead entry is left"
    );
}

#[test]
fn a_password_is_asked_for_only_where_the_desktop_cannot() {
    let mut gui = Gui::with_example();
    let mut wrong = donburi_core::store::Error::new("That password is not right. Try again");
    wrong.password = true;
    let effects = gui.app.step(Message::Go(Go::Login));
    assert!(
        matches!(&effects[..], [Effect::Run(job, _)] if matches!(**job, Job::Login { password: None, .. }))
    );
    let answer = |gui: &mut Gui| {
        let result = Box::new(Err(wrong.clone()));
        gui.send(Message::Done(result, crate::app::Kind::Asked));
    };
    answer(&mut gui);
    assert!(gui.sees("Your password") && gui.app.notice.is_none());
    gui.send(Message::Submit);
    assert!(gui.app.busy.is_none(), "nothing was typed");
    gui.send(Message::Password("guess".into()));
    assert!(!gui.sees("guess"));
    let effects = gui.app.step(Message::Submit);
    assert!(
        matches!(&effects[..], [Effect::Run(job, _)] if matches!(&**job, Job::Login { password: Some(p), on: true, .. } if p.0 == "guess"))
    );
    assert!(gui.app.password.is_empty(), "it is not kept");
    answer(&mut gui);
    assert!(gui.sees("Your password") && gui.app.notice.as_ref().is_some_and(|n| n.bad));
    gui.send(Message::Password("right".into()));
    gui.click("Cancel");
    assert!(gui.app.password.is_empty() && matches!(gui.app.page, Page::Home));
}

#[test]
fn jobs_leave_the_window_alone() {
    let gui = Gui::with_example();
    let begun = std::time::Instant::now();
    let answer = Job::Photograph(gui.app.items[0].env.clone()).start(gui.app.paths.clone());
    assert!(
        begun.elapsed().as_secs() < 2,
        "that one waits for 5 seconds"
    );
    drop(answer);
    // Pictures are read elsewhere, and one that is broken does not stop the next.
    for _ in 0..8 {
        let job = Job::Picture(gui.app.items[0].env.clone(), "none.png".into());
        let done = iced::futures::executor::block_on(job.start(gui.app.paths.clone()));
        assert!(matches!(done, Ok(Ok(Done::Picture(_, _, None)))));
    }
}

#[test]
fn colours_fade_into_each_other() {
    use iced::theme::Mode;
    use std::time::{Duration, Instant};
    let mut app = App::new(Paths::under(Path::new("/nowhere")));
    let ground = |app: &App| app.theme().palette().background.r;
    let _ = app.update(Message::Mode(Mode::Dark));
    let dark = ground(&app);
    assert!(dark < 0.2, "the first time there is nothing to fade from");
    let _ = app.update(Message::Mode(Mode::Light));
    let begun = Instant::now();
    assert!(ground(&app) < dark + 0.05);
    let mut last = ground(&app);
    for ms in (50..=600).step_by(50) {
        let _ = app.update(Message::Frame(begun + Duration::from_millis(ms)));
        let now = ground(&app);
        assert!(now >= last && now - last < 0.2, "{ms}: {last} to {now}");
        last = now;
    }
    assert!(last > 0.9);
    // Going back starts from what is seen. The window reads the real time for that.
    std::thread::sleep(Duration::from_millis(600));
    let _ = app.update(Message::Mode(Mode::Dark));
    assert!(ground(&app) > 0.85);
}

#[test]
fn pages_turn_into_each_other() {
    use std::time::{Duration, Instant};
    let picture = || {
        let handle = iced::widget::image::Handle::from_rgba(1, 1, vec![0u8; 4]);
        Some(Before::new(handle, None))
    };
    let mut app = App::new(Paths::under(Path::new("/nowhere")));
    // The page stays until there is a picture of it, and what comes meanwhile waits its turn.
    let _ = app.update(Message::Go(Go::Import));
    let _ = app.update(Message::Field("typed".into()));
    assert!(matches!(app.page, Page::Home) && app.field.is_empty());
    let _ = app.update(Message::Before(1, picture()));
    assert!(matches!(app.page, Page::Import) && app.field == "typed");
    let begun = Instant::now();
    let seen = |app: &App| app.before().map_or(0.0, |(_, seen)| seen);
    assert!(seen(&app) > 0.9 && app.page_shown() >= 1.0);
    let mut last = 1.0;
    for ms in (20..=320).step_by(20) {
        let _ = app.update(Message::Frame(begun + Duration::from_millis(ms)));
        assert!(seen(&app) <= last && last - seen(&app) < 0.2, "{ms}");
        last = seen(&app);
    }
    assert!(last <= 0.0 && app.page_shown() >= 1.0);
    // However long the first drawing takes, it does not jump.
    let _ = app.update(Message::Go(Go::New));
    let _ = app.update(Message::Before(2, picture()));
    let late = Instant::now() + Duration::from_secs(1);
    let _ = app.update(Message::Frame(late));
    assert!(seen(&app) > 0.9);
    // Without a picture it goes on too, and one that is late changes nothing.
    let _ = app.update(Message::Go(Go::Import));
    let _ = app.update(Message::Before(3, None));
    assert!(matches!(app.page, Page::Import) && app.before().is_none());
    let _ = app.update(Message::Before(3, picture()));
    assert!(app.before().is_none());
    // Nothing fades when the page stays.
    let _ = app.update(Message::Go(Go::Import));
    let _ = app.update(Message::Before(4, picture()));
    assert!(app.before().is_none());
    // Who wants no movement does not wait.
    let _ = app.step(Message::Done(
        Box::new(Ok(Done::Motion(false))),
        Kind::Quiet,
    ));
    let _ = app.update(Message::Back);
    assert!(matches!(app.page, Page::Home));
}

/// A pantry with many rices, each with a picture.
fn full_pantry(gui: &Gui, count: usize) -> Shelf {
    let card = |n: usize| {
        let rice = format!(
            "{{\"id\": \"sam/r{n:03}\", \"name\": \"R{n:03}\", \"version\": \"1.0.0\", \"summary\": \"Words.\", \"authors\": [\"sam\"], \"license\": \"MIT\", \"compositor\": \"sway\", \"repository\": \"file:///x\", \"commit\": \"{}\", \"picture\": \"p.jpg\"}}",
            "0".repeat(40)
        );
        rice
    };
    let all: Vec<_> = (0..count).map(card).collect();
    let list = format!("{{\"format\": 1, \"rices\": [{}]}}", all.join(","));
    gui.write("many/catalog.json", &list);
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(["-c", "user.name=t", "-c", "user.email=t@example.com"]);
        git.args(["-c", "commit.gpgsign=false"]).args(args);
        let dir = gui.home.join("many");
        assert!(git.current_dir(dir).status().unwrap().success());
    };
    git(&["init", "-q", "-b", "published"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "x"]);
    let address = gui.home.join("many").display().to_string();
    match Job::AddPantry(address).run(&gui.app.paths) {
        Ok(Done::Shelf(shelf)) => std::sync::Arc::into_inner(shelf).unwrap(),
        Ok(_) => unreachable!(),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn pictures_are_only_read_when_they_come_into_view() {
    let mut gui = Gui::new();
    let shelf = full_pantry(&gui, 100);
    gui.app.pick = 0;
    gui.app.page = Page::Pantry;
    gui.app.shelf = Some(shelf.into());
    assert!(gui.app.pictures.is_empty());
    gui.look(800.0);
    let first = gui.app.pictures.len();
    assert!((3..=15).contains(&first), "{first}");
    gui.look(800.0);
    assert_eq!(gui.app.pictures.len(), first, "none is read twice");
    // More cards come when the end is near, and not before.
    assert!(gui.sees("100 rices") && gui.sees("R023") && !gui.sees("R024"));
    gui.look(20_000.0);
    assert!(gui.sees("R024"));
    gui.send(Message::Words("r09".into()));
    assert!(gui.sees("10 rices") && gui.sees("R099"));
}

#[test]
fn a_rice_has_its_page_before_its_files() {
    let mut gui = Gui::new();
    let address = pantry(&gui);
    gui.click("Pantry");
    gui.send(Message::Field(address));
    gui.click("Look in it");
    let look = || Message::Look("main:sam/moss".into());
    let mut fetch = gui.app.step(look());
    let peeks =
        |gui: &Gui| gui.sees("Moss") && gui.sees("Words.") && gui.sees("Getting the files…");
    assert!(peeks(&gui) && gui.sees("Cancel") && gui.app.busy.is_none());
    // It can be left before they come, and they do not bring it back.
    gui.click("Cancel");
    gui.run(std::mem::take(&mut fetch));
    assert!(matches!(gui.app.page, Page::Pantry));
    // Nor do they fill in the page of another.
    let first = gui.app.step(look());
    let second = gui.app.step(Message::Look("main:sam/dune".into()));
    gui.run(first);
    assert!(gui.sees("Dune") && gui.sees("Getting the files…"));
    gui.run(second);
    assert!(gui.sees("Try again"));
    gui.send(look());
    assert!(gui.sees("Moss") && !gui.sees("Getting the files…"));
    gui.click("Add it");
    assert_eq!(gui.app.items.len(), 1);
}

#[test]
fn another_rice_is_picked_out() {
    let mut gui = Gui::new();
    gui.app.shelf = Some(full_pantry(&gui, 3).into());
    gui.app.page = Page::Pantry;
    gui.app.pick = 2;
    let now = |gui: &Gui| gui.app.picked().unwrap().0.found.rice.id.clone();
    let first = now(&gui);
    assert!(gui.sees("Today's pick"));
    gui.click("Another one");
    assert!(gui.sees("How about this one?"));
    assert_ne!(now(&gui), first);
    gui.click("Have a look");
    assert!(matches!(gui.app.page, Page::Peek(_) | Page::Review(_)));
    gui.send(Message::Back);
    gui.send(Message::Words("r00".into()));
    assert!(!gui.sees("Another one"));
}

#[test]
fn waiting_is_shown_and_failing_is_not_waiting() {
    let mut gui = Gui::with_example();
    gui.send(Message::Tab(Tab::Programs));
    gui.app.programs = None;
    assert!(gui.sees("Looking at what is installed…"));
    let failed = Box::new(Err(donburi_core::store::Error::new("no")));
    gui.send(Message::Done(failed, crate::app::Kind::Quiet));
    assert!(gui.sees("The programs could not be checked."));

    // The first look at the environments can fail too, and is tried again.
    gui.app.status = None;
    gui.app.items.clear();
    gui.click("Try again");
    assert!(gui.sees("Quiet Forest"));

    // A pantry that was never fetched is not an empty one.
    let mut shelf = full_pantry(&gui, 1);
    shelf.cards.clear();
    gui.app.shelf = Some(shelf.into());
    gui.app.page = Page::Pantry;
    assert!(gui.sees("Nothing is listed yet."));
    gui.app.busy = Some("Getting the files");
    assert!(!gui.sees("Nothing is listed yet."));
    gui.app.page = Page::Import;
    assert!(!gui.sees("Look inside") && gui.sees("Getting the files…"));
}

#[test]
fn a_new_rice_is_made_from_choices() {
    let mut gui = Gui::new();
    gui.click("New rice");
    assert!(gui.app.begin.installed.is_some());
    gui.click("Make it");
    assert!(matches!(gui.app.page, Page::New), "it has no name");
    gui.send(Message::Field("Loud Forest".into()));
    for choice in ["Sway", "Waybar", "Side", "Rofi", "dunst", "foot", "Nord"] {
        gui.click(choice);
    }
    gui.click("Rings");
    // What was chosen is still there after looking at something else.
    gui.click("Import");
    gui.click("New rice");
    gui.send(Message::Field("Loud Forest".into()));
    gui.click("Make it");
    let env = &gui.app.items[0].env;
    assert_eq!(env.id(), "local/loud-forest");
    assert_eq!(env.manifest.environment.compositor, "sway");
    let parts: Vec<_> = env.manifest.components.keys().map(String::as_str).collect();
    assert_eq!(parts, ["dunst", "foot", "rofi", "swaybg", "waybar"]);
    assert_eq!(env.manifest.appearance.palette["background"], "#2e3440");
    let entry = "system/wayland-sessions/donburi-local-loud-forest.desktop";
    assert!(gui.home.join(entry).exists(), "it can be logged in to");
    assert!(matches!(gui.app.page, Page::Home));
    assert!(gui.sees("Loud Forest is made, and on the login screen"));
    // The next one begins anew, and cannot have the same name.
    gui.click("New rice");
    assert_eq!(gui.app.begin.plan.colors, "nori");
    gui.send(Message::Field("loud forest".into()));
    gui.click("Make it");
    assert!(gui.app.notice.as_ref().is_some_and(|n| n.bad));
    assert_eq!(gui.app.field, "loud forest");
}

#[test]
fn a_complete_shell_needs_no_launcher() {
    let mut gui = Gui::new();
    gui.click("New rice");
    assert!(gui.sees("Launcher") && gui.sees("Bar"));
    gui.click("Noctalia");
    assert!(!gui.sees("Launcher") && !gui.sees("Bar"));
}

#[test]
fn choices_follow_the_window_manager() {
    let mut gui = Gui::new();
    gui.click("New rice");
    gui.click("Ironbar");
    gui.click("i3");
    assert!(gui.sees("Not with i3") && !gui.sees("Bar"));
    let chosen = |gui: &Gui| {
        let p = &gui.app.begin.plan;
        [&p.shell, &p.launcher, &p.notifications].map(Clone::clone)
    };
    assert_eq!(chosen(&gui), ["polybar", "rofi", "dunst"]);
    gui.click("Waybar");
    assert_eq!(chosen(&gui)[0], "polybar", "it cannot be chosen");
    gui.send(Message::Field("Old School".into()));
    gui.click("Make it");
    let entry = "system/xsessions/donburi-local-old-school.desktop";
    assert!(gui.home.join(entry).exists());
}

#[test]
fn a_new_rice_has_the_users_wallpaper() {
    let mut gui = Gui::new();
    let shot = gui.home.join("me.png");
    image::RgbaImage::new(30, 20).save(&shot).unwrap();
    gui.click("New rice");
    gui.click("Your own picture");
    assert_eq!(gui.browsed, [Browse::Picture]);
    gui.send(Message::Browsed(Some(shot)));
    assert_eq!(gui.ready(), 1, "the drawing shows it");
    gui.send(Message::Field("mine".into()));
    gui.click("Make it");
    let live = gui.app.items[0]
        .env
        .dir
        .join("live/data/backgrounds/mine.png");
    assert!(live.is_file());
}

#[test]
fn a_new_rice_starts_from_one_that_is_there() {
    let mut gui = Gui::new();
    gui.click("New rice");
    gui.click("From a rice you have");
    assert!(gui.sees("Open the pantry"), "there are none to start from");
    drop(gui);

    let mut gui = Gui::with_example();
    gui.click("Make your own version");
    assert!(gui.app.begin.copying);
    gui.send(Message::Field("sam/Loud Forest".into()));
    gui.click("Make it");
    assert_eq!(gui.app.items.len(), 2);
    assert_eq!(gui.app.chosen.as_deref(), Some("sam/loud-forest"));
    // Another way to the same.
    gui.click("New rice");
    gui.click("From a rice you have");
    assert_eq!(gui.app.begin.from, gui.app.chosen, "the one looked at");
    gui.send(Message::Field("Third".into()));
    gui.send(Message::CopyOf("donburi/quiet-forest".into()));
    gui.click("Make it");
    assert_eq!(gui.app.items.len(), 3);
}

#[test]
fn a_new_rice_is_kept_without_the_password() {
    let mut gui = Gui::new();
    gui.click("New rice");
    gui.send(Message::Field("Mine".into()));
    // Goes on until the login screen would be changed.
    let effects = gui.app.step(Message::Submit);
    let [Effect::Run(job, kind)] = &effects[..] else {
        panic!("it is made first")
    };
    let made = job.clone().run(&gui.app.paths);
    let effects = gui.app.step(Message::Done(Box::new(made), *kind));
    let [Effect::Run(load, kind)] = &effects[..] else {
        panic!("it is read next")
    };
    let loaded = load.clone().run(&gui.app.paths);
    let effects = gui.app.step(Message::Done(Box::new(loaded), *kind));
    let login =
        |e: &Effect| matches!(e, Effect::Run(j, _) if matches!(**j, Job::Login { on: true, .. }));
    assert!(effects.iter().any(login));
    let mut refused = donburi_core::store::Error::new("No window for that");
    refused.password = true;
    let refused = Message::Done(Box::new(Err(refused)), crate::app::Kind::Asked);
    gui.send(refused);
    assert!(gui.sees("Your password"));
    gui.click("Cancel");
    assert!(gui.sees("Your rice is made, but not on the login screen yet"));
    assert!(gui.sees("Add to login screen"));
    // It is not asked again by itself.
    gui.send(Message::Focused);
    assert!(gui.app.busy.is_none() && matches!(gui.app.page, Page::Home));
}
