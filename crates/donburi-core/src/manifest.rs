//! `donburi.toml`, the file that describes a package. See `common.rs` about doc comments.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::common::{Packages, Role, Start, Versions};

/// `donburi.toml` sits at the top of every package and describes one complete desktop: what it
/// is, which programs it uses, which of them start, and where its files go.
///
/// Only what is listed here is installed, linked or started. Unknown keys are errors.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Manifest {
    /// Version of this file format. Always `1` for now.
    pub format: u32,
    /// Who made the package, what it is called and how it is listed.
    pub package: Package,
    /// The compositor or window manager, its files and the session's variables.
    pub environment: Environment,
    /// Every other program the desktop uses, one `[components.<name>]` table each. `<name>` is
    /// the adapter's id (`waybar`) unless `adapter` says otherwise. List only what is needed:
    /// a program that is not listed is never started.
    #[serde(default)]
    pub components: BTreeMap<String, Component>,
    /// Files that belong to no single component, such as wallpapers and helper scripts.
    #[serde(default)]
    pub files: Vec<FileMap>,
    /// Theme, font, icon and cursor choices that Donburi applies to GTK and Qt apps.
    #[serde(default)]
    pub appearance: Appearance,
    /// Extra packages no component brings in, such as fonts and icon themes. `<name>` is a label
    /// shown to the user, for example `[packages.inter-font]`.
    #[serde(default)]
    pub packages: BTreeMap<String, Requirement>,
    /// Settings that differ per computer, one `[local.<name>]` table each. Each is a small config
    /// file kept outside the package and never exported. Use it for monitors, keyboard layout,
    /// location and API keys.
    #[serde(default)]
    pub local: BTreeMap<String, Local>,
}

/// `[package]`: identity and listing details.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Package {
    /// Permanent unique name, written `author/package`. Lowercase letters, digits and single
    /// hyphens only. Never change it after sharing: updates are matched by it.
    pub id: String,
    /// Name shown to people, for example `Quiet Forest`.
    pub name: String,
    /// Version of this package as `major.minor.patch`, for example `1.2.0`. Raise it for every release.
    pub version: String,
    /// One plain sentence describing the desktop, at most 120 characters.
    pub summary: String,
    /// Path to a Markdown file with a longer description, for example `README.md`.
    pub description: Option<String>,
    /// Public names or handles of the authors. Do not use a real name or email unless its owner
    /// wants it public.
    pub authors: Vec<String>,
    /// SPDX licence of the package's own files, for example `MIT`. Needed to publish.
    pub license: Option<String>,
    /// Web page about the package.
    pub homepage: Option<String>,
    /// Address of the package's source repository.
    pub repository: Option<String>,
    /// Lowercase words for searching, for example `["minimal", "dark", "green"]`. Do not repeat
    /// the compositor or components: Donburi adds those.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The package this one was adapted from, as `author/package@version`. Keeps credit intact.
    pub based_on: Option<String>,
    /// Screenshots, best one first. At least one is needed to publish.
    #[serde(default)]
    pub previews: Vec<Preview>,
    /// Licence and credit for files by other people: wallpapers, fonts, icons, sounds.
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// `[[package.previews]]`: one screenshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Preview {
    /// Image path inside the package. PNG, JPEG or WebP. Check it shows nothing private.
    pub file: String,
    /// What the picture shows, for people who cannot see it.
    pub alt: String,
}

/// `[[package.assets]]`: licence and credit for one file or folder.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Asset {
    /// File or folder path inside the package.
    pub file: String,
    /// SPDX licence, for example `CC-BY-4.0`.
    pub license: String,
    /// Who made it.
    pub credit: String,
    /// Where it came from.
    pub source: Option<String>,
}

/// `[environment]`: the session itself.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Environment {
    /// Adapter id of the compositor or window manager, for example `niri`. Exactly one. Do not
    /// repeat it under `components`.
    pub compositor: String,
    /// Compositor versions this package works with. Give it when you use recent features.
    pub versions: Option<Versions>,
    /// The compositor's config files.
    #[serde(default)]
    pub files: Vec<FileMap>,
    /// Environment variables for the whole session, for example `{ QT_QPA_PLATFORM = "wayland" }`.
    /// Never put secrets here.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

