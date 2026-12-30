//! Looks for private details before a package is shared, and takes metadata out of pictures.
//!
//! This catches common leaks. It cannot catch everything, so export also shows what it will
//! contain and what could not be searched.

use std::{fmt, fs, path::Path, sync::LazyLock};

use regex::Regex;

use crate::{
    archive,
    store::{Doing, Result},
};

/// Something that looks private.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub file: String,
    pub line: usize,
    pub what: &'static str,
    /// The text found. Shortened if it is a secret.
    pub text: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}: {}",
            self.file, self.line, self.what, self.text
        )
    }
}

/// What a search found.
#[derive(Debug, Default)]
pub struct Search {
    pub findings: Vec<Finding>,
    /// Files that are not text, so could not be searched.
    pub unread: Vec<String>,
}

/// Names that point to the person or computer.
#[derive(Debug, Clone, Default)]
pub struct Identity {
    names: Vec<(String, &'static str)>,
}

impl Identity {
    /// The current user and computer.
    pub fn current() -> Self {
        let user = std::env::var("USER").unwrap_or_default();
        let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
        let accounts = fs::read_to_string("/etc/passwd").unwrap_or_default();
        let full = accounts
            .lines()
            .map(|l| l.split(':').collect::<Vec<_>>())
            .find(|f| f.first() == Some(&user.as_str()))
            .and_then(|f| f.get(4)?.split(',').next().map(str::to_owned))
            .unwrap_or_default();
        Self::new(&user, host.trim(), &full)
    }

    pub fn new(user: &str, host: &str, full: &str) -> Self {
        // These say nothing about anyone, and are in many configs.
        const COMMON: [&str; 12] = [
            "user",
            "root",
            "admin",
            "localhost",
            "linux",
            "arch",
            "archlinux",
            "cachyos",
            "fedora",
            "debian",
            "ubuntu",
            "nixos",
        ];
        let names = [
            (user, "your username"),
            (host, "your computer's name"),
            (full, "your name"),
        ];
        let names = names
            .into_iter()
            .filter(|(n, _)| n.len() >= 3 && !COMMON.contains(&n.to_lowercase().as_str()))
            .map(|(n, what)| (n.to_owned(), what))
            .collect();
        Identity { names }
    }

    /// Leaves out names the author has chosen to publish.
    pub fn except(mut self, public: &[&str]) -> Self {
        self.names
            .retain(|(n, _)| !public.iter().any(|p| p.eq_ignore_ascii_case(n)));
        self
    }
}

struct Rule {
    what: &'static str,
    pattern: Regex,
    secret: bool,
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let rule = |what, pattern: &str, secret| Rule {
        what,
        pattern: Regex::new(pattern).expect("tested"),
        secret,
    };
    vec![
        rule("private key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----", false),
        rule(
            "access token",
            r"\b(gh[pousr]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|glpat-[\w-]{16,}|sk-[\w-]{20,}|xox[abprs]-[\w-]{10,}|AKIA[0-9A-Z]{16}|AIza[\w-]{30,}|eyJ[\w-]{10,}\.eyJ[\w-]{10,})",
            true,
        ),
        rule(
            "password or key",
            r#"(?i)\b[\w-]*(api[_-]?key|token|secret|passw(or)?d|app_?id)["']?\s*[:=]\s*["']?[\w./+-]*\d[\w./+-]*"#,
            true,
        ),
        rule("home folder", r"/home/[\w.-]+", false),
        rule(
            "email address",
            r"[\w.%+-]+@[\w-]+(\.[\w-]+)*\.[A-Za-z]{2,}",
            false,
        ),
        rule(
            "location",
            r#"(?i)\b(lat|latitude|lon|lng|longitude)\b["']?\s*[:=]?\s*["']?-?\d{1,3}\.\d+"#,
            false,
        ),
        rule(
            "location",
            r"(?i)(location|geo|sunset|gammastep|redshift|weather).*-?\d{1,3}\.\d{2,}\s*[:,]\s*-?\d{1,3}\.\d{2,}",
            false,
        ),
        rule(
            "device address",
            r"(?i)\b([0-9a-f]{2}:){5}[0-9a-f]{2}\b",
            false,
        ),
        rule(
            "Wi-Fi name",
            r#"(?i)\bssid\b["']?\s*[:=]\s*["']?\w+"#,
            false,
        ),
    ]
});

/// Whether something that looks like an email address is not one.
fn not_an_address(text: &str) -> bool {
    let end = text.rsplit('.').next().unwrap_or_default().to_lowercase();
    [
        "png", "jpg", "jpeg", "svg", "webp", "gif", "service", "socket", "timer", "target",
    ]
    .contains(&end.as_str())
        || text.ends_with("@example.com")
        || text.starts_with("git@")
}

