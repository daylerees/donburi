//! Beginning a new package: from a few choices, or from an environment that is there already.
//!
//! The templates are in `starter/` at the top of the repository. `<<name>>` in them is filled in.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use image::{Rgb, RgbImage};
use include_dir::{Dir, include_dir};
use toml_edit::{Array, DocumentMut, value};

use crate::{
    adapter::{self, Display},
    convert::slug,
    details, export,
    manifest::ColorScheme,
    privacy::{self, Identity},
    session::on_path,
    store::{Doing, Env, Error, Result, Store, exists},
};

static TEMPLATES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../starter");

/// Something to choose. Programs have the id of their adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
}

const fn choice(id: &'static str, name: &'static str, about: &'static str) -> Choice {
    Choice { id, name, about }
}

/// For parts that can be left out.
pub const NONE: &str = "none";

pub const COMPOSITORS: &[Choice] = &[
    choice("niri", "niri", "Windows in a strip that scrolls sideways"),
    choice(
        "hyprland",
        "Hyprland",
        "Tiles windows, with smooth animations",
    ),
    choice("sway", "Sway", "Tiles windows, plain and steady"),
    choice("umbriel", "Umbriel", "A scrolling strip, tiles or stacks"),
    choice("mango", "Mango", "Tiles windows, with many layouts"),
    choice("labwc", "labwc", "Windows with title bars, to move freely"),
    choice("i3", "i3", "Tiles windows, on X11"),
];
pub const SHELLS: &[Choice] = &[
    choice("waybar", "Waybar", "A bar, styled with CSS"),
    choice(
        "quickshell",
        "Quickshell",
        "A small bar in QML, to build your own shell on",
    ),
    choice(
        "noctalia",
        "Noctalia",
        "A finished shell, with its own launcher and notifications",
    ),
    choice("ironbar", "Ironbar", "A bar with pop-ups, styled with CSS"),
    choice("polybar", "Polybar", "The usual bar for X11"),
    choice(NONE, "Nothing", "Only windows and wallpaper"),
];
/// Shapes of the Waybar bar.
pub const BARS: &[Choice] = &[
    choice("floating", "Floating", "Apart from the edges"),
    choice("islands", "Islands", "In three pieces"),
    choice("top", "Top", "Along the whole top"),
    choice("bottom", "Bottom", "Along the whole bottom"),
    choice("side", "Side", "Slim, down the left"),
];
pub const LAUNCHERS: &[Choice] = &[
    choice("fuzzel", "fuzzel", "Small and quick"),
    choice("rofi", "Rofi", "Apps, windows and commands"),
    choice("wofi", "Wofi", "Styled with CSS"),
];
pub const NOTIFICATIONS: &[Choice] = &[
    choice("mako", "mako", "Light and simple"),
    choice("dunst", "dunst", "Many settings"),
    choice("swaync", "SwayNC", "With a panel that keeps them"),
    choice(NONE, "None", "No notifications"),
];
pub const TERMINALS: &[Choice] = &[
    choice("kitty", "kitty", "Pictures, tabs and splits"),
    choice("foot", "foot", "Small and quick"),
    choice("alacritty", "Alacritty", "Simple and quick"),
    choice("ghostty", "Ghostty", "Quick, with tabs and splits"),
];
pub const FONTS: &[Choice] = &[
    choice("jetbrains-mono", "JetBrains Mono", "Like a terminal"),
    choice("inter", "Inter", "Plain and clear"),
];
/// Pictures Donburi can draw. [`Plan::picture`] is used instead if it is set.
pub const WALLPAPERS: &[Choice] = &[
    choice("hills", "Hills", "A sun behind hills"),
    choice("rings", "Rings", "Ripples from one corner"),
    choice("plain", "Plain", "Only the background colour"),
];

/// A set of colours that go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub id: &'static str,
    pub name: &'static str,
    pub scheme: ColorScheme,
    pub background: &'static str,
    pub surface: &'static str,
    /// Of words that matter less.
    pub dim: &'static str,
    pub text: &'static str,
    pub accent: &'static str,
    /// Black, red, green, yellow, blue, magenta, cyan and white of a terminal.
    pub terminal: [&'static str; 8],
}

impl Colors {
    /// Accents that suit it, its own first.
    pub fn accents(&self) -> Vec<&'static str> {
        let mut out = vec![self.accent];
        for c in &self.terminal[1..7] {
            if !out.contains(c) {
                out.push(c);
            }
        }
        out
    }
}

macro_rules! colors {
    ($($id:literal $name:literal $scheme:ident $bg:literal $surface:literal $dim:literal $text:literal $accent:literal $terminal:expr;)*) => {
        /// The first five are Donburi's own. The others are well-known sets.
        pub const COLORS: &[Colors] = &[$(Colors {
            id: $id,
            name: $name,
            scheme: ColorScheme::$scheme,
            background: $bg,
            surface: $surface,
            dim: $dim,
            text: $text,
            accent: $accent,
            terminal: $terminal,
        }),*];
    };
}

#[rustfmt::skip]
colors! {
    "nori" "Nori" Dark "#12161a" "#1d2329" "#58636d" "#dcdfd9" "#d8bd8a" ["#2a3138", "#d0766a", "#8fae7e", "#d8bd8a", "#7d9fc0", "#a98fb5", "#7fb0ab", "#c5c9c4"];
    "matcha" "Matcha" Light "#f2f4e6" "#e0e7cb" "#7c886a" "#29331f" "#567a32" ["#29331f", "#a8432f", "#4c7329", "#8a6410", "#33658a", "#80508a", "#2b7468", "#6d775e"];
    "yuzu" "Yuzu" Dark "#10201f" "#1b302e" "#5d7a76" "#eef0dc" "#f3c73b" ["#24403d", "#ea7a5b", "#9fc75a", "#f3c73b", "#6bb0c9", "#c793b8", "#64c2a8", "#d5d9c3"];
    "sakura" "Sakura" Light "#fdf3f4" "#f7dde2" "#96747d" "#432b34" "#b8446a" ["#432b34", "#b23a48", "#4f7a4a", "#93600f", "#46689c", "#9a4a86", "#2f7679", "#8a6b74"];
    "ume" "Ume" Dark "#1d1420" "#2d2032" "#7b667f" "#f1e4e6" "#ea6f86" ["#3a2a40", "#ea6f86", "#a5bf83", "#e5b071", "#8ea3dc", "#c98bcb", "#83bfc0", "#dccdd2"];
    "catppuccin-mocha" "Catppuccin Mocha" Dark "#1e1e2e" "#313244" "#6c7086" "#cdd6f4" "#cba6f7" ["#45475a", "#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de"];
    "catppuccin-latte" "Catppuccin Latte" Light "#eff1f5" "#ccd0da" "#9ca0b0" "#4c4f69" "#8839ef" ["#5c5f77", "#d20f39", "#40a02b", "#df8e1d", "#1e66f5", "#ea76cb", "#179299", "#acb0be"];
    "nord" "Nord" Dark "#2e3440" "#3b4252" "#4c566a" "#eceff4" "#88c0d0" ["#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0"];
    "gruvbox" "Gruvbox" Dark "#282828" "#3c3836" "#928374" "#ebdbb2" "#fe8019" ["#282828", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a", "#a89984"];
    "tokyo-night" "Tokyo Night" Dark "#1a1b26" "#292e42" "#565f89" "#c0caf5" "#7aa2f7" ["#15161e", "#f7768e", "#9ece6a", "#e0af68", "#7aa2f7", "#bb9af7", "#7dcfff", "#a9b1d6"];
    "rose-pine" "Rosé Pine" Dark "#191724" "#26233a" "#6e6a86" "#e0def4" "#ebbcba" ["#26233a", "#eb6f92", "#31748f", "#f6c177", "#9ccfd8", "#c4a7e7", "#ebbcba", "#e0def4"];
}

/// The widest gaps and roundest corners, in pixels.
pub const MOST: u8 = 40;

/// Everything there is to choose about a new package. The texts are ids from the lists above.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// `Quiet Forest`, or `sam/Quiet Forest` to share it.
    pub name: String,
    pub compositor: String,
    pub shell: String,
    /// Only counts for Waybar.
    pub bar: String,
    /// Not used if the shell has its own. The same goes for notifications.
    pub launcher: String,
    pub notifications: String,
    pub terminal: String,
    pub colors: String,
    /// `#rrggbb`, if not the one of the colours.
    pub accent: Option<String>,
    pub font: String,
    /// In pixels.
    pub corners: u8,
    pub gaps: u8,
    pub wallpaper: String,
    /// The user's own wallpaper.
    pub picture: Option<PathBuf>,
}

