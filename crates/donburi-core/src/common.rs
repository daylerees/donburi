//! Types shared by the package manifest and the adapter format.
//!
//! Doc comments on public fields are user documentation: they become the reference pages and
//! the JSON Schema. Write them for someone (or a language model) who cannot see this code.

use std::{collections::BTreeMap, fmt, str::FromStr};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A job that a component does on the desktop.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Shows a status bar or panel. An environment may have several.
    Bar,
    /// Shows a dock of apps. An environment may have several.
    Dock,
    /// Finds and opens apps. One per environment.
    Launcher,
    /// Receives and shows notifications. One per environment: D-Bus lets only one program do this.
    Notifications,
    /// Locks the screen. One per environment.
    Lock,
    /// Runs actions after a period without input. One per environment.
    Idle,
    /// Draws the wallpaper. One per environment.
    Wallpaper,
    /// Shows volume and brightness changes on screen. One per environment.
    Osd,
    /// Keeps clipboard history. One per environment.
    Clipboard,
    /// Asks for a password when an app needs admin rights. One per environment.
    PolkitAgent,
    /// Warms the screen colours at night. One per environment.
    NightLight,
    /// Generates colours for other programs, usually from the wallpaper. One per environment.
    Colors,
    /// Shows a menu for logging out, restarting and shutting down. An environment may have several.
    Logout,
    /// Adds shadows, transparency and blur to window managers that lack them, mainly on X11. One
    /// per environment.
    Effects,
    /// A terminal emulator. An environment may have several.
    Terminal,
    /// Desktop widgets that fit no other role. An environment may have several.
    Widgets,
}

impl Role {
    /// Whether two enabled components doing this job would clash.
    pub fn is_exclusive(self) -> bool {
        !matches!(
            self,
            Role::Bar | Role::Dock | Role::Logout | Role::Terminal | Role::Widgets
        )
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = serde_json::to_value(self).map_err(|_| fmt::Error)?;
        f.write_str(value.as_str().unwrap_or_default())
    }
}

/// How a component gets started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Start {
    /// Donburi starts it with the environment and stops it when switching away. Do not also
    /// start it from the compositor's config, or it will run twice.
    Session,
    /// Nothing starts it in advance. It runs when used, for example from a keybind.
    OnDemand,
    /// The compositor's own config starts it (Hyprland `exec-once`, niri `spawn-at-startup`,
    /// Sway `exec`). Donburi cannot turn these off by itself, so prefer `session`.
    Compositor,
}

/// A package source, used as a key wherever package names are listed.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Distro {
    /// Arch Linux and derivatives such as CachyOS and EndeavourOS, official repositories.
    Arch,
    /// The Arch User Repository. Used on Arch systems only when `arch` is not given.
    Aur,
    /// Debian.
    Debian,
    /// Ubuntu and derivatives. `debian` names are not reused, so list both.
    Ubuntu,
    /// Fedora.
    Fedora,
    /// openSUSE.
    Opensuse,
    /// Void Linux.
    Void,
    /// Gentoo, as `category/name`.
    Gentoo,
    /// Nixpkgs attribute names, for Nix and NixOS.
    Nix,
    /// Alpine Linux and postmarketOS.
    Alpine,
}

/// Package names per distribution, for example `{ arch = ["ttf-inter"], fedora = ["rsms-inter-fonts"] }`.
///
/// Leave a distribution out when you do not know its package name. Donburi then tells the user
/// that it has no package for them. Never guess a name.
pub type Packages = BTreeMap<Distro, Vec<String>>;

/// A range of tool versions: one or more comparisons separated by commas, all of which must
/// hold. Operators are `>=`, `>`, `<=`, `<` and `=`. Example: `">=0.55, <0.57"`.
///
/// Versions are compared number by number, so `26.04` and `0.57.2` both work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct Versions(Vec<(Op, Vec<u64>)>, String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Ge,
    Gt,
    Le,
    Lt,
    Eq,
}

fn numbers(text: &str) -> Option<Vec<u64>> {
    let mut parts = text
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    while parts.last() == Some(&0) {
        parts.pop();
    }
    Some(parts)
}

impl Versions {
    /// Whether a dotted version such as `0.57.2` is in this range. `None` if it cannot be read.
    pub fn contains(&self, version: &str) -> Option<bool> {
        let version = numbers(version)?;
        Some(self.0.iter().all(|(op, bound)| match op {
            Op::Ge => version >= *bound,
            Op::Gt => version > *bound,
            Op::Le => version <= *bound,
            Op::Lt => version < *bound,
            Op::Eq => version == *bound,
        }))
    }
}

impl FromStr for Versions {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let parse = |part: &str| {
            let part = part.trim();
            let ops = [
                (">=", Op::Ge),
                ("<=", Op::Le),
                (">", Op::Gt),
                ("<", Op::Lt),
                ("=", Op::Eq),
            ];
            let (op, rest) = ops
                .iter()
                .find_map(|(s, op)| part.strip_prefix(s).map(|r| (*op, r)))?;
            Some((op, numbers(rest.trim())?))
        };
        let bounds = text.split(',').map(parse).collect::<Option<Vec<_>>>();
        bounds.map(|b| Versions(b, text.to_owned())).ok_or_else(|| {
            format!("`{text}` is not a version range; write it like \">=0.55, <0.57\"")
        })
    }
}

impl TryFrom<String> for Versions {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<Versions> for String {
    fn from(v: Versions) -> String {
        v.1
    }
}

impl fmt::Display for Versions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_ranges() {
        let v: Versions = ">=0.55, <0.57".parse().unwrap();
        assert_eq!(v.contains("0.55"), Some(true));
        assert_eq!(v.contains("0.56.9"), Some(true));
        assert_eq!(v.contains("0.57.0"), Some(false));
        assert_eq!(v.contains("0.9"), Some(false));
        assert_eq!(v.contains("git"), None);
        assert_eq!(
            "=1.0".parse::<Versions>().unwrap().contains("1.0.0"),
            Some(true)
        );
        for bad in ["", "0.55", ">=x", ">=1,"] {
            assert!(bad.parse::<Versions>().is_err(), "{bad}");
        }
    }
}
