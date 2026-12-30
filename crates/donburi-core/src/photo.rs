//! Pictures of the screen, taken with whichever program is installed.

use std::{
    path::Path,
    process::{Command, Stdio},
};

use serde_json::Value;

use crate::{
    details,
    session::on_path,
    store::{Env, Error, Result, Store},
};

/// Commands that write the whole screen to the file named last.
const WAYLAND: [&[&str]; 2] = [
    &[
        "spectacle",
        "--background",
        "--nonotify",
        "--current",
        "--output",
    ],
    &["gnome-screenshot", "--file"],
];
const X11: [&[&str]; 3] = [
    &["maim"],
    &["scrot", "--overwrite"],
    &["import", "-window", "root"],
];

fn run(command: &[&str]) -> Result<Vec<u8>> {
    let program = command[0];
    let output = Command::new(program)
        .args(&command[1..])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::new(format!("cannot run {program}: {e}")))?;
    if !output.status.success() {
        return Err(Error::new(format!(
            "{program}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

/// The screen in use, so that other screens stay out of the picture.
fn output() -> Option<String> {
    let set = |name| std::env::var_os(name).is_some();
    let ask =
        |command: &[&str]| -> Option<Value> { serde_json::from_slice(&run(command).ok()?).ok() };
    let focused = |all: Value| {
        let one = all.as_array()?.iter().find(|o| o["focused"] == true)?;
        one["name"].as_str().map(str::to_owned)
    };
    if set("NIRI_SOCKET") {
        let one = ask(&["niri", "msg", "--json", "focused-output"])?;
        one["name"].as_str().map(str::to_owned)
    } else if set("HYPRLAND_INSTANCE_SIGNATURE") {
        focused(ask(&["hyprctl", "-j", "monitors"])?)
    } else if set("SWAYSOCK") {
        focused(ask(&["swaymsg", "--raw", "--type", "get_outputs"])?)
    } else {
        None
    }
}

/// Takes a picture and adds it to the package.
pub fn add(store: &Store, env: &Env, alt: &str) -> Result<Env> {
    let folder = store.temp()?;
    let file = folder.path().join("screen.png");
    take(&file)?;
    details::add_picture(store, env, &file, alt)
}

/// Takes a picture of the screen in use and writes it as PNG.
pub fn take(to: &Path) -> Result<()> {
    let file = to.to_string_lossy();
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    if wayland && on_path("grim").is_some() {
        let screen = output();
        let mut command = vec!["grim"];
        if let Some(screen) = &screen {
            command.extend(["-o", screen]);
        }
        command.push(&file);
        run(&command)?;
    } else {
        let known: &[&[&str]] = if wayland { &WAYLAND } else { &X11 };
        let command = known.iter().find(|c| on_path(c[0]).is_some());
        let command = command.ok_or_else(|| {
            let names: Vec<_> = known.iter().map(|c| c[0]).collect();
            let first = if wayland { "grim, " } else { "" };
            Error::new(format!(
                "no screenshot program was found. Install one of these: {first}{}",
                names.join(", ")
            ))
        })?;
        let mut command = command.to_vec();
        command.push(&file);
        run(&command)?;
    }
    if to.is_file() {
        Ok(())
    } else {
        Err(Error::new("no picture was taken"))
    }
}
