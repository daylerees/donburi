//! Themes, fonts and cursors, which GTK and many other apps read from dconf.
//!
//! These settings belong to the whole account, so the old values are saved before the first
//! change and returned when the session ends.

use std::{collections::BTreeMap, fs, process::Command};

use crate::{
    manifest::{Appearance, ColorScheme},
    session::on_path,
    store::{Error, Paths, Result, read_toml, write_toml},
};

const FOLDER: &str = "/org/gnome/desktop/interface/";
const RECORD: &str = "appearance.toml";

/// Values as dconf writes them, by key.
fn values(look: &Appearance) -> BTreeMap<String, String> {
    let quote = |s: &String| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"));
    let scheme = look.color_scheme.map(|s| match s {
        ColorScheme::Dark => "'prefer-dark'".to_owned(),
        ColorScheme::Light => "'prefer-light'".to_owned(),
    });
    [
        ("color-scheme", scheme),
        ("gtk-theme", look.gtk_theme.as_ref().map(quote)),
        ("icon-theme", look.icon_theme.as_ref().map(quote)),
        ("cursor-theme", look.cursor_theme.as_ref().map(quote)),
        ("cursor-size", look.cursor_size.map(|s| s.to_string())),
        ("font-name", look.font.as_ref().map(quote)),
        (
            "monospace-font-name",
            look.monospace_font.as_ref().map(quote),
        ),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key.to_owned(), value?)))
    .collect()
}

fn dconf(arguments: &[&str]) -> Result<String> {
    let output = Command::new("dconf")
        .args(arguments)
        .output()
        .map_err(|e| Error::new(format!("cannot run dconf: {e}")))?;
    if !output.status.success() {
        return Err(Error::new(format!(
            "dconf: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The look in use now. Leaves out what the user has not set.
pub(crate) fn current() -> Appearance {
    let read = |key: &str| {
        let value = dconf(&["read", &format!("{FOLDER}{key}")]).ok()?;
        let value = value.trim_matches('\'').replace("\\'", "'");
        (!value.is_empty()).then_some(value)
    };
    Appearance {
        color_scheme: read("color-scheme").and_then(|v| match v.as_str() {
            "prefer-dark" => Some(ColorScheme::Dark),
            "prefer-light" => Some(ColorScheme::Light),
            _ => None,
        }),
        gtk_theme: read("gtk-theme"),
        icon_theme: read("icon-theme"),
        cursor_theme: read("cursor-theme"),
        cursor_size: read("cursor-size").and_then(|v| v.parse().ok()),
        font: read("font-name"),
        monospace_font: read("monospace-font-name"),
        palette: BTreeMap::new(),
    }
}

/// Applies a look, keeping the old values. Call [`restore`] first if an old record may exist.
pub(crate) fn apply(paths: &Paths, look: &Appearance) -> Result<()> {
    let values = values(look);
    if values.is_empty() {
        return Ok(());
    }
    if on_path("dconf").is_none() {
        return Err(Error::new("dconf is not installed"));
    }
    let mut old = BTreeMap::new();
    for key in values.keys() {
        old.insert(key.clone(), dconf(&["read", &format!("{FOLDER}{key}")])?); // empty if unset
    }
    write_toml(&paths.records().join(RECORD), &old)?;
    for (key, value) in &values {
        dconf(&["write", &format!("{FOLDER}{key}"), value])?;
    }
    Ok(())
}

/// Returns the old values, if any were kept. Returns whether there were.
pub(crate) fn restore(paths: &Paths) -> Result<bool> {
    let record = paths.records().join(RECORD);
    let Some(old) = read_toml::<BTreeMap<String, String>>(&record)? else {
        return Ok(false);
    };
    for (key, value) in &old {
        let key = format!("{FOLDER}{key}");
        if value.is_empty() {
            dconf(&["reset", &key])?
        } else {
            dconf(&["write", &key, value])?
        };
    }
    fs::remove_file(&record)
        .map_err(|e| Error::new(format!("cannot remove {}: {e}", record.display())))?;
    Ok(true)
}
