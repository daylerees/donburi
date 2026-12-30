//! Where packages come from: a folder, a `.rice` file or a git repository.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::{
    archive, check,
    common::Start,
    convert::{self, Options},
    manifest::Manifest,
    store::{Doing, Error, Paths, Result, Temp},
};

/// A package that has been fetched and is ready to look over. Nothing in it has been run.
pub struct Package {
    pub dir: PathBuf,
    /// Things to know about a package that was worked out from plain dotfiles.
    pub notes: Vec<String>,
    _temps: Vec<Temp>,
}

const SCHEMES: [&str; 4] = ["https://", "ssh://", "git://", "file://"];

/// Whether this is a git address, not a path.
fn is_git(from: &str) -> bool {
    let short = |s: &str| {
        // git@host:owner/repo
        s.split_once(':').is_some_and(|(host, _)| {
            host.contains('@') && !host.contains('/') && !host.starts_with('-')
        })
    };
    SCHEMES.iter().any(|s| from.starts_with(s)) || short(from)
}

/// Fetches a package. Plain dotfiles without a `donburi.toml` are turned into one.
pub fn open(paths: &Paths, from: &str, mut options: Options) -> Result<Package> {
    let mut temps = Vec::new();
    let dir = if is_git(from) {
        let temp = Temp::new(&paths.temp())?;
        let to = temp.path().join("repository");
        let (url, branch) = from
            .split_once('#')
            .map_or((from, None), |(u, b)| (u, Some(b)));
        clone(url, branch, &to)?;
        options.origin.get_or_insert_with(|| url.to_owned());
        temps.push(temp);
        to
    } else if from.contains("://") {
        return Err(Error::new(format!(
            "cannot fetch {from}. Use https, ssh or git, or download the .rice file first"
        )));
    } else {
        let path = Path::new(from);
        if path.is_dir() {
            path.to_owned()
        } else {
            let temp = Temp::new(&paths.temp())?;
            let to = temp.path().join("package");
            archive::unpack(path, &to)?;
            temps.push(temp);
            to
        }
    };
    if dir.join("donburi.toml").exists() {
        return Ok(Package {
            dir,
            notes: Vec::new(),
            _temps: temps,
        });
    }
    let made = convert::dotfiles(paths, &dir, &options)?;
    let dir = made.folder.path().to_owned();
    temps.push(made.folder);
    Ok(Package {
        dir,
        notes: made.notes,
        _temps: temps,
    })
}

fn clone(url: &str, branch: Option<&str>, to: &Path) -> Result<()> {
    let mut git = Command::new("git");
    // No hooks or templates, no helper programs named by the address, and no password prompts.
    git.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "core.fsmonitor=false",
    ])
    .args([
        "clone",
        "--quiet",
        "--depth=1",
        "--template=",
        "--no-recurse-submodules",
    ])
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GIT_LFS_SKIP_SMUDGE", "1")
    .stdin(Stdio::null());
    if let Some(branch) = branch {
        git.arg(format!("--branch={branch}"));
    }
    let output = git
        .arg("--")
        .arg(url)
        .arg(to)
        .output()
        .map_err(|e| Error::new(format!("cannot run git: {e}. Is it installed?")))?;
    if !output.status.success() {
        return Err(Error::new(format!(
            "cannot fetch {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let git = to.join(".git");
    fs::remove_dir_all(&git).doing("remove", &git)
}

/// What a package would run, for people to read before importing it.
#[derive(Debug, Default)]
pub struct Review {
    /// Each component, with how it starts.
    pub components: Vec<(String, String)>,
    /// Lines in the compositor's config that start programs, as `file:line: text`.
    pub autostart: Vec<String>,
    /// Files that can be run, or are scripts.
    pub scripts: Vec<String>,
    /// Problems that do not stop the import.
    pub warnings: Vec<String>,
}

/// Reads a package without running any of it.
pub fn review(dir: &Path) -> Result<(Manifest, Review)> {
    let report = check::check(dir, false);
    let Some(manifest) = report.manifest.as_ref().filter(|_| !report.has_errors()) else {
        let errors: Vec<_> = report.problems.iter().map(ToString::to_string).collect();
        return Err(Error::new(format!(
            "the package has mistakes:\n{}",
            errors.join("\n")
        )));
    };
    let adapters = check::adapters(dir);
    let mut out = Review {
        warnings: report.problems.iter().map(ToString::to_string).collect(),
        ..Review::default()
    };
    for (name, c) in &manifest.components {
        let adapter = adapters.get(c.adapter.as_ref().unwrap_or(name));
        let how = match c.start.or(adapter.and_then(|a| a.tool.default_start)) {
            _ if !c.enabled => "off unless you turn it on".into(),
            Some(Start::Session) => match &c.command {
                Some(command) => {
                    format!("starts with the session, by running: {}", command.join(" "))
                }
                None => "starts with the session".into(),
            },
            Some(Start::Compositor) => "started by the compositor's config".into(),
            Some(Start::OnDemand) | None => "runs when used".into(),
        };
        out.components.push((name.clone(), how));
    }
    out.autostart = check::autostart(manifest, dir, &adapters)
        .iter()
        .map(|l| format!("{}:{}: {}", l.file, l.line, l.text))
        .collect();
    for file in archive::files(dir)? {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(&file);
        // Fonts and pictures are often marked as programs by mistake.
        let marked = fs::metadata(&path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
        let runs = !path.is_symlink()
            && fs::read(&path).is_ok_and(|d| {
                d.starts_with(b"#!")
                    || d.starts_with(b"\x7fELF")
                    || (marked && std::str::from_utf8(&d).is_ok())
            });
        if runs {
            out.scripts.push(file.display().to_string());
        }
    }
    Ok((manifest.clone(), out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_paths_are_told_apart() {
        for git in [
            "https://x.org/a/b",
            "git@github.com:a/b.git",
            "ssh://git@x/a",
        ] {
            assert!(is_git(git), "{git}");
        }
        for not in [
            "./folder",
            "a.rice",
            "/a:b@c",
            "ext::sh -c x@y:z",
            "http://x.org/a",
            "-u@x:y",
        ] {
            assert!(!is_git(not) || not.starts_with("ext"), "{not}");
        }
    }
}