impl Default for Plan {
    fn default() -> Self {
        let first = |all: &[Choice]| all[0].id.to_owned();
        Plan {
            name: String::new(),
            compositor: first(COMPOSITORS),
            shell: first(SHELLS),
            bar: first(BARS),
            launcher: first(LAUNCHERS),
            notifications: first(NOTIFICATIONS),
            terminal: first(TERMINALS),
            colors: COLORS[0].id.to_owned(),
            accent: None,
            font: first(FONTS),
            corners: 8,
            gaps: 12,
            wallpaper: first(WALLPAPERS),
            picture: None,
        }
    }
}

/// Which of the programs to choose from are on this computer.
pub fn installed() -> BTreeSet<&'static str> {
    let adapters = adapter::built_in();
    let all = [COMPOSITORS, SHELLS, LAUNCHERS, NOTIFICATIONS, TERMINALS];
    all.into_iter()
        .flatten()
        .map(|c| c.id)
        .filter(|id| {
            let binaries = adapters.get(*id).map(|a| &a.detect.binaries);
            binaries.is_some_and(|all| all.iter().any(|b| on_path(b).is_some()))
        })
        .collect()
}

/// Whether a program works with this window manager.
pub fn suits(compositor: &str, id: &str) -> bool {
    let display = |id: &str| adapter::get(id)?.tool.display;
    let session = adapter::get(compositor).and_then(|a| Some(a.session.as_ref()?.display));
    let right_one = display(id).is_none_or(|d| Some(d) == session);
    right_one
        && match id {
            // It shows workspaces on these only.
            "ironbar" => ["niri", "hyprland", "sway"].contains(&compositor),
            // The starting bar asks for workspaces in a way that X11 does not have.
            "quickshell" => session == Some(Display::Wayland),
            _ => true,
        }
}

impl Plan {
    /// The usual choices, but with programs that are there already where that is possible.
    pub fn suited(installed: &BTreeSet<&str>) -> Self {
        let there = COMPOSITORS.iter().find(|c| installed.contains(c.id));
        Self::suited_to(there.unwrap_or(&COMPOSITORS[0]).id, installed)
    }

    /// The same, for this window manager.
    pub fn suited_to(compositor: &str, installed: &BTreeSet<&str>) -> Self {
        let pick = |all: &[Choice]| {
            let mut all = all.iter().filter(|c| suits(compositor, c.id));
            let first = all.next().expect("there is one for each");
            let found = [first].into_iter().chain(all);
            let there = found.into_iter().find(|c| installed.contains(c.id));
            there.unwrap_or(first).id.to_owned()
        };
        let mut plan = Plan {
            compositor: compositor.to_owned(),
            launcher: pick(LAUNCHERS),
            notifications: pick(NOTIFICATIONS),
            terminal: pick(TERMINALS),
            ..Plan::default()
        };
        plan.settle();
        plan
    }

    /// Replaces what does not work with the window manager by the first thing that does.
    pub fn settle(&mut self) {
        for (now, all) in [
            (&mut self.shell, SHELLS),
            (&mut self.launcher, LAUNCHERS),
            (&mut self.notifications, NOTIFICATIONS),
            (&mut self.terminal, TERMINALS),
        ] {
            if !suits(&self.compositor, now) {
                let other = all.iter().find(|c| suits(&self.compositor, c.id));
                other.expect("there is one for each").id.clone_into(now);
            }
        }
    }

    fn is_x11(&self) -> bool {
        self.compositor == "i3"
    }

    /// Whether the shell shows notifications and starts apps by itself.
    pub fn is_complete_shell(&self) -> bool {
        self.shell == "noctalia"
    }

    /// The colours, or the first ones if there are none of that name.
    pub fn set(&self) -> &'static Colors {
        let found = COLORS.iter().find(|c| c.id == self.colors);
        found.unwrap_or(&COLORS[0])
    }

    pub fn accent(&self) -> &str {
        self.accent.as_deref().unwrap_or(self.set().accent)
    }

    /// What listings show about the colours.
    pub fn palette(&self) -> BTreeMap<String, String> {
        let c = self.set();
        [
            ("background", c.background),
            ("surface", c.surface),
            ("text", c.text),
            ("accent", self.accent()),
        ]
        .map(|(name, colour)| (name.to_owned(), colour.to_owned()))
        .into()
    }

    /// The first thing that cannot be used, if any.
    fn check(&self) -> Result<()> {
        for (what, now, all) in [
            ("window manager", &self.compositor, COMPOSITORS),
            ("shell", &self.shell, SHELLS),
            ("bar", &self.bar, BARS),
            ("launcher", &self.launcher, LAUNCHERS),
            ("notification program", &self.notifications, NOTIFICATIONS),
            ("terminal", &self.terminal, TERMINALS),
            ("font", &self.font, FONTS),
            ("wallpaper", &self.wallpaper, WALLPAPERS),
        ] {
            if !all.iter().any(|c| c.id == now) {
                let ids: Vec<_> = all.iter().map(|c| c.id).collect();
                return Err(Error::new(format!(
                    "`{now}` is not a {what} to start with. There are {}",
                    ids.join(", ")
                )));
            }
        }
        for (now, all) in [
            (&self.shell, SHELLS),
            (&self.launcher, LAUNCHERS),
            (&self.notifications, NOTIFICATIONS),
            (&self.terminal, TERMINALS),
        ] {
            if !suits(&self.compositor, now) {
                let others = all.iter().filter(|c| suits(&self.compositor, c.id));
                let ids: Vec<_> = others.map(|c| c.id).collect();
                return Err(Error::new(format!(
                    "`{now}` does not work with `{}`. Choose from {}",
                    self.compositor,
                    ids.join(", ")
                )));
            }
        }
        if !COLORS.iter().any(|c| c.id == self.colors) {
            let ids: Vec<_> = COLORS.iter().map(|c| c.id).collect();
            return Err(Error::new(format!(
                "there are no colours called `{}`. There are {}",
                self.colors,
                ids.join(", ")
            )));
        }
        if rgb(self.accent()).is_none() {
            return Err(Error::new(format!(
                "`{}` is not a colour. Write it as #rrggbb",
                self.accent()
            )));
        }
        if self.corners > MOST || self.gaps > MOST {
            return Err(Error::new(format!(
                "corners and gaps can be at most {MOST} pixels"
            )));
        }
        Ok(())
    }
}