fn has_word(text: &str, word: &str) -> bool {
    let (text, word) = (text.to_lowercase(), word.to_lowercase());
    text.match_indices(&word).any(|(n, _)| {
        let edge = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
        edge(text[..n].chars().next_back()) && edge(text[n + word.len()..].chars().next())
    })
}

/// Searches every file in a folder. `keys` are config keys that adapters say are private.
pub fn search(dir: &Path, who: &Identity, keys: &[String]) -> Result<Search> {
    let mut out = Search::default();
    for path in archive::files(dir)? {
        let file = path.display().to_string();
        let mut add = |line, what, text: &str| {
            let finding = Finding {
                file: file.clone(),
                line,
                what,
                text: text.chars().take(80).collect(),
            };
            if !out.findings.contains(&finding) {
                out.findings.push(finding);
            }
        };
        for (name, what) in who.names.iter().filter(|(n, _)| has_word(&file, n)) {
            add(0, what, name);
        }
        let full = dir.join(&path);
        if full.is_symlink() {
            continue;
        }
        let Ok(text) = String::from_utf8(fs::read(&full).doing("read", &full)?) else {
            out.unread.push(file);
            continue;
        };
        for (n, line) in text.lines().enumerate().map(|(n, l)| (n + 1, l)) {
            for rule in RULES.iter() {
                for found in rule.pattern.find_iter(line).map(|m| m.as_str()) {
                    if rule.what == "email address" && not_an_address(found) {
                        continue;
                    }
                    if rule.secret {
                        let start: String = found.chars().take(12).collect();
                        add(n, rule.what, &format!("{start}…"));
                    } else {
                        add(n, rule.what, found);
                    }
                }
            }
            for (name, what) in who.names.iter().filter(|(name, _)| has_word(line, name)) {
                add(n, what, name);
            }
            for key in keys {
                let rest = line
                    .trim_start()
                    .trim_start_matches(['"', '\''])
                    .strip_prefix(key.as_str());
                if rest.is_some_and(|r| {
                    r.trim_start_matches(['"', '\'', ' '])
                        .starts_with([':', '='])
                }) {
                    add(n, "often personal", line.trim());
                }
            }
        }
    }
    Ok(out)
}

/// Takes dates, places, camera details and comments out of PNG, JPEG and WebP pictures without
/// changing the picture. Returns `None` if there was nothing to remove or it is another format.
pub fn without_metadata(data: &[u8]) -> Option<Vec<u8>> {
    let out = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(data)
    } else if data.starts_with(b"\xff\xd8") {
        jpeg(data)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        webp(data)
    } else {
        None
    }?;
    (out.len() < data.len()).then_some(out)
}

fn png(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = data[..8].to_vec();
    let mut at = 8;
    while at < data.len() {
        let size = u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize;
        let end = at.checked_add(size)?.checked_add(12)?;
        let chunk = data.get(at..end)?;
        if ![&b"tEXt"[..], b"zTXt", b"iTXt", b"eXIf", b"tIME"].contains(&&chunk[4..8]) {
            out.extend_from_slice(chunk);
        }
        at = end;
        if &chunk[4..8] == b"IEND" {
            break; // anything after the end is not picture
        }
    }
    Some(out)
}

fn jpeg(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = data[..2].to_vec();
    let mut at = 2;
    loop {
        let (mark, kind) = (*data.get(at)?, *data.get(at + 1)?);
        if mark != 0xff {
            return None;
        }
        if kind == 0xda {
            out.extend_from_slice(&data[at..]); // the picture itself, to the end
            return Some(out);
        }
        let size = u16::from_be_bytes(data.get(at + 2..at + 4)?.try_into().ok()?) as usize;
        let part = data.get(at..at + 2 + size)?;
        // APP1 is Exif and XMP, APP13 is Photoshop, FE is a comment. APP2 holds colours: keep it.
        if ![0xe1, 0xed, 0xfe].contains(&kind) {
            out.extend_from_slice(part);
        }
        at += 2 + size;
    }
}

