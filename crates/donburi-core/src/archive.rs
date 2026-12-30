//! `.rice` files: a package folder as a tar archive compressed with Zstandard.
//!
//! The same package always gives the same bytes: entries are sorted and carry no dates or
//! owners. `SHA256SUMS` lists every file, so damage and tampering in transit are noticed. It
//! does not prove who made the archive.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Component, Path, PathBuf},
};

use sha2::{Digest, Sha256};
use tar::{Archive, Builder, EntryType, Header};

use crate::store::{Doing, Error, Result};

const SUMS: &str = "SHA256SUMS";
/// Most that an archive may unpack to, so that a small file cannot fill the disk.
const MAX_BYTES: u64 = 4 << 30;
const MAX_ENTRIES: usize = 100_000;

/// Every file and link in a folder, relative to it and sorted. Folders are left out.
pub(crate) fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
        for entry in fs::read_dir(dir).doing("read", dir)? {
            let path = entry.doing("read", dir)?.path();
            if path.is_dir() && !path.is_symlink() {
                walk(&path, root, out)?;
            } else {
                out.push(path.strip_prefix(root).expect("it is inside").to_owned());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn sum(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path).doing("read", path)?, &mut hash).doing("read", path)?;
    Ok(hash.finalize().iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    }))
}

/// Packs a folder. The file appears under its name only when it is complete.
pub fn pack(dir: &Path, to: &Path) -> Result<()> {
    let files = files(dir)?;
    let mut sums = String::new();
    for file in files
        .iter()
        .filter(|f| !dir.join(f).is_symlink() && *f != Path::new(SUMS))
    {
        let _ = writeln!(sums, "{}  {}", sum(&dir.join(file))?, file.display());
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let written = (|| {
        let out = BufWriter::new(File::create(&part)?);
        let mut tar = Builder::new(zstd::Encoder::new(out, 12)?);
        let mut add = |name: &Path,
                       kind: EntryType,
                       mode: u32,
                       size: u64,
                       data: &mut dyn Read,
                       link: Option<&Path>| {
            let mut header = Header::new_gnu();
            header.set_entry_type(kind);
            header.set_mode(mode);
            header.set_size(size);
            header.set_mtime(0);
            match link {
                Some(link) => tar.append_link(&mut header, name, link),
                None => tar.append_data(&mut header, name, data),
            }
        };
        add(
            Path::new(SUMS),
            EntryType::Regular,
            0o644,
            sums.len() as u64,
            &mut sums.as_bytes(),
            None,
        )?;
        for file in files.iter().filter(|f| *f != Path::new(SUMS)) {
            let path = dir.join(file);
            let meta = path.symlink_metadata()?;
            if meta.is_symlink() {
                add(
                    file,
                    EntryType::Symlink,
                    0o777,
                    0,
                    &mut io::empty(),
                    Some(&fs::read_link(&path)?),
                )?;
            } else {
                let mode = if meta.permissions().mode() & 0o100 == 0 {
                    0o644
                } else {
                    0o755
                };
                add(
                    file,
                    EntryType::Regular,
                    mode,
                    meta.len(),
                    &mut File::open(&path)?,
                    None,
                )?;
            }
        }
        let mut out = tar.into_inner()?.finish()?;
        out.flush()?;
        out.get_ref().sync_all()?;
        fs::rename(&part, to)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written.doing("write", to)
}

/// Unpacks an archive made by anyone into a new folder. Nothing can land outside it: only plain
/// paths are accepted, and links are made last so that no file is written through one.
pub fn unpack(from: &Path, to: &Path) -> Result<()> {
    let bad = |what: &str, path: &Path| {
        Error::new(format!(
            "the archive is not safe to open: {what} {}",
            path.display()
        ))
    };
    let file = File::open(from).doing("open", from)?;
    let reader = zstd::Decoder::new(BufReader::new(file)).doing("read", from)?;
    fs::create_dir_all(to).doing("create", to)?;
    let mut archive = Archive::new(reader.take(MAX_BYTES));
    let mut links = Vec::new();
    let broken = |e: io::Error| {
        Error::new(format!(
            "{} is not a .rice file, or is damaged: {e}",
            from.display()
        ))
    };
    for (n, entry) in archive.entries().map_err(broken)?.enumerate() {
        let mut entry = entry.map_err(broken)?;
        let path = entry.path().map_err(broken)?.into_owned();
        if n >= MAX_ENTRIES {
            return Err(bad("it has too many files, at", &path));
        }
        if path.as_os_str().is_empty()
            || !path.components().all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(bad("a path leads outside it,", &path));
        }
        let target = to.join(&path);
        let parent = target.parent().expect("it is inside a folder");
        match entry.header().entry_type() {
            EntryType::Directory => fs::create_dir_all(&target).doing("create", &target)?,
            EntryType::Regular => {
                fs::create_dir_all(parent).doing("create", parent)?;
                let mut out = File::create_new(&target).doing("create", &target)?;
                io::copy(&mut entry, &mut out).map_err(broken)?;
                let mode = if entry.header().mode().unwrap_or(0) & 0o100 == 0 {
                    0o644
                } else {
                    0o755
                };
                out.set_permissions(fs::Permissions::from_mode(mode))
                    .doing("write", &target)?;
            }
            EntryType::Symlink => {
                let link = entry
                    .link_name()
                    .map_err(broken)?
                    .ok_or_else(|| bad("a link leads nowhere,", &path))?;
                links.push((target, link.into_owned()));
            }
            _ => return Err(bad("it has something other than files and links,", &path)),
        }
    }
    for (target, link) in links {
        let parent = target.parent().expect("it is inside a folder");
        // A link made just before could have replaced a folder on the way.
        let real = |p: &Path| p.canonicalize().ok();
        fs::create_dir_all(parent).doing("create", parent)?;
        if link.is_absolute()
            || !real(parent)
                .zip(real(to))
                .is_some_and(|(p, root)| p.starts_with(root))
        {
            return Err(bad("a link leads outside it,", &target));
        }
        symlink(link, &target).doing("create", &target)?;
    }
    verify(to)
}

/// Compares every file with `SHA256SUMS`, and removes the list.
fn verify(dir: &Path) -> Result<()> {
    let list = dir.join(SUMS);
    let text = fs::read_to_string(&list)
        .map_err(|_| Error::new("the archive has no list of checksums"))?;
    let mut wanted: BTreeMap<PathBuf, &str> = text
        .lines()
        .filter_map(|l| l.split_once("  "))
        .map(|(sum, file)| (file.into(), sum))
        .collect();
    fs::remove_file(&list).doing("remove", &list)?;
    for file in files(dir)?
        .into_iter()
        .filter(|f| !dir.join(f).is_symlink())
    {
        if wanted.remove(&file) != Some(sum(&dir.join(&file))?.as_str()) {
            return Err(Error::new(format!(
                "{} does not match its checksum. The archive is damaged or was changed",
                file.display()
            )));
        }
    }
    match wanted.keys().next() {
        Some(file) => Err(Error::new(format!(
            "{} is missing from the archive",
            file.display()
        ))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Temp;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn a_package_survives_the_round_trip_and_packs_the_same_twice() {
        let t = Temp::new(&std::env::temp_dir()).unwrap();
        let from = t.path().join("from");
        write(&from.join("a/deep/file"), "one");
        write(&from.join("run.sh"), "two");
        fs::set_permissions(from.join("run.sh"), fs::Permissions::from_mode(0o700)).unwrap();
        symlink("a/deep/file", from.join("link")).unwrap();
        let long = "long".repeat(40);
        write(&from.join(&long), "three");
        let (one, two, to) = (
            t.path().join("1.rice"),
            t.path().join("2.rice"),
            t.path().join("to"),
        );
        pack(&from, &one).unwrap();
        pack(&from, &two).unwrap();
        assert_eq!(fs::read(&one).unwrap(), fs::read(&two).unwrap());
        unpack(&one, &to).unwrap();
        assert_eq!(files(&from).unwrap(), files(&to).unwrap());
        assert_eq!(fs::read_to_string(to.join("link")).unwrap(), "one");
        assert_eq!(
            fs::metadata(to.join("run.sh"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
    }

    /// Builds an archive that `pack` never would.
    fn hostile(t: &Temp, entries: &[(&str, EntryType, &str)]) -> Result<()> {
        let path = t.path().join("bad.rice");
        let mut tar = Builder::new(zstd::Encoder::new(File::create(&path).unwrap(), 1).unwrap());
        for (name, kind, data) in entries {
            let mut h = Header::new_gnu();
            h.set_entry_type(*kind);
            h.set_mode(0o644);
            h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            let body = if *kind == EntryType::Regular {
                *data
            } else {
                ""
            };
            if body.is_empty() {
                h.as_old_mut().linkname[..data.len()].copy_from_slice(data.as_bytes());
            }
            h.set_size(body.len() as u64);
            h.set_cksum();
            tar.append(&h, body.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let to = t.path().join("out/inner");
        let result = unpack(&path, &to);
        assert!(!t.path().join("out/escaped").exists() && !t.path().join("escaped").exists());
        let _ = fs::remove_dir_all(t.path().join("out"));
        result
    }

    #[test]
    fn hostile_archives_are_refused() {
        use EntryType::{Fifo, Link, Regular, Symlink};
        let t = Temp::new(&std::env::temp_dir()).unwrap();
        for (entries, wanted) in [
            (vec![("../escaped", Regular, "x")], "outside"),
            (vec![("/tmp/escaped", Regular, "x")], "outside"),
            (vec![("a", Symlink, "/etc")], "outside"),
            (vec![("a", Symlink, ".."), ("a/escaped", Regular, "x")], ""),
            (vec![("a", Symlink, "../.."), ("a/b", Symlink, "x")], ""),
            (vec![("a", Link, "/etc/passwd")], "other than files"),
            (vec![("a", Fifo, "")], "other than files"),
            (
                vec![("a", Regular, "x"), ("a", Regular, "y")],
                "cannot create",
            ),
            (vec![("a", Regular, "x")], "no list of checksums"),
            (
                vec![(SUMS, Regular, "00  a\n"), ("a", Regular, "x")],
                "does not match",
            ),
            (vec![(SUMS, Regular, "00  gone\n")], "missing"),
        ] {
            let error = hostile(&t, &entries)
                .expect_err("it was accepted")
                .to_string();
            assert!(error.contains(wanted), "{error}");
        }
        let path = t.path().join("text.rice");
        fs::write(&path, "not an archive").unwrap();
        assert!(unpack(&path, &t.path().join("x")).is_err());
    }
}
