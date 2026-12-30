//! Which programs an environment needs, and how to install them on this distribution.

use std::fs;

use crate::{
    check,
    common::{Distro, Packages},
    session::on_path,
    store::{Env, Error, Result},
};

/// Something the environment needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub name: String,
    pub reason: String,
    /// Package names here, and whether they come from the AUR. `None` if nobody has listed any.
    pub packages: Option<(Vec<String>, bool)>,
}

/// What is needed, sorted by whether it is here.
#[derive(Debug, Default)]
pub struct Needs {
    /// Programs that are not installed.
    pub missing: Vec<Need>,
    /// Fonts, themes and the like, which Donburi cannot look for.
    pub unknown: Vec<Need>,
    /// Lines of the compositor's config that start something Donburi has no adapter for.
    pub others: Vec<String>,
}

impl Needs {
    /// Commands that install everything with a known package.
    pub fn commands(&self, distro: Distro) -> Vec<String> {
        let mut out = Vec::new();
        for aur in [false, true] {
            let mut names: Vec<&str> = self
                .missing
                .iter()
                .chain(&self.unknown)
                .filter_map(|n| n.packages.as_ref())
                .filter(|(_, from_aur)| *from_aur == aur)
                .flat_map(|(names, _)| names.iter().map(String::as_str))
                .collect();
            names.sort_unstable();
            names.dedup();
            if !names.is_empty() {
                out.push(install(if aur { Distro::Aur } else { distro }, &names));
            }
        }
        out
    }
}

fn install(distro: Distro, names: &[&str]) -> String {
    let start = match distro {
        Distro::Arch => "sudo pacman -S --needed",
        Distro::Aur => "paru -S --needed",
        Distro::Debian | Distro::Ubuntu => "sudo apt install",
        Distro::Fedora => "sudo dnf install",
        Distro::Opensuse => "sudo zypper install",
        Distro::Void => "sudo xbps-install -S",
        Distro::Gentoo => "sudo emerge --ask --noreplace",
        Distro::Alpine => "sudo apk add",
        Distro::Nix => {
            let names: Vec<_> = names.iter().map(|n| format!("nixpkgs#{n}")).collect();
            return format!("nix profile install {}", names.join(" "));
        }
    };
    format!("{start} {}", names.join(" "))
}

/// This computer's distribution, or the one it is made from.
pub fn distro() -> Option<Distro> {
    from_os_release(&fs::read_to_string("/etc/os-release").ok()?)
}

fn from_os_release(text: &str) -> Option<Distro> {
    let value = |key: &str| {
        let line = text
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))?;
        Some(line.trim_matches(['"', '\'']).to_owned())
    };
    let ids = [value("ID"), value("ID_LIKE")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    ids.split_whitespace().find_map(|id| {
        Some(match id {
            "arch" | "archlinux" => Distro::Arch,
            "ubuntu" => Distro::Ubuntu,
            "debian" => Distro::Debian,
            "fedora" => Distro::Fedora,
            "opensuse" | "suse" => Distro::Opensuse,
            "void" => Distro::Void,
            "gentoo" => Distro::Gentoo,
            "nixos" => Distro::Nix,
            "alpine" | "postmarketos" => Distro::Alpine,
            _ if id.starts_with("opensuse-") => Distro::Opensuse,
            _ => return None,
        })
    })
}

fn names(packages: &Packages, distro: Distro) -> Option<(Vec<String>, bool)> {
    let from = |d, aur| packages.get(&d).map(|names| (names.clone(), aur));
    from(distro, false).or_else(|| (distro == Distro::Arch).then(|| from(Distro::Aur, true))?)
}

/// What an environment needs, leaving out components that are off.
pub fn needs(env: &Env, distro: Distro) -> Result<Needs> {
    let adapters = check::adapters(&env.dir.join("package"));
    let manifest = env.effective();
    let mut out = Needs::default();
    let parts = manifest
        .components
        .iter()
        .filter(|(_, c)| c.enabled)
        .map(|(k, c)| c.adapter.as_ref().unwrap_or(k));
    for id in std::iter::once(&manifest.environment.compositor).chain(parts) {
        let adapter = adapters
            .get(id)
            .ok_or_else(|| Error::new(format!("there is no adapter called `{id}`")))?;
        if !adapter.detect.binaries.iter().any(|b| on_path(b).is_some()) {
            out.missing.push(Need {
                name: adapter.tool.name.clone(),
                reason: adapter.tool.summary.clone(),
                packages: names(&adapter.packages, distro),
            });
        }
    }
    for (name, r) in &manifest.packages {
        let optional = if r.optional { " (optional)" } else { "" };
        out.unknown.push(Need {
            name: name.clone(),
            reason: format!("{}{optional}", r.reason),
            packages: names(&r.names, distro),
        });
    }
    let known: Vec<&String> = adapters.values().flat_map(|a| &a.detect.binaries).collect();
    out.others = check::autostart(&manifest, &env.dir.join("package"), &adapters)
        .into_iter()
        .filter(|l| !known.iter().any(|b| check::has_word(&l.text, b)))
        .map(|l| l.text)
        .collect();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distributions_and_their_children_are_known() {
        for (text, wanted) in [
            ("NAME=x\nID=cachyos\nID_LIKE=arch\n", Some(Distro::Arch)),
            (
                "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n",
                Some(Distro::Ubuntu),
            ),
            (
                "ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n",
                Some(Distro::Opensuse),
            ),
            (
                "ID=nobara\nID_LIKE=\"rhel centos fedora\"",
                Some(Distro::Fedora),
            ),
            ("ID=plan9\n", None),
        ] {
            assert_eq!(from_os_release(text), wanted, "{text}");
        }
    }

    #[test]
    fn aur_packages_are_kept_apart() {
        let need = |name: &str, aur| Need {
            name: name.into(),
            reason: String::new(),
            packages: Some((vec![name.into()], aur)),
        };
        let needs = Needs {
            missing: vec![need("niri", false), need("eww", true)],
            unknown: vec![need("font", false)],
            others: Vec::new(),
        };
        assert_eq!(
            needs.commands(Distro::Arch),
            ["sudo pacman -S --needed font niri", "paru -S --needed eww"]
        );
    }
}
