//! Adapter files, which teach Donburi about one program. See `common.rs` about doc comments.

use std::{collections::BTreeMap, sync::LazyLock};

use include_dir::{Dir, include_dir};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::{Packages, Role, Start, Versions};

/// An adapter teaches Donburi about one program: where its config lives, how to start, check and
/// reload it, and what it is called on each distribution. No Rust is needed to add one.
///
/// Donburi has adapters built in. A package can carry more as `adapters/<id>.toml`. Unknown keys
/// are errors. Leave out anything you have not confirmed in the program's documentation.
///
/// Commands are lists of arguments run without a shell. They may contain `{config-file}` (full
/// path of the main config file), `{config-dir}` (its folder), `{name}` (the component's `config`
/// value) and `{binary}` (the first of `detect.binaries` that is installed).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Adapter {
    /// Version of this file format. Always `1` for now.
    pub format: u32,
    /// What the program is.
    pub tool: Tool,
    /// How to tell whether it is installed, and which version.
    pub detect: Detect,
    /// How to start a session. Compositors and window managers only, and required for them.
    pub session: Option<Session>,
    /// Where its config lives. Give one `[[config]]` per format if the program has changed
    /// format between versions, newest first.
    #[serde(default)]
    pub config: Vec<Config>,
    /// How to make it use a config that is not in its usual place. A Donburi session then leaves
    /// the user's own config alone. Without this, the config has to be linked into place.
    pub direct: Option<Direct>,
    /// How to run and control it.
    #[serde(default)]
    pub commands: Commands,
    /// Ways the system may start it without being asked.
    #[serde(default)]
    pub activation: Activation,
    /// Package names per distribution.
    #[serde(default)]
    pub packages: Packages,
    /// What must never leave the user's computer.
    #[serde(default)]
    pub private: Private,
    /// How to build it, for programs configured by editing their source, such as dwm.
    pub build: Option<Build>,
}

/// `[tool]`: what the program is.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Tool {
    /// Short unique id: lowercase letters, digits and hyphens. Must match the file name.
    pub id: String,
    /// Name as its project writes it.
    pub name: String,
    /// What it does, in one sentence.
    pub summary: String,
    /// The project's website.
    pub homepage: String,
    /// Whether it runs the session or runs inside it.
    pub kind: Kind,
    /// Jobs it does with any config. Leave empty if that depends on the config, as with Quickshell.
    #[serde(default)]
    pub provides: Vec<Role>,
    /// Display system it needs, if it only works on one.
    pub display: Option<Display>,
    /// How it starts unless a package says otherwise. Not used for compositors.
    pub default_start: Option<Start>,
    /// Advice for people and language models writing configs for it: common mistakes, version
    /// changes, how to include `@DONBURI_LOCAL@` files.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// What sort of program it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Runs the session: a Wayland compositor or X11 window manager. Named in
    /// `environment.compositor`.
    Compositor,
    /// Runs inside the session. Used under `components`.
    Component,
}

/// `[detect]`: finding the program.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Detect {
    /// Program names, or full paths for programs outside the `PATH`. It counts as installed if any
    /// of them exists. List every distribution's path if they differ.
    pub binaries: Vec<String>,
    /// Command that prints the version. The first dotted number in its output is used.
    pub version: Option<Vec<String>>,
}

/// `[direct]`: pointing the program at a config anywhere on disk. Give `arguments`, `variables`
/// or both. Both may contain `{config-file}`, `{config-dir}` and `{name}`.
///
/// Arguments only help when Donburi starts the program. An on-demand program, opened from a
/// keybind, needs `variables`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Direct {
    /// Arguments added to the end of the start command.
    #[serde(default)]
    pub arguments: Vec<String>,
    /// Environment variables, set for the whole session.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    /// Arguments for further files, each added only if the package has that file.
    #[serde(default)]
    pub optional: Vec<OptionalFile>,
}

/// `[[direct.optional]]`: arguments for a file that may be missing.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct OptionalFile {
    /// File name in the config folder, for example `style.css`.
    pub file: String,
    /// Arguments added when it exists.
    pub arguments: Vec<String>,
}

/// `[session]`: starting a compositor or window manager.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Session {
    /// Display system.
    pub display: Display,
    /// Command a login screen would run.
    pub command: Vec<String>,
    /// Command to use where systemd is not running, if `command` needs it.
    pub command_without_systemd: Option<Vec<String>>,
    /// Arguments that make it run a command once it has started, with `{command}` where the
    /// command goes, for example `["-s", "{command}"]`. This is how components start. Leave it out
    /// if there is no such option, and give the config a `wrapper` instead.
    pub startup: Option<Vec<String>>,
    /// Value for `XDG_CURRENT_DESKTOP`.
    pub desktop_name: String,
}

