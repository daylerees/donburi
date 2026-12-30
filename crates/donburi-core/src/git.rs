//! Running git on other people's repositories, without running anything of theirs.

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

use crate::store::{Doing, Error, Result, Temp};

/// Git with no hooks, no helper programs named by an address, no password prompts, and no
/// waiting for ever.
pub(crate) fn git(dir: &Path) -> Command {
    let mut git = Command::new("git");
    git.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "http.lowSpeedLimit=500",
        "-c",
        "http.lowSpeedTime=30",
    ])
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GIT_LFS_SKIP_SMUDGE", "1")
    .current_dir(dir)
    .stdin(Stdio::null());
    git
}

/// Runs git and returns what it printed. `what` completes "cannot …" if it fails.
pub(crate) fn run(git: &mut Command, what: &str) -> Result<Vec<u8>> {
    let output = git
        .output()
        .map_err(|e| Error::new(format!("cannot run git: {e}. Is it installed?")))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(Error::new(format!("cannot {what}: {}", said.trim())))
}

/// The same, for output that is one line of text.
pub(crate) fn line(git: &mut Command, what: &str) -> Result<String> {
    let out = run(git, what)?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

/// Gets the newest files of a branch.
pub(crate) fn clone(url: &str, branch: Option<&str>, to: &Path) -> Result<()> {
    let mut git = git(Path::new("/"));
    git.args([
        "clone",
        "--quiet",
        "--depth=1",
        "--template=",
        "--no-recurse-submodules",
    ]);
    if let Some(branch) = branch {
        git.arg(format!("--branch={branch}"));
    }
    run(git.arg("--").arg(url).arg(to), &format!("fetch {url}"))?;
    let git = to.join(".git");
    fs::remove_dir_all(&git).doing("remove", &git)
}

/// Whether this is a full commit hash.
pub(crate) fn is_commit(text: &str) -> bool {
    [40, 64].contains(&text.len())
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Gets the files of one exact commit. With `as_stranger` the user's passwords and git settings
/// are not used, which shows whether everybody can get it.
pub(crate) fn commit(url: &str, commit: &str, to: &Path, as_stranger: bool) -> Result<()> {
    if !is_commit(commit) {
        return Err(Error::new(format!("`{commit}` is not a full commit hash")));
    }
    fs::create_dir_all(to).doing("create", to)?;
    let nobody = to.parent().filter(|_| as_stranger).map(Temp::new);
    let nobody = nobody.transpose()?;
    let git = || {
        let mut git = git(to);
        if let Some(home) = &nobody {
            git.env("HOME", home.path())
                .env("XDG_CONFIG_HOME", home.path())
                .env_remove("GIT_CONFIG_GLOBAL")
                .env("GIT_ASKPASS", "true")
                .args(["-c", "credential.helper="]);
        }
        git
    };
    let what = format!("fetch {url} at {}", &commit[..12]);
    let format = if commit.len() == 64 { "sha256" } else { "sha1" };
    let format = format!("--object-format={format}");
    run(
        git().args(["init", "--quiet", "--template=", &format]),
        &what,
    )?;
    run(
        git()
            .args([
                "fetch",
                "--quiet",
                "--depth=1",
                "--no-tags",
                "--no-recurse-submodules",
            ])
            .args(["--", url, commit]),
        &what,
    )?;
    let got = line(git().args(["rev-parse", "FETCH_HEAD^{commit}"]), &what)?;
    if got != commit {
        return Err(Error::new(format!(
            "{url} gave another commit than {commit}"
        )));
    }
    run(
        git().args(["checkout", "--quiet", "--detach", commit]),
        &what,
    )?;
    let git = to.join(".git");
    fs::remove_dir_all(&git).doing("remove", &git)
}