/// `[components.<name>]`: one program and how it is used.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Component {
    /// Adapter id, when it differs from the table name. Lets one program be used twice, for
    /// example `[components.top-bar]` and `[components.side-bar]` with `adapter = "waybar"`.
    pub adapter: Option<String>,
    /// Whether it is part of the desktop by default. `false` makes it an optional extra: it is
    /// not installed, linked or started until the user turns it on.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// How it starts. Defaults to the adapter's `default-start`.
    pub start: Option<Start>,
    /// The jobs it does here. Defaults to the adapter's `provides`. Set it for shells such as
    /// Quickshell, whose jobs depend on their config: Donburi uses this to spot two programs
    /// doing the same job.
    pub provides: Option<Vec<Role>>,
    /// Name of the config to use, for programs that hold several. For Quickshell this is the
    /// folder name in `{config}/quickshell/`. It replaces `{name}` in the adapter's commands.
    pub config: Option<String>,
    /// Versions of the program this package works with.
    pub versions: Option<Versions>,
    /// Start command to use instead of the adapter's, as a list of arguments. No shell is
    /// involved, so pipes, `~` and `$VARIABLES` do not work. For a file from this package, write
    /// its target, such as `{data}/backgrounds/forest.jpg`: Donburi puts its real place there.
    pub command: Option<Vec<String>>,
    /// The program's config files.
    #[serde(default)]
    pub files: Vec<FileMap>,
}

fn yes() -> bool {
    true
}

/// One file or folder from the package and where it goes in the user's home.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct FileMap {
    /// Path inside the package, by convention under `files/`. A folder brings everything in it.
    pub source: String,
    /// Where it goes. Starts with `{config}` (usually `~/.config`), `{data}` (usually
    /// `~/.local/share`) or `{home}`, for example `{config}/waybar`. No other braces, `~` or
    /// `..`. Claim the narrowest path you need, because it replaces what is there.
    pub target: String,
    /// Set to `true` when the files contain `@DONBURI_...@` placeholders, which Donburi then
    /// fills in on each computer:
    ///
    /// - `@DONBURI_HOME@`: the user's home folder
    /// - `@DONBURI_CONFIG@`: the user's config folder
    /// - `@DONBURI_DATA@`: the user's data folder
    /// - `@DONBURI_LOCAL@`: the folder holding this package's `[local]` files
    #[serde(default)]
    pub template: bool,
    /// Whether a Donburi session must link this into the home folder. Leave it out: Donburi links
    /// it when the program cannot be pointed elsewhere, or when a file in the package mentions
    /// the target's usual path. Set `true` if something else needs it there, such as a program
    /// with the path built in. Set `false` if a mention is harmless.
    pub link: Option<bool>,
}

/// `[appearance]`: look of GTK and Qt apps. Leave out anything the package does not decide.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Appearance {
    /// Whether apps should be light or dark.
    pub color_scheme: Option<ColorScheme>,
    /// GTK theme name, as its folder is called.
    pub gtk_theme: Option<String>,
    /// Icon theme name, as its folder is called.
    pub icon_theme: Option<String>,
    /// Cursor theme name, as its folder is called.
    pub cursor_theme: Option<String>,
    /// Cursor size in pixels, commonly `24`.
    pub cursor_size: Option<u32>,
    /// Interface font and size, for example `Inter 11`.
    pub font: Option<String>,
    /// Fixed-width font and size, for example `JetBrains Mono 11`.
    pub monospace_font: Option<String>,
    /// The desktop's main colours as `#rrggbb`, by name, for example
    /// `{ background = "#1b211d", accent = "#8fb996" }`. Used for listings and swatches only:
    /// it does not change any config file.
    #[serde(default)]
    pub palette: BTreeMap<String, String>,
}

/// Light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ColorScheme {
    /// Dark apps.
    Dark,
    /// Light apps.
    Light,
}

/// `[packages.<name>]`: something to install that has no adapter.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Requirement {
    /// Why the desktop needs it, shown before anything is installed.
    pub reason: String,
    /// `true` if the desktop works without it.
    #[serde(default)]
    pub optional: bool,
    /// Package names per distribution.
    pub names: Packages,
}

/// `[local.<name>]`: one file of settings that belong to the computer, not the package.
///
/// Include it from your config as `@DONBURI_LOCAL@/<file>`, in a file map with `template = true`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Local {
    /// File name, for example `monitors.kdl`. No folders.
    pub file: String,
    /// What the user should put in it, in a sentence.
    pub description: String,
    /// Starting contents in the program's own format, used when the user has no such file yet.
    /// Must work on any computer, so comment out anything specific.
    #[serde(default)]
    pub default: String,
}
