//! Adding environments to the login screen, and taking them off again.
//!
//! Login screens read a folder that only root can change, so this needs the user's password.
//! Donburi never runs as root itself. It asks `pkexec`, `sudo` or `doas` to run one `install` or
//! `rm`, for one file with a name that Donburi made.

use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::{
    activation,
    adapter::Display,
    check,
    session::compositor,
    store::{Doing, Env, Error, Paths, Result, exists},
};

const RECOVER: &str = "donburi-recover.service";

/// Whether an environment is on the login screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Absent,
    Present,
    /// It is there, but was made for another version, or for Donburi in another place.
    Old,
}

/// How to get the rights to change the login screen.
#[derive(Clone, Copy)]
pub enum Ask<'a> {
    /// The desktop's own password window. The error has `password` set if there is none.
    Window,
    /// In the terminal.
    Terminal,
    /// The user typed it already.
    Password(&'a str),
}

/// An entry as it should be, and where it goes.
struct Entry {
    text: String,
    /// `wayland-sessions` or `xsessions`.
    folder: &'static str,
    name: String,
}

fn entry(env: Option<&Env>, donburi: &Path) -> Result<Entry> {
    let (name, comment, argument, file, folder) = match env {
        None => (
            "Donburi".into(),
            "The Donburi environment used last".into(),
            String::new(),
            "donburi".into(),
            "wayland-sessions",
        ),
        Some(env) => {
            let adapters = check::adapters(&env.dir.join("package"));
            let x11 = compositor(&adapters, &env.manifest.environment.compositor)?
                .session
                .as_ref()
                .is_some_and(|s| s.display == Display::X11);
            let p = &env.manifest.package;
            // Names come from other people's packages: keep each to one line.
            let line = |s: &str| s.replace(char::is_control, " ").replace('\\', "\\\\");
            (
                line(&p.name),
                line(&p.summary),
                format!(" {}", p.id),
                format!("donburi-{}", p.id.replace('/', "-")),
                if x11 { "xsessions" } else { "wayland-sessions" },
            )
        }
    };
    let donburi = donburi.display();
    Ok(Entry {
        text: format!(
            "[Desktop Entry]\nType=Application\nName={name}\nComment={comment}\nExec={donburi} session{argument}\n"
        ),
        folder,
        name: format!("{file}.desktop"),
    })
}

impl Entry {
    fn place(&self, paths: &Paths) -> PathBuf {
        paths.system.join(self.folder).join(&self.name)
    }

    /// Writes it to Donburi's own folder, from where it is installed.
    fn write(&self, paths: &Paths) -> Result<PathBuf> {
        let dir = paths.data.join("donburi/login");
        fs::create_dir_all(&dir).doing("create", &dir)?;
        let file = dir.join(&self.name);
        fs::write(&file, &self.text).doing("write", &file)?;
        Ok(file)
    }
}

/// Whether an environment is on the login screen, or the entry for the one used last.
pub fn state(paths: &Paths, env: Option<&Env>, donburi: &Path) -> Result<State> {
    let entry = entry(env, donburi)?;
    Ok(match fs::read_to_string(entry.place(paths)) {
        Ok(text) if text == entry.text => State::Present,
        Ok(_) => State::Old,
        Err(_) => State::Absent,
    })
}

/// A command that must run as root, as one to type.
fn typed(command: &[OsString]) -> String {
    let words: Vec<_> = command
        .iter()
        .map(|w| {
            let w = w.to_string_lossy();
            let plain = |c: char| c.is_ascii_alphanumeric() || "-_./=".contains(c);
            if w.chars().all(plain) {
                w.into_owned()
            } else {
                format!("'{}'", w.replace('\'', r"'\''"))
            }
        })
        .collect();
    format!("sudo {}", words.join(" "))
}

fn installing(file: &Path, to: &Path) -> Vec<OsString> {
    vec!["install".into(), "-Dm644".into(), file.into(), to.into()]
}

/// The commands that [`add`] would run, for people who prefer to do it themselves.
pub fn commands(paths: &Paths, env: Option<&Env>, donburi: &Path) -> Result<Vec<String>> {
    let entry = entry(env, donburi)?;
    let file = entry.write(paths)?;
    let mut out = vec![typed(&installing(&file, &entry.place(paths)))];
    if let Some(unit) = recovery(paths, donburi)? {
        out.push(format!("systemctl --user enable '{}'", unit.display()));
    }
    Ok(out)
}