fn webp(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = data[..12].to_vec();
    let mut at = 12;
    while at < data.len() {
        let size = u32::from_le_bytes(data.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        let end = at
            .checked_add(8)?
            .checked_add(size)?
            .checked_add(size % 2)?;
        let chunk = data.get(at..end)?;
        match &chunk[..4] {
            b"EXIF" | b"XMP " => {}
            b"VP8X" => {
                let start = out.len();
                out.extend_from_slice(chunk);
                *out.get_mut(start + 8)? &= !0b0000_1100; // no longer has Exif or XMP
            }
            _ => out.extend_from_slice(chunk),
        }
        at = end;
    }
    let size = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Temp;

    fn found(text: &str) -> Vec<&'static str> {
        let t = Temp::new(&std::env::temp_dir()).unwrap();
        fs::write(t.path().join("f"), text).unwrap();
        let who = Identity::new("samvimes", "watchtower", "Sam Vimes");
        search(t.path(), &who, &["city".into()])
            .unwrap()
            .findings
            .iter()
            .map(|f| f.what)
            .collect()
    }

    #[test]
    fn private_details_are_found() {
        for (text, what) in [
            ("path = /home/other/x", "home folder"),
            ("hello SamVimes!", "your username"),
            ("title Watchtower", "your computer's name"),
            ("by sam vimes", "your name"),
            ("mail me@mail.co.uk", "email address"),
            ("ghp_abcdefghijklmnopqrstuvwxyz0123456789", "access token"),
            ("\"api_key\": \"a1b2c3d4e5f6\"", "password or key"),
            ("OPENWEATHER_API_KEY=a1b2c3", "password or key"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----", "private key"),
            ("latitude = 51.5", "location"),
            (
                "wlsunset -l 51.50 -L -0.12 # location 51.50, -0.12",
                "location",
            ),
            ("  \"city\": \"Ankh\"", "often personal"),
            ("bt AA:BB:CC:00:11:22", "device address"),
            ("ssid = Home", "Wi-Fi name"),
        ] {
            assert!(found(text).contains(&what), "{text}: {:?}", found(text));
        }
    }

    #[test]
    fn ordinary_config_is_not_reported() {
        for text in [
            "bezier = ease, 0.05, 0.9, 0.1, 1.05",
            "icon@2x.png pipewire@1.service git@github.com me@example.com",
            "clock 12:30:45  color #aabbcc",
            "token: string",
            "spawn \"samvimesian\"",
            "~/.config/waybar capacity = 5",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }

    #[test]
    fn secrets_are_not_repeated_in_full() {
        let t = Temp::new(&std::env::temp_dir()).unwrap();
        fs::write(t.path().join("f"), "password = hunter2hunter2").unwrap();
        fs::write(t.path().join("g"), [0xff, 0xfe, 0]).unwrap();
        let s = search(t.path(), &Identity::default(), &[]).unwrap();
        assert!(!s.findings[0].text.contains("hunter2"));
        assert_eq!(s.unread, ["g"]);
    }

    #[test]
    fn published_names_are_allowed() {
        let who = Identity::new("sam", "tower", "").except(&["Sam"]);
        assert_eq!(who.names, [("tower".to_owned(), "your computer's name")]);
    }

    #[test]
    fn pictures_lose_their_metadata_and_nothing_else() {
        let chunk = |kind: &[u8], data: &[u8]| {
            [&(data.len() as u32).to_be_bytes(), kind, data, b"crc!"].concat()
        };
        let start = b"\x89PNG\r\n\x1a\n";
        let (head, text, end) = (
            chunk(b"IHDR", b"h"),
            chunk(b"tEXt", b"secret"),
            chunk(b"IEND", b""),
        );
        let dirty = [&start[..], &head, &text, &end, b"trailing"].concat();
        let clean = [&start[..], &head, &end].concat();
        assert_eq!(without_metadata(&dirty), Some(clean.clone()));
        assert_eq!(without_metadata(&clean), None);

        let part = |kind: u8, data: &[u8]| {
            [
                &[0xff, kind][..],
                &(data.len() as u16 + 2).to_be_bytes(),
                data,
            ]
            .concat()
        };
        let rest = b"\xff\xda\x00\x02picture\xff\xd9";
        let dirty = [
            &b"\xff\xd8"[..],
            &part(0xe0, b"JFIF"),
            &part(0xe1, b"Exif gps"),
            rest,
        ]
        .concat();
        assert_eq!(
            without_metadata(&dirty),
            Some([&b"\xff\xd8"[..], &part(0xe0, b"JFIF"), rest].concat())
        );

        let riff = |body: &[u8]| {
            [
                &b"RIFF"[..],
                &(body.len() as u32 + 4).to_le_bytes(),
                b"WEBP",
                body,
            ]
            .concat()
        };
        let chunk =
            |kind: &[u8], data: &[u8]| [kind, &(data.len() as u32).to_le_bytes(), data].concat();
        let dirty = riff(
            &[
                chunk(b"VP8X", b"\x0c\0\0\0"),
                chunk(b"VP8 ", b"pict"),
                chunk(b"EXIF", b"gps!"),
            ]
            .concat(),
        );
        let clean = riff(&[chunk(b"VP8X", b"\x00\0\0\0"), chunk(b"VP8 ", b"pict")].concat());
        assert_eq!(without_metadata(&dirty), Some(clean));
        for cut in 0..dirty.len() {
            let _ = without_metadata(&dirty[..cut]); // damaged files must not panic
        }
    }
}