/// The parts of `#rrggbb`.
fn rgb(colour: &str) -> Option<[u8; 3]> {
    let hex = colour.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |n: usize| u8::from_str_radix(&hex[n..n + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn mix(a: [u8; 3], b: [u8; 3], amount: f32) -> [u8; 3] {
    [0, 1, 2].map(|n| {
        let (a, b) = (f32::from(a[n]), f32::from(b[n]));
        (a + (b - a) * amount).round().clamp(0.0, 255.0) as u8
    })
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn lightness(colour: [u8; 3]) -> f32 {
    let [r, g, b] = colour.map(|c| {
        let c = f32::from(c) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (a, b) = (lightness(a) + 0.05, lightness(b) + 0.05);
    a.max(b) / a.min(b)
}

/// The colour of words on the accent: one of the set if that can be read.
fn on(accent: [u8; 3], set: &Colors) -> [u8; 3] {
    let own = [set.background, set.text].map(|c| rgb(c).expect("tested"));
    let best = |all: [[u8; 3]; 2]| {
        let mut all = all.into_iter();
        let first = all.next().expect("there are two");
        all.fold(first, |a, b| {
            if contrast(b, accent) > contrast(a, accent) {
                b
            } else {
                a
            }
        })
    };
    let best_own = best(own);
    if contrast(best_own, accent) >= 4.5 {
        best_own
    } else {
        best([best_own, best([[255; 3], [0; 3]])])
    }
}

// The wallpaper.

/// One shape of a drawn wallpaper. Everything is in parts of its height, from the top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Disc {
        x: f32,
        y: f32,
        r: f32,
    },
    /// A disc that is `wide` thick and empty inside.
    Ring {
        x: f32,
        y: f32,
        r: f32,
        wide: f32,
    },
    /// Everything below a line of hills.
    Hill {
        y: f32,
        high: f32,
        phase: f32,
    },
}

impl Shape {
    /// The top of a hill at this place.
    pub fn top(self, x: f32) -> f32 {
        match self {
            Shape::Hill { y, high, phase } => {
                y + high * ((x * 3.35 + phase).sin() + 0.4 * (x * 8.47 + phase * 2.0).sin())
            }
            Shape::Disc { y, r, .. } | Shape::Ring { y, r, .. } => y - r,
        }
    }
}

/// What a wallpaper is drawn from, back to front, on the background colour.
#[allow(clippy::cast_precision_loss)]
pub fn scene(plan: &Plan) -> Vec<(Shape, [u8; 3])> {
    let set = plan.set();
    let [background, surface] = [set.background, set.surface].map(|c| rgb(c).expect("tested"));
    let accent = rgb(plan.accent()).unwrap_or(surface);
    match plan.wallpaper.as_str() {
        "hills" => {
            let sun = Shape::Disc {
                x: 1.285,
                y: 0.39,
                r: 0.2,
            };
            let hills = (0..5).map(|n| {
                let n = n as f32;
                let hill = Shape::Hill {
                    y: 0.53 + n * 0.09,
                    high: 0.062 - n * 0.0055,
                    phase: n * 1.7,
                };
                let near = mix(surface, accent, 0.22);
                (hill, mix(near, background, n * 0.23))
            });
            [(sun, accent)].into_iter().chain(hills).collect()
        }
        "rings" => (0..9)
            .map(|n| {
                let n = n as f32;
                let ring = Shape::Ring {
                    x: 1.42,
                    y: 0.86,
                    r: 1.24 - n * 0.135,
                    wide: 0.05,
                };
                (ring, mix(surface, accent, 0.04 + n * 0.075))
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn paint(plan: &Plan, width: u32, height: u32) -> RgbImage {
    let ground = rgb(plan.set().background).expect("tested");
    let mut out = RgbImage::from_pixel(width, height, Rgb(ground));
    let size = height as f32;
    for (shape, colour) in scene(plan) {
        let tops: Vec<f32> = (0..width)
            .map(|x| shape.top(x as f32 / size) * size)
            .collect();
        let first = tops.iter().copied().fold(f32::MAX, f32::min).floor() - 1.0;
        for y in (first.max(0.0) as u32)..height {
            for x in 0..width {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                // How far inside the shape this is, in pixels, which makes its edge smooth.
                let inside = match shape {
                    Shape::Hill { .. } => py - tops[x as usize],
                    Shape::Disc { x, y, r } => r * size - (px - x * size).hypot(py - y * size),
                    Shape::Ring { x, y, r, wide } => {
                        let from = (px - x * size).hypot(py - y * size);
                        (r * size - from).min(from - (r - wide) * size)
                    }
                };
                let amount = (inside + 0.5).clamp(0.0, 1.0);
                if amount > 0.0 {
                    let pixel = out.get_pixel_mut(x, y);
                    pixel.0 = mix(pixel.0, colour, amount);
                }
            }
        }
    }
    out
}

/// Largest wallpaper that is copied into a package.
const LARGEST: u64 = 40 << 20;

/// Puts the wallpaper in the package, and gives its path there. None if it is only a colour.
fn wallpaper(dir: &Path, plan: &Plan) -> Result<Option<String>> {
    let plain = plan.picture.is_none() && plan.wallpaper == "plain";
    if plain && !plan.is_x11() {
        return Ok(None);
    }
    let put = |name: &str| (format!("files/{name}"), dir.join("files").join(name));
    fs::create_dir_all(dir.join("files")).doing("create", dir)?;
    let Some(from) = &plan.picture else {
        let (name, to) = put("wallpaper.png");
        // On X11 even one colour has to be a picture.
        let (width, height) = if plain { (16, 9) } else { (2560, 1440) };
        let picture = paint(plan, width, height);
        picture
            .save(&to)
            .map_err(|e| Error::new(format!("cannot write {}: {e}", to.display())))?;
        return Ok(Some(name));
    };
    if from.metadata().doing("read", from)?.len() > LARGEST {
        return Err(Error::new("the wallpaper is larger than 40 MB"));
    }
    let data = fs::read(from).doing("read", from)?;
    let bad = || {
        Error::new(format!(
            "{} is not a PNG, JPEG or WebP picture",
            from.display()
        ))
    };
    let kind = details::kind(&data).ok_or_else(bad)?;
    if kind == "webp" {
        // swaybg can only show these where another library is installed.
        let (name, to) = put("wallpaper.png");
        let picture = image::load_from_memory(&data).map_err(|_| bad())?;
        picture
            .save(&to)
            .map_err(|e| Error::new(format!("cannot write {}: {e}", to.display())))?;
        return Ok(Some(name));
    }
    let (name, to) = put(&format!("wallpaper.{kind}"));
    let data = privacy::without_metadata(&data).unwrap_or(data);
    fs::write(&to, data).doing("write", &to)?;
    Ok(Some(name))
}

// The files.

/// What the templates are filled in with.
fn values(plan: &Plan) -> BTreeMap<String, String> {
    let set = plan.set();
    let colour = |c: &str| rgb(c).expect("checked before");
    let (background, text, accent) = (
        colour(set.background),
        colour(set.text),
        colour(plan.accent()),
    );
    let mut colours = vec![
        ("background".to_owned(), background),
        ("surface".into(), colour(set.surface)),
        ("dim".into(), colour(set.dim)),
        ("text".into(), text),
        ("accent".into(), accent),
        ("on".into(), on(accent, set)),
        ("red".into(), colour(set.terminal[1])),
    ];
    for (n, c) in set.terminal.iter().enumerate() {
        let bright = if n == 0 {
            colour(set.dim)
        } else {
            mix(colour(c), text, 0.2)
        };
        colours.push((format!("color{n}"), colour(c)));
        colours.push((format!("color{}", n + 8), bright));
    }
    let mut out = BTreeMap::new();
    for (name, c) in colours {
        out.insert(format!("{name}.bare"), hex(c)[1..].to_owned());
        out.insert(
            format!("{name}.numbers"),
            format!("{}, {}, {}", c[0], c[1], c[2]),
        );
        out.insert(name, hex(c));
    }
    let mono = plan.font != "inter";
    let floats = ["floating", "islands"].contains(&plan.bar.as_str());
    let (radius, gap) = (plan.corners, plan.gaps);
    let manager = manager(&plan.compositor);
    for (name, value) in [
        ("radius", radius.to_string()),
        ("radius.inner", radius.saturating_sub(4).to_string()),
        (
            "radius.scale",
            format!("{:.2}", (f32::from(radius) / 12.0).min(2.0)),
        ),
        ("gap", gap.to_string()),
        ("gap.half", (gap / 2).to_string()),
        // A bar that floats needs some room.
        ("margin", gap.max(8).to_string()),
        ("border", "2".into()),
        ("font", font(plan).into()),
        (
            "font.kind",
            if mono { "monospace" } else { "sans-serif" }.into(),
        ),
        ("terminal", plan.terminal.clone()),
        ("scheme", scheme(set).into()),
        ("workspaces", manager.workspaces.into()),
        ("number", manager.number.into()),
        (
            "active",
            if plan.compositor == "sway" {
                "focused"
            } else {
                "active"
            }
            .into(),
        ),
        (
            "click",
            // The others do this by themselves.
            if ["mango", "labwc"].contains(&plan.compositor.as_str()) {
                ", \"on-click\": \"activate\""
            } else {
                ""
            }
            .into(),
        ),
        (
            "bar",
            if floats {
                "transparent"
            } else {
                set.background
            }
            .into(),
        ),
        ("binds", binds(plan)),
        ("variant", variant(&out)),
    ] {
        out.insert(name.into(), value);
    }
    out
}

fn font(plan: &Plan) -> &'static str {
    let found = FONTS.iter().find(|f| f.id == plan.font);
    found.unwrap_or(&FONTS[0]).name
}

fn scheme(set: &Colors) -> &'static str {
    match set.scheme {
        ColorScheme::Dark => "dark",
        ColorScheme::Light => "light",
    }
}

/// Noctalia's names for the colours.
fn variant(colours: &BTreeMap<String, String>) -> String {
    let get = |name: &str| serde_json::Value::from(colours[name].as_str());
    let named = |from: usize| {
        let names = [
            "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
        ];
        let each = names.iter().enumerate();
        each.map(|(n, name)| ((*name).to_owned(), get(&format!("color{}", from + n))))
            .collect::<serde_json::Map<_, _>>()
    };
    let all = serde_json::json!({
        "primary": get("accent"),
        "on_primary": get("on"),
        "secondary": get("color4"),
        "on_secondary": get("background"),
        "tertiary": get("color5"),
        "on_tertiary": get("background"),
        "error": get("red"),
        "on_error": get("background"),
        "surface": get("background"),
        "on_surface": get("text"),
        "surface_container": get("surface"),
        "on_surface_variant": get("text"),
        "outline_variant": get("dim"),
        "hover": get("surface"),
        "on_hover": get("text"),
        "terminal": {
            "background": get("background"),
            "foreground": get("text"),
            "cursor": get("accent"),
            "cursor_text": get("on"),
            "selection_bg": get("accent"),
            "selection_fg": get("on"),
            "normal": named(0),
            "bright": named(8),
        }
    });
    let text = serde_json::to_string_pretty(&all).expect("it is plain data");
    text.replace('\n', "\n  ")
}

/// Keys that open programs, with what they do.
fn keys(plan: &Plan) -> Vec<(&'static str, &'static str, Vec<&str>)> {
    let launcher = if plan.is_complete_shell() {
        vec!["noctalia", "msg", "panel-toggle", "launcher"]
    } else {
        match plan.launcher.as_str() {
            "rofi" => vec!["rofi", "-show", "drun"],
            "wofi" => vec!["wofi", "--show", "drun"],
            other => vec![other],
        }
    };
    let mut out = vec![
        ("Return", "Terminal", vec![plan.terminal.as_str()]),
        ("D", "Launcher", launcher),
    ];
    if plan.notifications == "swaync" && !plan.is_complete_shell() {
        out.push(("N", "Notifications", vec!["swaync-client", "-t"]));
    }
    out
}

fn binds(plan: &Plan) -> String {
    let line = |(key, _, command): (&str, &str, Vec<&str>)| {
        let words = command.join(" ");
        let small = if key.len() == 1 {
            key.to_lowercase()
        } else {
            key.into()
        };
        match plan.compositor.as_str() {
            "niri" => format!("    Mod+{key} {{ spawn \"{}\"; }}", command.join("\" \"")),
            "hyprland" => format!("hl.bind(mod .. \" + {key}\", hl.dsp.exec_cmd(\"{words}\"))"),
            "umbriel" => {
                format!("\"Mod+{key}\" = {{ action = \"spawn {words}\", repeat = false }}")
            }
            "mango" => format!("bindn=SUPER,{small},spawn,{words}"),
            "labwc" => format!(
                "    <keybind key=\"W-{small}\"><action name=\"Execute\" command=\"{words}\" /></keybind>"
            ),
            "i3" => format!("bindsym $mod+{small} exec --no-startup-id {words}"),
            _ => format!("bindsym $mod+{small} exec {words}"),
        }
    };
    let lines: Vec<_> = keys(plan).into_iter().map(line).collect();
    lines.join("\n")
}

fn fill(template: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("<<") {
        let (name, next) = after.split_once(">>").expect("templates are tested");
        out += before;
        out += values.get(name).unwrap_or_else(|| panic!("no {name}"));
        rest = next;
    }
    out + rest
}

/// `author/package`, and the name to show, for a name as typed.
pub fn identify(name: &str) -> Result<(String, String)> {
    let (author, name) = match name.trim().split_once('/') {
        Some((author, name)) => (author.trim(), name.trim()),
        None => ("local", name.trim()),
    };
    if !name.chars().any(|c| c.is_ascii_alphanumeric()) || author.is_empty() {
        return Err(Error::new(
            "the name needs at least one letter or digit from the English alphabet",
        ));
    }
    let id = format!("{}/{}", slug(author), slug(name));
    // Typed as an id, so the words are made from it.
    let shown = if name.contains(' ') || name.chars().any(char::is_uppercase) {
        name.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        let words = name.split(['-', '_']).filter(|w| !w.is_empty()).map(|w| {
            let mut letters = w.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            first.chain(letters).collect::<String>()
        });
        words.collect::<Vec<_>>().join(" ")
    };
    Ok((id, shown))
}

const ARCH_AND_OTHERS: [&str; 4] = ["arch", "debian", "ubuntu", "fedora"];

/// Writes the package that a plan describes into an empty folder.
pub fn write(dir: &Path, plan: &Plan) -> Result<()> {
    plan.check()?;
    let (id, name) = identify(&plan.name)?;
    let short = id.split_once('/').map_or(id.as_str(), |(_, n)| n);
    let set = plan.set();
    let mut values = values(plan);
    let manager = manager(&plan.compositor);
    let text = |t: &str| toml_edit::Value::from(t).to_string();
    let called = |all: &[Choice], id: &str| {
        let found = all.iter().find(|c| c.id == id);
        found.map_or(String::new(), |c| c.name.to_owned())
    };

    let mut parts = vec![called(SHELLS, &plan.shell)];
    if plan.shell == NONE {
        parts.clear();
    }
    if !plan.is_complete_shell() {
        parts.push(called(LAUNCHERS, &plan.launcher));
    }
    parts.push(called(TERMINALS, &plan.terminal));
    let last = parts.pop().unwrap_or_default();
    let summary = format!(
        "{} {} desktop with {} and {last}.",
        if set.scheme == ColorScheme::Dark {
            "Dark"
        } else {
            "Light"
        },
        called(COMPOSITORS, &plan.compositor),
        parts.join(", "),
    );
    let mut table = String::new();
    let own = keys(plan);
    let own = own.iter().map(|(key, does, _)| (*key, *does));
    for (key, does) in own.chain(manager.keys.iter().copied()).chain(KEYS) {
        let _ = writeln!(table, "| Super+{key} | {does} |");
    }
    if manager.reloads {
        table += "| Super+Shift+C | Read the window manager's config again |\n";
    }
    values.insert("keys".into(), table);
    values.insert("name".into(), name.clone());
    values.insert("summary".into(), summary.clone());

    // Takes a template, and gives the line that maps what was made of it.
    let put = |templates: &[&str], to: &str| -> Result<()> {
        let mut out = String::new();
        for t in templates {
            let file = TEMPLATES.get_file(t).and_then(|f| f.contents_utf8());
            out += &fill(file.unwrap_or_else(|| panic!("no {t}")), &values);
        }
        let to = dir.join(to);
        let parent = to.parent().expect("it is inside a folder");
        fs::create_dir_all(parent).doing("create", parent)?;
        fs::write(&to, out).doing("write", &to)
    };
    let map = |path: &str| {
        format!("files = [{{ source = \"files/{path}\", target = \"{{config}}/{path}\" }}]\n")
    };
    put(&["README.md"], "README.md")?;

    for file in manager.files {
        put(&[file], &format!("files/{file}"))?;
    }
    let versions = match manager.versions {
        ("", _) => String::new(),
        (range, "") => format!("versions = \"{range}\"\n"),
        (range, why) => format!("versions = \"{range}\"  # {why}\n"),
    };
    let files: Vec<_> = manager
        .files
        .iter()
        .map(|f| {
            // Only the ones that lead to the user's own file.
            let from = TEMPLATES.get_file(f).and_then(|f| f.contents_utf8());
            let own = from.is_some_and(|t| t.contains("@DONBURI_LOCAL@"));
            let template = if own { ", template = true" } else { "" };
            format!("{{ source = \"files/{f}\", target = \"{{config}}/{f}\"{template} }}")
        })
        .collect();
    let files = match files.as_slice() {
        [one] => format!("[{one}]"),
        many => format!("[\n  {},\n]", many.join(",\n  ")),
    };

    let mut components = String::new();
    match plan.shell.as_str() {
        "waybar" => {
            let bar = &plan.bar;
            put(
                &[&format!("waybar/{bar}.jsonc")],
                "files/waybar/config.jsonc",
            )?;
            put(
                &["waybar/base.css", &format!("waybar/{bar}.css")],
                "files/waybar/style.css",
            )?;
            components += &format!("[components.waybar]\n{}\n", map("waybar"));
        }
        "quickshell" => {
            let folder = format!("quickshell/{short}");
            for file in TEMPLATES.get_dir("quickshell").expect("tested").files() {
                let from = file.path().to_str().expect("tested");
                let name = from.rsplit('/').next().expect("it has a name");
                put(&[from], &format!("files/{folder}/{name}"))?;
            }
            components += &format!(
                "# Its jobs depend on its QML. Add here what you build into it.\n[components.quickshell]\nconfig = \"{short}\"\nprovides = [\"bar\"]\nversions = \">=0.3\"  # the first with Quickshell.WindowManager\n{}\n",
                map(&folder)
            );
        }
        "noctalia" => {
            put(&["noctalia/config.toml"], "files/noctalia/config.toml")?;
            put(
                &["noctalia/palette.json"],
                "files/noctalia/palettes/Rice.json",
            )?;
            components += &format!(
                "# Also shows notifications and starts apps.\n[components.noctalia]\nversions = \">=5\"\n{}\n",
                map("noctalia")
            );
        }
        "ironbar" => {
            put(&["ironbar/config.toml"], "files/ironbar/config.toml")?;
            put(&["ironbar/style.css"], "files/ironbar/style.css")?;
            components += &format!("[components.ironbar]\n{}\n", map("ironbar"));
        }
        "polybar" => {
            put(&["polybar/config.ini"], "files/polybar/config.ini")?;
            components += &format!(
                "[components.polybar]\nversions = \">=3.7\"  # the first with the tray as a module\n{}\n",
                map("polybar")
            );
        }
        _ => {}
    }
    if !plan.is_complete_shell() {
        let notes: &[&str] = match plan.notifications.as_str() {
            "mako" => &["mako/config"],
            "dunst" => &["dunst/dunstrc"],
            "swaync" => &["swaync/config.json", "swaync/style.css"],
            _ => &[],
        };
        let launcher: &[&str] = match plan.launcher.as_str() {
            "rofi" => &["rofi/config.rasi"],
            "wofi" => &["wofi/config", "wofi/style.css"],
            _ => &["fuzzel/fuzzel.ini"],
        };
        for (id, files) in [(&plan.notifications, notes), (&plan.launcher, launcher)] {
            for file in files {
                put(&[file], &format!("files/{file}"))?;
            }
            if !files.is_empty() {
                components += &format!("[components.{id}]\n{}\n", map(id));
            }
        }
    }
    let terminal = match plan.terminal.as_str() {
        "foot" => "foot/foot.ini",
        "alacritty" => "alacritty/alacritty.toml",
        "ghostty" => "ghostty/config",
        _ => "kitty/kitty.conf",
    };
    put(&[terminal], &format!("files/{terminal}"))?;
    let needs = if plan.terminal == "foot" {
        "versions = \">=1.26\"  # the first with [colors-dark]\n"
    } else {
        ""
    };
    components += &format!(
        "[components.{}]\n{needs}{}\n",
        plan.terminal,
        map(&plan.terminal)
    );
    if plan.is_x11() {
        put(&["picom/picom.conf"], "files/picom/picom.conf")?;
        components += &format!("[components.picom]\n{}\n", map("picom"));
    }
    let (painter, options) = if plan.is_x11() {
        ("feh", "\"--no-fehbg\", \"--bg-fill\"")
    } else {
        ("swaybg", "\"-m\", \"fill\", \"-i\"")
    };
    components += &format!("[components.{painter}]\nstart = \"session\"\n");
    components += &match wallpaper(dir, plan)? {
        Some(file) => {
            let kind = file.rsplit('.').next().unwrap_or("png");
            let target = format!("{{data}}/backgrounds/{short}.{kind}");
            format!(
                "command = [\"{painter}\", {options}, \"{target}\"]\nfiles = [{{ source = \"{file}\", target = \"{target}\" }}]\n"
            )
        }
        None => format!("command = [\"swaybg\", \"-c\", \"{}\"]\n", set.background),
    };

    let mut packages = String::new();
    let mut need = |id: &str, reason: &str, optional: bool, names: [&str; 4]| {
        let _ = write!(packages, "\n[packages.{id}]\nreason = \"{reason}\"\n");
        if optional {
            packages += "optional = true\n";
        }
        let names: Vec<_> = ARCH_AND_OTHERS
            .iter()
            .zip(names)
            .map(|(distro, name)| format!("{distro} = [\"{name}\"]"))
            .collect();
        let _ = writeln!(packages, "names = {{ {} }}", names.join(", "));
    };
    let debian = "fonts-jetbrains-mono";
    need(
        "jetbrains-mono",
        "Font of the terminal",
        false,
        ["ttf-jetbrains-mono", debian, debian, "jetbrains-mono-fonts"],
    );
    if plan.font == "inter" {
        need(
            "inter",
            "Font of everything but the terminal",
            false,
            [
                "inter-font",
                "fonts-inter",
                "fonts-inter",
                "rsms-inter-fonts",
            ],
        );
    }
    need("wireplumber", "Volume keys", true, ["wireplumber"; 4]);
    need(
        "brightnessctl",
        "Brightness keys of laptops",
        true,
        ["brightnessctl"; 4],
    );

    match plan.compositor.as_str() {
        "labwc" => need(
            "wlr-randr",
            "Size and place of monitors",
            true,
            ["wlr-randr"; 4],
        ),
        "i3" => {
            need(
                "xorg-server",
                "Shows everything on X11",
                false,
                [
                    "xorg-server",
                    "xserver-xorg",
                    "xserver-xorg",
                    "xorg-x11-server-Xorg",
                ],
            );
            need(
                "xinit",
                "Starts X11 where the login screen does not",
                true,
                ["xorg-xinit", "xinit", "xinit", "xorg-x11-xinit"],
            );
        }
        _ => {}
    }

    let palette: Vec<_> = ["background", "surface", "text", "accent"]
        .iter()
        .map(|c| format!("{c} = \"{}\"", values[*c]))
        .collect();
    let manifest = format!(
        r##"# A Donburi package. Every key: `donburi docs manifest`. Check changes: `donburi check <folder>`.
format = 1

[package]
id = {id}
name = {name}
version = "0.1.0"
summary = {summary}
description = "README.md"
authors = [{author}]
tags = ["{scheme}"]

[environment]
compositor = "{compositor}"
{versions}files = {files}

{components}
[appearance]
color-scheme = "{scheme}"
cursor-size = 24
font = "{font} 11"
monospace-font = "JetBrains Mono 11"
palette = {{ {palette} }}
{packages}
# Settings that belong to the computer. Kept outside the package and never exported.
[local.machine]
file = "{file}"
description = "Your monitors and keyboard layout."
default = '''
{default}'''
"##,
        id = text(&id),
        name = text(&name),
        summary = text(&summary),
        author = text(id.split('/').next().unwrap_or_default()),
        scheme = scheme(set),
        compositor = plan.compositor,
        font = font(plan),
        palette = palette.join(", "),
        file = manager.local.0,
        default = manager.local.1,
    );
    let file = dir.join("donburi.toml");
    fs::write(&file, manifest).doing("write", &file)
}

/// What a window manager needs beside its template.
struct Manager {
    /// Its templates, the main one first.
    files: &'static [&'static str],
    /// Versions the templates are for, and why.
    versions: (&'static str, &'static str),
    /// The file for the user's own computer, and what is in it at first.
    local: (&'static str, &'static str),
    /// Waybar's module for it, and what a button in it shows.
    workspaces: &'static str,
    number: &'static str,
    /// Keys that not every one has, with Super.
    keys: &'static [(&'static str, &'static str)],
    /// Whether it has to be told that its config has changed.
    reloads: bool,
}

/// Keys that all of them have, with Super.
const KEYS: [(&str, &str); 4] = [
    ("Q", "Close window"),
    ("1 to 5", "Go to a workspace"),
    ("Shift+1 to 5", "Send the window there"),
    ("Shift+E", "Log out"),
];
const TILES: [(&str, &str); 4] = [
    ("arrows", "Move between windows"),
    ("Shift+arrows", "Move the window"),
    ("V", "Float the window"),
    ("F", "Fullscreen"),
];

fn manager(id: &str) -> Manager {
    match id {
        "niri" => Manager {
            files: &["niri/config.kdl"],
            versions: (">=25.11", "the first with `include`"),
            local: ("machine.kdl", NIRI_LOCAL),
            workspaces: "niri/workspaces",
            number: "{index}",
            keys: &[TILES[0], TILES[1], TILES[2], ("F", "Full width")],
            reloads: false,
        },
        "hyprland" => Manager {
            files: &["hypr/hyprland.lua"],
            versions: (">=0.55", "the first with Lua configs"),
            local: ("machine.lua", HYPR_LOCAL),
            workspaces: "hyprland/workspaces",
            number: "{name}",
            keys: &TILES,
            reloads: false,
        },
        "umbriel" => Manager {
            files: &["umbriel/config.toml"],
            versions: (">=1.0", ""),
            local: ("machine.toml", UMBRIEL_LOCAL),
            workspaces: "umbriel/workspaces",
            number: "{index}",
            keys: &[
                TILES[0],
                TILES[1],
                TILES[2],
                TILES[3],
                ("O", "Overview"),
                ("K", "Show the keys"),
            ],
            reloads: false,
        },
        "mango" => Manager {
            files: &["mango/config.conf"],
            versions: (">=0.18", "the first with these names for its settings"),
            local: ("machine.conf", MANGO_LOCAL),
            workspaces: "mango/workspaces",
            number: "{index}",
            keys: &[
                TILES[0],
                TILES[1],
                TILES[2],
                TILES[3],
                ("O", "Overview"),
                ("L", "Next layout"),
            ],
            reloads: true,
        },
        "labwc" => Manager {
            files: &[
                "labwc/rc.xml",
                "labwc/themerc-override",
                "labwc/environment",
                "labwc/autostart",
            ],
            versions: (">=0.8.3", "the first that tells bars about workspaces"),
            local: ("machine.sh", LABWC_LOCAL),
            workspaces: "ext/workspaces",
            number: "{name}",
            keys: &[
                (
                    "drag",
                    "Move the window, or resize it with the right button",
                ),
                ("left, right or down", "Put the window on that half"),
                ("up", "Maximize the window"),
                ("Shift+arrows", "Move the window to that edge"),
                ("F", "Fullscreen"),
            ],
            reloads: true,
        },
        "i3" => Manager {
            files: &["i3/config"],
            versions: (">=4.22", "the first with gaps"),
            local: ("machine", I3_LOCAL),
            workspaces: "",
            number: "",
            keys: &TILES,
            reloads: true,
        },
        _ => Manager {
            files: &["sway/config"],
            versions: ("", ""),
            local: ("machine", SWAY_LOCAL),
            workspaces: "sway/workspaces",
            number: "{name}",
            keys: &TILES,
            reloads: true,
        },
    }
}

const UMBRIEL_LOCAL: &str = r#"# Run `umbriel outputs` for names, then for example:
# [output.DP-1]
# mode = "2560x1440@144"
# scale = 1.0
# [input.keyboard]
# layout = "us"
"#;
const MANGO_LOCAL: &str = r"# Run `wlr-randr` for names, then for example:
# monitor_rule=name:^DP-1$,width:2560,height:1440,refresh:144,x:0,y:0,scale:1
# xkb_rules_layout=us
";
const LABWC_LOCAL: &str = r"# A shell script. Run `wlr-randr` for names, then for example:
# wlr-randr --output DP-1 --mode 2560x1440@144Hz --scale 1
# The keyboard layout is in labwc/environment, beside rc.xml.
";
const I3_LOCAL: &str = r"# Run `xrandr` for names, then for example:
# exec --no-startup-id xrandr --output DP-1 --mode 2560x1440 --rate 144
# exec --no-startup-id setxkbmap us
";
const NIRI_LOCAL: &str = r#"// Run `niri msg outputs` for names, then for example:
// output "DP-1" {
//     mode "2560x1440@144"
//     scale 1.0
// }
// input { keyboard { xkb { layout "us"; }; }; }
"#;
const SWAY_LOCAL: &str = r"# Run `swaymsg -t get_outputs` for names, then for example:
# output DP-1 mode 2560x1440@144Hz scale 1
# input type:keyboard xkb_layout us
";
const HYPR_LOCAL: &str = r#"-- Run `hyprctl monitors` for names, then for example:
-- hl.monitor({ output = "DP-1", mode = "2560x1440@144", position = "auto", scale = 1 })
-- hl.config({ input = { kb_layout = "us" } })
"#;

/// A new environment, and what its owner should know.
pub struct Started {
    pub env: Env,
    pub notes: Vec<String>,
}

/// The new environment's id and name, if it is free.
fn free(store: &Store, name: &str) -> Result<(String, String)> {
    let (id, shown) = identify(name)?;
    if exists(&store.paths.envs().join(&id)) {
        return Err(Error::new(format!(
            "you already have a rice called `{id}`. Choose another name"
        )));
    }
    Ok((id, shown))
}

/// Makes an environment from a plan. Runs nothing, and changes nothing on the desktop.
pub fn create(store: &Store, plan: &Plan) -> Result<Started> {
    free(store, &plan.name)?;
    let temp = store.temp()?;
    write(temp.path(), plan)?;
    let env = store.import(temp.path())?;
    let mut notes = own_settings(&env);
    if plan.picture.is_some() {
        notes.push("Before you share it, check that you may share the wallpaper too".into());
    }
    Ok(Started { env, notes })
}

fn own_settings(env: &Env) -> Vec<String> {
    let files = env.manifest.local.values();
    files
        .map(|l| {
            let file = env.dir.join("local").join(&l.file);
            format!(
                "Set up for this computer: {}  {}",
                file.display(),
                l.description
            )
        })
        .collect()
}

/// Makes a new environment from one that is there, with the user's changes and choices in it.
/// The old one stays as it is.
pub fn copy(store: &Store, from: &Env, name: &str) -> Result<Started> {
    let (id, shown) = free(store, name)?;
    let draft = export::draft(store, from, Identity::current(), true)?;
    let dir = draft.folder();
    let file = dir.join("donburi.toml");
    let mut doc: DocumentMut = fs::read_to_string(&file)
        .doing("read", &file)?
        .parse()
        .map_err(|e| Error::new(format!("cannot read donburi.toml: {e}")))?;
    let old = &from.manifest.package;
    let package = &mut doc["package"];
    package["id"] = value(&id);
    package["name"] = value(&shown);
    package["version"] = value("0.1.0");
    // These lead to the other one.
    for key in ["homepage", "repository"] {
        package.as_table_like_mut().map(|t| t.remove(key));
    }
    let author = id.split('/').next().unwrap_or_default();
    let mut authors: Vec<&str> = old.authors.iter().map(String::as_str).collect();
    if author != "local" && !authors.contains(&author) {
        authors.push(author);
    }
    package["authors"] = value(authors.iter().copied().collect::<Array>());
    fs::write(&file, doc.to_string()).doing("write", &file)?;

    let env = store.import(dir)?;
    // It is the same computer, so its monitors and keyboard are the same too.
    for l in env.manifest.local.values() {
        let own = from.dir.join("local").join(&l.file);
        if own.is_file() {
            let to = env.dir.join("local").join(&l.file);
            fs::copy(&own, &to).doing("copy", &own)?;
        }
    }
    let by = old.authors.join(", ");
    let mut notes = Vec::new();
    if by != "local" {
        notes.push(match &old.license {
            Some(license) => format!(
                "{} is by {by}, under the {license} licence. Keep their name and licence if you share yours",
                old.name
            ),
            None => format!(
                "{} is by {by} and has no licence, so ask them before you share yours",
                old.name
            ),
        });
    }
    if old.description.is_some() || !old.previews.is_empty() {
        notes.push("The description and pictures are still those of the first one".into());
    }
    Ok(Started { env, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        adapter::Kind,
        check,
        store::{Paths, Temp},
    };

    fn plan(name: &str) -> Plan {
        Plan {
            name: name.into(),
            ..Plan::default()
        }
    }

    fn home() -> (Temp, Store) {
        let temp = Temp::new(&std::env::temp_dir()).unwrap();
        let store = Store::new(Paths::under(temp.path()));
        (temp, store)
    }

    /// Every program with every other one it can be chosen with.
    fn every() -> Vec<Plan> {
        let mut out = Vec::new();
        for compositor in COMPOSITORS {
            for shell in SHELLS {
                for launcher in LAUNCHERS {
                    for notifications in NOTIFICATIONS {
                        for terminal in TERMINALS {
                            let all = [shell, launcher, notifications, terminal];
                            if !all.iter().all(|c| suits(compositor.id, c.id)) {
                                continue;
                            }
                            out.push(Plan {
                                compositor: compositor.id.into(),
                                shell: shell.id.into(),
                                launcher: launcher.id.into(),
                                notifications: notifications.id.into(),
                                terminal: terminal.id.into(),
                                wallpaper: "plain".into(),
                                ..plan("sam/Every One")
                            });
                        }
                    }
                }
            }
        }
        for bar in BARS {
            for font in FONTS {
                for compositor in COMPOSITORS.iter().filter(|c| suits(c.id, "waybar")) {
                    out.push(Plan {
                        bar: bar.id.into(),
                        font: font.id.into(),
                        compositor: compositor.id.into(),
                        wallpaper: "plain".into(),
                        ..plan("sam/Every One")
                    });
                }
            }
        }
        out
    }

    #[test]
    fn every_choice_makes_a_clean_package() {
        for plan in every() {
            let temp = Temp::new(&std::env::temp_dir()).unwrap();
            write(temp.path(), &plan).unwrap();
            let report = check::check(temp.path(), false);
            let problems: Vec<_> = report.problems.iter().map(ToString::to_string).collect();
            assert!(problems.is_empty(), "{plan:?}: {problems:#?}");
            let parts = report.manifest.unwrap().components;
            assert_eq!(parts.contains_key("noctalia"), plan.shell == "noctalia");
            assert_ne!(parts.contains_key(&plan.launcher), plan.shell == "noctalia");
        }
    }

    #[test]
    fn choices_are_programs_that_donburi_knows() {
        let adapters = adapter::built_in();
        for (all, kind) in [
            (COMPOSITORS, Kind::Compositor),
            (SHELLS, Kind::Component),
            (LAUNCHERS, Kind::Component),
            (NOTIFICATIONS, Kind::Component),
            (TERMINALS, Kind::Component),
        ] {
            for c in all.iter().filter(|c| c.id != NONE) {
                assert_eq!(adapters[c.id].tool.kind, kind, "{}", c.id);
            }
        }
        for c in COMPOSITORS {
            let a = &adapters[c.id];
            let startup = a.session.as_ref().unwrap().startup.is_some();
            assert!(startup || a.config.iter().any(|f| f.wrapper.is_some()));
            assert!(a.direct.is_some(), "{}", c.id);
            assert_eq!(
                manager(c.id).files[0],
                a.config[0].file.replace("{config}/", "")
            );
        }
    }

    #[test]
    fn what_does_not_fit_the_window_manager_is_replaced() {
        for c in COMPOSITORS {
            for from in COMPOSITORS {
                let mut plan = Plan {
                    compositor: c.id.into(),
                    ..Plan::suited_to(from.id, &BTreeSet::from(["foot", "mako", "wofi"]))
                };
                plan.settle();
                plan.name = "x".into();
                plan.check().unwrap();
            }
        }
        let i3 = Plan::suited_to("i3", &BTreeSet::from(["waybar", "foot", "dunst"]));
        let got = [&i3.shell, &i3.launcher, &i3.notifications, &i3.terminal];
        assert_eq!(got, ["polybar", "rofi", "dunst", "kitty"]);
        let wrong = Plan {
            shell: "waybar".into(),
            ..i3
        };
        let error = wrong.check().unwrap_err().to_string();
        assert!(error.contains("polybar, none"), "{error}");
    }

    #[test]
    fn i3_gets_a_picture_even_for_one_colour() {
        let (_home, store) = home();
        let plan = Plan {
            wallpaper: "plain".into(),
            name: "One".into(),
            ..Plan::suited_to("i3", &BTreeSet::new())
        };
        let made = create(&store, &plan).unwrap();
        let picture = image::open(made.env.dir.join("live/data/backgrounds/one.png")).unwrap();
        assert_eq!(picture.width(), 16);
        assert!(made.env.manifest.components.contains_key("picom"));
    }

    #[test]
    fn words_can_be_read_in_all_colours() {
        for set in COLORS {
            let get = |c| rgb(c).unwrap();
            for c in set.terminal.iter().chain([&set.surface, &set.dim]) {
                get(c);
            }
            let words = contrast(get(set.background), get(set.text));
            assert!(words >= 4.5, "{}: {words}", set.id);
            for accent in set.accents() {
                let words = contrast(on(get(accent), set), get(accent));
                assert!(words >= 4.5, "{} {accent}: {words}", set.id);
            }
        }
    }

    #[test]
    fn names_become_ids() {
        let is = |typed: &str, id: &str, name: &str| {
            assert_eq!(identify(typed).unwrap(), (id.into(), name.into()));
        };
        is("Quiet Forest", "local/quiet-forest", "Quiet Forest");
        is("quiet-forest", "local/quiet-forest", "Quiet Forest");
        is(" sam/My  Rice! ", "sam/my-rice", "My Rice!");
        for bad in ["", "  ", "/", "sam/", "/rice", "日本"] {
            assert!(identify(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_new_rice_is_made_once() {
        let (_home, store) = home();
        let plan = Plan {
            colors: "matcha".into(),
            accent: Some("#33658a".into()),
            ..plan("Say \"hi\" \\ 'x'''")
        };
        let made = create(&store, &plan).unwrap();
        assert_eq!(made.env.manifest.package.name, plan.name);
        assert_eq!(made.env.manifest.appearance.palette, plan.palette());
        let live = made.env.dir.join("live");
        let picture = image::open(live.join("data/backgrounds/say-hi-x.png")).unwrap();
        assert_eq!((picture.width(), picture.height()), (2560, 1440));
        let config = fs::read_to_string(live.join("config/niri/config.kdl")).unwrap();
        assert!(config.contains("#33658a") && !config.contains("DONBURI_LOCAL"));
        let again = create(&store, &plan).err().unwrap().to_string();
        assert!(again.contains("Choose another name"), "{again}");
    }

    #[test]
    fn wrong_choices_are_explained() {
        let (_home, store) = home();
        for (plan, says) in [
            (
                Plan {
                    launcher: "dmenu".into(),
                    ..plan("x")
                },
                "fuzzel, rofi, wofi",
            ),
            (
                Plan {
                    accent: Some("red".into()),
                    ..plan("x")
                },
                "#rrggbb",
            ),
            (
                Plan {
                    colors: "beige".into(),
                    ..plan("x")
                },
                "nori",
            ),
            (
                Plan {
                    gaps: 200,
                    ..plan("x")
                },
                "at most",
            ),
            (plan(" "), "letter"),
        ] {
            let error = create(&store, &plan).err().unwrap().to_string();
            assert!(error.contains(says), "{error}");
        }
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn an_own_wallpaper_is_taken_along() {
        let (home, store) = home();
        let picture = home.path().join("me.webp");
        RgbImage::new(30, 20).save(&picture).unwrap();
        let mut plan = Plan {
            picture: Some(picture.clone()),
            ..plan("Mine")
        };
        let made = create(&store, &plan).unwrap();
        let there = made.env.dir.join("live/data/backgrounds/mine.png");
        assert_eq!(image::open(there).unwrap().width(), 30);
        assert!(made.notes.iter().any(|n| n.contains("wallpaper")));
        fs::write(&picture, "words").unwrap();
        plan.name = "Other".into();
        assert!(create(&store, &plan).is_err());
    }

    #[test]
    fn a_copy_has_the_users_changes_and_leaves_the_first_alone() {
        let (_home, store) = home();
        let first = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quiet-forest");
        let first = store.import(&first).unwrap();
        let live = "live/config/waybar/style.css";
        fs::write(first.dir.join(live), "/* mine */").unwrap();
        fs::write(first.dir.join("local/machine.kdl"), "// my screen").unwrap();
        let settings = first.dir.join("settings.toml");
        fs::write(settings, "[components]\nmako = false\n").unwrap();
        let first = store.find("quiet-forest").unwrap();

        let made = copy(&store, &first, "sam/Loud Forest").unwrap();
        let p = &made.env.manifest.package;
        assert_eq!(
            (p.id.as_str(), p.name.as_str()),
            ("sam/loud-forest", "Loud Forest")
        );
        assert_eq!(p.authors, ["donburi", "sam"]);
        assert_eq!(p.license.as_deref(), Some("MIT"));
        let read = |file: &str| fs::read_to_string(made.env.dir.join(file)).unwrap();
        assert_eq!(read(live), "/* mine */");
        assert_eq!(read("local/machine.kdl"), "// my screen");
        assert!(!made.env.is_enabled("mako"));
        // It uses its own settings, and not those of the first.
        let config = read("live/config/niri/config.kdl");
        assert!(config.contains("sam/loud-forest/local"), "{config}");
        assert!(made.notes[0].contains("MIT"));

        assert_eq!(store.list().unwrap().len(), 2);
        assert_eq!(first.manifest.package.name, "Quiet Forest");
        assert!(copy(&store, &first, "sam/loud-forest").is_err());
    }
}