/// The command that [`remove`] would run.
pub fn removal(paths: &Paths, env: Option<&Env>, donburi: &Path) -> Result<String> {
    let place = entry(env, donburi)?.place(paths);
    Ok(typed(&["rm".into(), "-f".into(), place.into()]))
}

/// Writes the unit that puts things right at login after a crash. Nothing if it is in use
/// already, or if there is no systemd.
fn recovery(paths: &Paths, donburi: &Path) -> Result<Option<PathBuf>> {
    if !Path::new("/run/systemd/system").exists() {
        return Ok(None);
    }
    let dir = paths.data.join("donburi/login");
    fs::create_dir_all(&dir).doing("create", &dir)?;
    let unit = dir.join(RECOVER);
    let text = format!(
        "[Unit]\nDescription=Return the user's own files after a Donburi session that crashed\n\n[Service]\nType=oneshot\nExecStart={} recover\n\n[Install]\nWantedBy=default.target\n",
        donburi.display()
    );
    fs::write(&unit, text).doing("write", &unit)?;
    let enabled = exists(&paths.config.join("systemd/user").join(RECOVER));
    Ok((!enabled).then_some(unit))
}

/// Puts an environment on the login screen, or the entry for the one used last. Returns things
/// to know.
pub fn add(paths: &Paths, env: Option<&Env>, donburi: &Path, ask: Ask) -> Result<Vec<String>> {
    let entry = entry(env, donburi)?;
    let file = entry.write(paths)?;
    let place = entry.place(paths);
    as_root(paths, &installing(&file, &place), ask)?;
    if fs::read_to_string(&place).ok().as_ref() != Some(&entry.text) {
        return Err(Error::new(format!("{} was not written", place.display())));
    }
    let mut notes = Vec::new();
    if let Some(unit) = recovery(paths, donburi)?
        && activation::is_real(paths)
    {
        let done = Command::new("systemctl")
            .args(["--user", "enable", "--quiet"])
            .arg(&unit)
            .stdin(Stdio::null())
            .output()
            .is_ok_and(|o| o.status.success());
        if !done {
            notes.push(format!(
                "To put your files right by itself after a crash, run: systemctl --user enable '{}'",
                unit.display()
            ));
        }
    }
    Ok(notes)
}

/// Takes an environment off the login screen. Returns whether it was there.
pub fn remove(paths: &Paths, env: Option<&Env>, donburi: &Path, ask: Ask) -> Result<bool> {
    let entry = entry(env, donburi)?;
    let place = entry.place(paths);
    if !exists(&place) {
        return Ok(false);
    }
    as_root(
        paths,
        &["rm".into(), "-f".into(), place.clone().into()],
        ask,
    )?;
    if exists(&place) {
        return Err(Error::new(format!("{} is still there", place.display())));
    }
    let _ = fs::remove_file(paths.data.join("donburi/login").join(&entry.name));
    Ok(true)
}

fn find(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|d| d.join(program).is_file())
}

fn as_root(paths: &Paths, command: &[OsString], ask: Ask) -> Result<()> {
    // Tests use folders of their own, and root's own `donburi` needs no help.
    if !activation::is_real(paths) || rustix::process::geteuid().is_root() {
        return finish(Command::new(&command[0]).args(&command[1..]));
    }
    match ask {
        Ask::Window => window(command),
        Ask::Terminal => {
            let helper = ["sudo", "doas", "pkexec"].into_iter().find(|h| find(h));
            let helper =
                helper.ok_or_else(|| Error::new("sudo, doas or pkexec is needed for this"))?;
            let status = Command::new(helper)
                .args(command)
                .status()
                .map_err(|e| Error::new(format!("cannot run {helper}: {e}")))?;
            if status.success() {
                return Ok(());
            }
            Err(Error::new(format!(
                "that did not work, so nothing was changed. To do it yourself: {}",
                typed(command)
            )))
        }
        Ask::Password(password) => typed_password(command, password),
    }
}