/// Display system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Display {
    /// A Wayland compositor.
    Wayland,
    /// An X11 window manager. An X server has to be started for it.
    X11,
}

/// `[[config]]`: one config format and where it lives.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Config {
    /// Main file, starting with `{config}`, `{data}` or `{home}`, for example
    /// `{config}/niri/config.kdl`. May contain `{name}`.
    pub file: String,
    /// Language it is written in, for example `kdl`, `toml`, `lua` or `ini`.
    pub language: String,
    /// Program versions that read this format. Leave out if all do.
    pub versions: Option<Versions>,
    /// The line that includes another file, with `{path}` where its path goes, for example
    /// `include "{path}"`. Leave out if it cannot include files.
    pub include: Option<String>,
    /// Program versions in which `include` works. Leave out if all versions here do.
    pub include_versions: Option<Versions>,
    /// Compositors only: words that mark a line as starting a program with the session, for
    /// example `spawn-at-startup`. Shown to people before they import a package, and used to work
    /// out what plain dotfiles start.
    #[serde(default)]
    pub autostart: Vec<String>,
    /// Compositors only: contents of a small config that includes the package's config, then runs
    /// a command once at startup. `{path}` is the package's config and `{command}` the command.
    /// Donburi writes it beside the config and starts the compositor with it, which is how
    /// components start. A Donburi session needs either this or `session.startup`.
    pub wrapper: Option<String>,
}

/// `[commands]`: running and controlling the program. Leave out what it cannot do.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Commands {
    /// Starts it in the foreground. Not used for compositors, which have `[session]`.
    pub start: Option<Vec<String>>,
    /// Makes the running program read its config again.
    pub reload: Option<Vec<String>>,
    /// Checks `{config-file}` without applying it, and fails if it is wrong.
    pub check: Option<Vec<String>>,
    /// Stops it. Without this, Donburi ends the process it started.
    pub stop: Option<Vec<String>>,
    /// `true` if it notices config changes by itself, so no reload is needed.
    #[serde(default)]
    pub live_reload: bool,
}

/// `[activation]`: ways the program can start on its own, so that Donburi can prevent a disabled
/// component from appearing anyway.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Activation {
    /// D-Bus names it takes, for example `org.freedesktop.Notifications`.
    #[serde(default)]
    pub dbus_names: Vec<String>,
    /// Systemd user units it installs, for example `waybar.service`.
    #[serde(default)]
    pub systemd_units: Vec<String>,
}

/// `[private]`: what export must leave out.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Private {
    /// Files and folders holding history, caches, logins or keys, starting with `{config}`,
    /// `{data}` or `{home}`.
    #[serde(default)]
    pub files: Vec<String>,
    /// Config keys that often hold personal details, for example `location`. Export asks about them.
    #[serde(default)]
    pub keys: Vec<String>,
}

/// `[build]`: building from source. Donburi always shows this and asks before running it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Build {
    /// Build commands, run in order inside a copy of the source folder. Must not need admin rights.
    pub commands: Vec<Vec<String>>,
    /// The built program, relative to the source folder.
    pub output: String,
    /// Packages needed to build it, per distribution.
    #[serde(default)]
    pub packages: Packages,
}

static BUILT_IN: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../adapters");

/// The adapters shipped with Donburi, by id.
///
/// # Panics
/// If a shipped adapter is invalid. The tests load them all, so a release cannot contain one.
pub fn built_in() -> BTreeMap<String, Adapter> {
    ALL.clone()
}

/// One of them.
pub fn get(id: &str) -> Option<&'static Adapter> {
    ALL.get(id)
}

static ALL: LazyLock<BTreeMap<String, Adapter>> = LazyLock::new(read_built_in);

fn read_built_in() -> BTreeMap<String, Adapter> {
    BUILT_IN
        .files()
        .filter(|f| f.path().extension().is_some_and(|e| e == "toml"))
        .map(|f| {
            let text = f.contents_utf8().expect("adapters are UTF-8");
            let adapter: Adapter =
                toml::from_str(text).unwrap_or_else(|e| panic!("{}: {e}", f.path().display()));
            (adapter.tool.id.clone(), adapter)
        })
        .collect()
}

/// The text of a shipped adapter, comments included.
pub fn built_in_source(id: &str) -> Option<&'static str> {
    BUILT_IN.get_file(format!("{id}.toml"))?.contents_utf8()
}