fn finish(command: &mut Command) -> Result<()> {
    let out = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::new(format!("cannot change the login screen: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    Err(failed(&out.stderr))
}

fn failed(said: &[u8]) -> Error {
    let said = String::from_utf8_lossy(said);
    Error::new(format!("cannot change the login screen: {}", said.trim()))
}

fn window(command: &[OsString]) -> Result<()> {
    let none = || Error::password("Type your password to change the login screen");
    if !find("pkexec") {
        return Err(none());
    }
    // Without its own agent it would ask in the terminal that Donburi's window was started from.
    let out = Command::new("pkexec")
        .arg("--disable-internal-agent")
        .args(command)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::new(format!("cannot run pkexec: {e}")))?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) => Err(Error::new("nothing was changed, because you did not agree")),
        // Many small desktops have no password window, or no polkit at all.
        Some(127) if !String::from_utf8_lossy(&out.stderr).contains("Not authorized") => {
            Err(none())
        }
        Some(127) => Err(Error::new("your account may not change the login screen")),
        _ => Err(failed(&out.stderr)),
    }
}

/// Gives a typed password to sudo. It is not kept, shown, or put on a command line.
fn typed_password(command: &[OsString], password: &str) -> Result<()> {
    if !find("sudo") {
        return Err(Error::new(format!(
            "sudo is not installed. As root, run this in a terminal: {}",
            typed(command).trim_start_matches("sudo ")
        )));
    }
    // -k: ask even if sudo remembers, so that a wrong password is never taken for a right one.
    let mut child = Command::new("sudo")
        .args(["-k", "-S", "-p", "", "--"])
        .args(command)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::new(format!("cannot run sudo: {e}")))?;
    if let Some(mut to) = child.stdin.take() {
        // It fails if sudo does not need a password, and that is fine.
        let _ = to.write_all(password.as_bytes());
        let _ = to.write_all(b"\n");
    }
    let out = child
        .wait_with_output()
        .map_err(|e| Error::new(format!("cannot run sudo: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    if said.contains("incorrect password") || said.contains("no password was provided") {
        return Err(Error::password("That password is not right. Try again"));
    }
    if said.contains("not in the sudoers") || said.contains("not allowed to") {
        return Err(Error::new("your account may not change the login screen"));
    }
    Err(failed(&out.stderr))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/quiet-forest");

    #[test]
    fn an_entry_is_added_noticed_when_old_and_removed() {
        let home = std::env::temp_dir().join(format!("donburi-login-{}", std::process::id()));
        let paths = Paths::under(&home);
        let env = Store::new(paths.clone())
            .import(Path::new(EXAMPLE))
            .unwrap();
        let at = |donburi: &str| state(&paths, Some(&env), Path::new(donburi)).unwrap();
        let here = Path::new("/usr/bin/donburi");
        assert_eq!(at("/usr/bin/donburi"), State::Absent);
        assert!(!remove(&paths, Some(&env), here, Ask::Window).unwrap());
        add(&paths, Some(&env), here, Ask::Window).unwrap();
        assert_eq!(at("/usr/bin/donburi"), State::Present);
        assert_eq!(at("/opt/donburi"), State::Old);
        assert_eq!(state(&paths, None, here).unwrap(), State::Absent);
        assert!(remove(&paths, Some(&env), here, Ask::Window).unwrap());
        assert_eq!(at("/usr/bin/donburi"), State::Absent);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn entries_are_one_line_per_key() {
        let home = std::env::temp_dir().join(format!("donburi-line-{}", std::process::id()));
        let store = Store::new(Paths::under(&home));
        let mut env = store.import(Path::new(EXAMPLE)).unwrap();
        fs::remove_dir_all(&home).unwrap();
        env.manifest.package.name = "Evil\nExec=rm".into();
        let text = entry(Some(&env), Path::new("/usr/bin/donburi"))
            .unwrap()
            .text;
        let runs: Vec<_> = text.lines().filter(|l| l.starts_with("Exec=")).collect();
        assert_eq!(runs, ["Exec=/usr/bin/donburi session donburi/quiet-forest"]);
    }

    #[test]
    fn commands_to_type_are_safe_to_paste() {
        let command = installing(Path::new("/home/a b/it's;x"), Path::new("/usr/x"));
        assert_eq!(
            typed(&command),
            r"sudo install -Dm644 '/home/a b/it'\''s;x' /usr/x"
        );
    }
}
