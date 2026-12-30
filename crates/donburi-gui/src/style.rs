//! Colours and shapes. The window itself stays quiet and takes its accent from the environment
//! that is looked at, so that the environments give the colour.

use iced::{
    Border, Color, Degrees, Gradient, Shadow, Theme, Vector, border, color,
    gradient::Linear,
    theme::Palette,
    widget::{button, container, scrollable, text, text_input, toggler},
};

pub const GAP: f32 = 12.0;
pub const ROUND: f32 = 10.0;
/// Of cards, panels and dialogs.
pub const LARGE: f32 = 16.0;

/// Donburi's own accent.
pub const BLUE: Color = color!(0x4a6db5);

/// The window's colours, for an accent.
pub fn palette(dark: bool, accent: Color) -> Palette {
    let (background, text) = if dark {
        (color!(0x12151b), color!(0xe8ebf1))
    } else {
        (color!(0xf5f6f9), color!(0x1a212d))
    };
    // Faint, but the whole window follows.
    let background = mix(background, accent, 0.05);
    let (success, danger) = if dark {
        (color!(0x9cc58f), color!(0xf09a90))
    } else {
        (color!(0x3d6b35), color!(0xa8322a))
    };
    let primary = readable(accent, background);
    Palette {
        background,
        text,
        primary,
        success,
        // Nothing in the window has a colour for warnings. This holds the colour of words on the
        // accent, so that it fades along with the others.
        warning: on(primary),
        danger,
    }
}

/// Colours on their way from one set to another.
pub fn between(from: &Palette, to: &Palette, amount: f32) -> Palette {
    let mix = |a, b| mix(a, b, amount);
    Palette {
        background: mix(from.background, to.background),
        text: mix(from.text, to.text),
        primary: mix(from.primary, to.primary),
        success: mix(from.success, to.success),
        warning: mix(from.warning, to.warning),
        danger: mix(from.danger, to.danger),
    }
}

pub fn theme(palette: Palette) -> Theme {
    Theme::custom("Donburi", palette)
}

/// The colour itself, or the nearest one that can be read on this background. Accents come from
/// packages, which only have to look good in their own desktop.
fn readable(colour: Color, background: Color) -> Color {
    let dark = background.relative_luminance() < 0.3;
    let mut out = Color { a: 1.0, ..colour };
    for _ in 0..40 {
        if out.relative_contrast(background) >= 4.5 {
            break;
        }
        out = if dark {
            mix(out, Color::WHITE, 0.08)
        } else {
            mix(out, Color::BLACK, 0.06)
        };
    }
    out
}

pub fn mix(a: Color, b: Color, amount: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * amount,
        g: a.g + (b.g - a.g) * amount,
        b: a.b + (b.b - a.b) * amount,
        a: 1.0,
    }
}

/// How light the theme is, from 0 to 1. In between only while it changes.
fn lightness(theme: &Theme) -> f32 {
    let b = theme.palette().background;
    (((b.r + b.g + b.b) / 3.0 - 0.2) / 0.6).clamp(0.0, 1.0)
}

/// The background with some of the text colour in it.
pub fn tone(theme: &Theme, amount: f32) -> Color {
    let p = theme.palette();
    mix(p.background, p.text, amount)
}

/// Something raised above the background: white in the light theme.
fn surface(theme: &Theme) -> Color {
    mix(tone(theme, 0.055), Color::WHITE, lightness(theme))
}

/// The accent, where it only colours an area.
fn tint(theme: &Theme, amount: f32) -> Color {
    let p = theme.palette();
    mix(p.background, p.primary, amount)
}

fn shade(theme: &Theme, size: f32) -> Shadow {
    let strength = 0.45 - 0.32 * lightness(theme);
    Shadow {
        color: Color::BLACK.scale_alpha(strength),
        offset: Vector::new(0.0, size * 0.3),
        blur_radius: size,
    }
}

// Colours of words and icons.

pub fn quiet_ink(theme: &Theme) -> Color {
    tone(theme, 0.68)
}

pub fn accent_ink(theme: &Theme) -> Color {
    theme.palette().primary
}

pub fn bad_ink(theme: &Theme) -> Color {
    theme.palette().danger
}

pub fn good_ink(theme: &Theme) -> Color {
    theme.palette().success
}

pub fn words(ink: fn(&Theme) -> Color) -> impl Fn(&Theme) -> text::Style {
    move |theme| text::Style {
        color: Some(ink(theme)),
    }
}

// Areas.

pub fn sidebar(theme: &Theme) -> container::Style {
    container::Style::default().background(tone(theme, 0.04))
}

pub fn panel(theme: &Theme) -> container::Style {
    container::Style::default()
        .background(surface(theme))
        .border(border::rounded(LARGE).width(1).color(tone(theme, 0.09)))
}

pub fn dialog(theme: &Theme) -> container::Style {
    panel(theme).shadow(shade(theme, 48.0))
}

/// What is behind a dialog, or behind a picture that fills the window.
pub fn veil(shown: f32, strength: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style::default().background(Color::BLACK.scale_alpha(shown * strength))
}

/// Covers a page that is still appearing.
pub fn curtain(shown: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let colour = theme.palette().background.scale_alpha(1.0 - shown);
        container::Style::default().background(colour)
    }
}

/// Lets a picture run out into the page, so that words can stand on its lower part.
pub fn horizon(theme: &Theme) -> container::Style {
    runs_out(theme, 1.0)
}

/// The same shape above the words, which appear while the picture stays.
pub fn mist(shown: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| runs_out(theme, 1.0 - shown)
}

fn runs_out(theme: &Theme, strength: f32) -> container::Style {
    let colour = theme.palette().background;
    let to = |alpha: f32| colour.scale_alpha(alpha * strength);
    let fade = Linear::new(Degrees(180.0))
        .add_stop(0.0, to(0.0))
        .add_stop(0.4, to(0.05))
        .add_stop(0.68, to(0.94))
        .add_stop(0.8, to(0.985))
        .add_stop(1.0, to(1.0));
    container::Style::default().background(Gradient::Linear(fade))
}

/// Colour that runs out downwards.
pub fn glow(theme: &Theme) -> container::Style {
    let p = theme.palette();
    let to = |alpha| p.primary.scale_alpha(alpha);
    let fade = Linear::new(Degrees(180.0))
        .add_stop(0.0, to(0.17))
        .add_stop(0.5, to(0.06))
        .add_stop(1.0, to(0.0));
    container::Style::default().background(Gradient::Linear(fade))
}

/// Covers a card that is still appearing.
pub fn cover(shown: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| curtain(shown)(theme).border(border::rounded(LARGE))
}

/// The colours of someone's rice, for the panel that shows it off.
#[derive(Debug, Clone, Copy)]
pub struct Own {
    ground: Color,
    raised: Color,
    pub ink: Color,
    accent: Color,
}

impl Own {
    pub fn of(palette: &std::collections::BTreeMap<String, String>) -> Self {
        let get = |name| crate::art::colour(palette, name);
        let ground = get("background").unwrap_or(color!(0x2a2f38));
        let ink = get("text").filter(|c| c.relative_contrast(ground) >= 4.5);
        Own {
            ground,
            raised: get("surface").unwrap_or(ground),
            ink: ink.unwrap_or_else(|| on(ground)),
            accent: readable(get("accent").unwrap_or(BLUE), ground),
        }
    }

    pub fn between(from: Own, to: Own, amount: f32) -> Self {
        let mix = |a, b| mix(a, b, amount);
        Own {
            ground: mix(from.ground, to.ground),
            raised: mix(from.raised, to.raised),
            ink: mix(from.ink, to.ink),
            accent: mix(from.accent, to.accent),
        }
    }

    pub fn accent(self) -> Color {
        self.accent
    }

    pub fn panel(self) -> impl Fn(&Theme) -> container::Style {
        move |theme| {
            let fade = Linear::new(Degrees(115.0))
                .add_stop(0.0, mix(self.ground, self.accent, 0.12))
                .add_stop(0.45, self.ground)
                .add_stop(1.0, self.raised);
            container::Style::default()
                .background(Gradient::Linear(fade))
                .border(
                    border::rounded(22)
                        .width(1)
                        .color(mix(self.ground, self.accent, 0.35)),
                )
                .shadow(Shadow {
                    color: self.accent.scale_alpha(0.25),
                    ..shade(theme, 34.0)
                })
        }
    }

    /// A button on that panel: the main one, or another.
    pub fn button(self, main: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| {
            let over = if status == button::Status::Active {
                0.0
            } else {
                0.12
            };
            let (ground, ink) = if main {
                (mix(self.accent, self.ink, over), on(self.accent))
            } else {
                (mix(self.ground, self.ink, 0.1 + over), self.ink)
            };
            button::Style {
                background: Some(ground.into()),
                text_color: ink,
                border: border::rounded(ROUND),
                ..button::Style::default()
            }
        }
    }
}

/// Something is on its way here. A light runs over it.
pub fn shimmer(
    clock: f32,
    strength: f32,
    round: border::Radius,
) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let text = theme.palette().text;
        let at = (clock * 0.7).fract();
        let low = text.scale_alpha(0.07 * strength);
        let high = text.scale_alpha(0.16 * strength);
        // It enters and leaves outside the ends, where a gradient cannot have a stop.
        let mut light = Linear::new(Degrees(90.0));
        #[allow(clippy::cast_precision_loss)]
        for stop in (0..8).map(|n| n as f32 / 7.0) {
            let near = 1.0 - ((stop - (at * 1.6 - 0.3)).abs() / 0.3).min(1.0);
            let alpha = low.a + (high.a - low.a) * near;
            light = light.add_stop(stop, Color { a: alpha, ..text });
        }
        container::Style {
            background: Some(Gradient::Linear(light).into()),
            border: Border {
                radius: round,
                ..Border::default()
            },
            ..container::Style::default()
        }
    }
}

/// A short piece of the accent that runs along a line.
pub fn sweep(clock: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let accent = theme.palette().primary;
        let at = (clock * 0.9).fract() * 1.6 - 0.3;
        let mut line = Linear::new(Degrees(90.0));
        #[allow(clippy::cast_precision_loss)]
        for stop in (0..8).map(|n| n as f32 / 7.0) {
            let near = 1.0 - ((stop - at).abs() / 0.3).min(1.0);
            line = line.add_stop(stop, accent.scale_alpha(0.15 + 0.85 * near));
        }
        container::Style::default().background(Gradient::Linear(line))
    }
}

pub fn notice(bad: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let p = theme.palette();
        let colour = if bad { p.danger } else { p.success };
        container::Style::default()
            .background(mix(p.background, colour, 0.12))
            .border(
                border::rounded(LARGE)
                    .width(1)
                    .color(mix(p.background, colour, 0.3)),
            )
    }
}

/// A message above the page.
pub fn toast(bad: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| notice(bad)(theme).shadow(shade(theme, 28.0))
}

/// A small label.
pub fn chip(ink: fn(&Theme) -> Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let colour = mix(theme.palette().background, ink(theme), 0.16);
        container::Style::default()
            .background(colour)
            .border(border::rounded(99))
    }
}

pub fn plate(theme: &Theme) -> container::Style {
    container::Style::default()
        .background(tint(theme, 0.16))
        .border(border::rounded(ROUND))
}

pub fn swatch(colour: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        container::Style::default().background(colour).border(
            border::rounded(99)
                .width(2)
                .color(theme.palette().background),
        )
    }
}

pub fn filled(ink: fn(&Theme) -> Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        container::Style::default()
            .background(ink(theme))
            .border(border::rounded(99))
    }
}

// What can be pressed.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The one thing most people come for.
    Main,
    Danger,
    Plain,
    /// Only words, until the mouse is on it.
    Bare,
    /// One of several, and whether it is the chosen one.
    Pill(bool),
    /// A row of the sidebar, and whether it is where the user is.
    Row(bool),
    Tab(bool),
}

impl Look {
    /// The colour of its words and icon.
    pub fn ink(self, theme: &Theme, works: bool) -> Color {
        let p = theme.palette();
        match self {
            _ if !works => tone(theme, 0.42),
            Look::Main | Look::Pill(true) => p.warning,
            Look::Danger => on(p.danger),
            Look::Tab(true) => p.primary,
            Look::Bare | Look::Tab(false) => tone(theme, 0.75),
            Look::Plain | Look::Pill(false) | Look::Row(_) => p.text,
        }
    }

    pub fn style(self, theme: &Theme, status: button::Status) -> button::Style {
        let p = theme.palette();
        let works = status != button::Status::Disabled;
        let (hovered, pressed) = (
            status == button::Status::Hovered,
            status == button::Status::Pressed,
        );
        let over = if pressed {
            0.16
        } else if hovered {
            0.09
        } else {
            0.0
        };
        let round = match self {
            Look::Pill(_) => 99.0,
            _ => ROUND,
        };
        let mut out = button::Style {
            background: None,
            text_color: self.ink(theme, works),
            border: border::rounded(round),
            ..button::Style::default()
        };
        let solid = match self {
            Look::Main | Look::Pill(true) => Some(p.primary),
            Look::Danger => Some(p.danger),
            _ => None,
        };
        if let Some(colour) = solid {
            out.background = Some(if works {
                mix(colour, self.ink(theme, true), over).into()
            } else {
                tone(theme, 0.08).into()
            });
            if hovered && self != Look::Pill(true) {
                // It glows in its own colour.
                out.shadow = Shadow {
                    color: colour.scale_alpha(0.45),
                    offset: Vector::new(0.0, 3.0),
                    blur_radius: 14.0,
                };
            }
            return out;
        }
        match self {
            Look::Plain | Look::Pill(_) => {
                out.background = Some(mix(surface(theme), p.text, over * 0.6).into());
                out.border = out.border.width(1).color(if hovered {
                    mix(tone(theme, 0.2), p.primary, 0.6)
                } else {
                    tone(theme, 0.14)
                });
            }
            Look::Row(true) => out.background = Some(tint(theme, 0.17).into()),
            _ if over > 0.0 => out.background = Some(tone(theme, over).into()),
            _ => {}
        }
        out
    }
}

/// A card that is one large button. It rises a little under the mouse.
pub fn card(theme: &Theme, status: button::Status) -> button::Style {
    glowing(theme.palette().primary)(theme, status)
}

/// The same with a light of another colour.
pub fn glowing(light: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let up = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(surface(theme).into()),
            text_color: theme.palette().text,
            border: border::rounded(LARGE).width(1).color(if up {
                light
            } else {
                tone(theme, 0.09)
            }),
            shadow: if up {
                Shadow {
                    color: light.scale_alpha(0.38),
                    offset: Vector::new(0.0, 8.0),
                    blur_radius: 28.0,
                }
            } else {
                shade(theme, 6.0)
            },
            ..button::Style::default()
        }
    }
}

/// A card that is one of several to choose from.
pub fn option(chosen: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut out = card(theme, status);
        out.shadow = Shadow::default();
        if chosen {
            out.background = Some(tint(theme, 0.14).into());
            out.border = border::rounded(LARGE)
                .width(2)
                .color(theme.palette().primary);
        }
        out
    }
}

/// The same in the colours it stands for.
pub fn sample(
    ground: Color,
    ink: Color,
    chosen: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| button::Style {
        background: Some(ground.into()),
        text_color: ink,
        ..option(chosen)(theme, status)
    }
}

/// A round colour to choose.
pub fn dot(colour: Color, chosen: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let over = status == button::Status::Hovered;
        let ring = if chosen {
            theme.palette().text
        } else {
            tone(theme, if over { 0.5 } else { 0.14 })
        };
        button::Style {
            background: Some(colour.into()),
            border: border::rounded(99)
                .width(if chosen { 3 } else { 1 })
                .color(ring),
            ..button::Style::default()
        }
    }
}

/// The edge of the monitor that a new rice is shown on.
pub fn monitor(theme: &Theme) -> container::Style {
    container::Style::default()
        .background(color!(0x0b0d10))
        .border(border::rounded(ROUND).width(1).color(tone(theme, 0.25)))
        .shadow(shade(theme, 20.0))
}

/// A button on top of a picture.
pub fn glass(_: &Theme, status: button::Status) -> button::Style {
    let strength = if status == button::Status::Active {
        0.5
    } else {
        0.7
    };
    button::Style {
        background: Some(Color::BLACK.scale_alpha(strength).into()),
        text_color: Color::WHITE,
        border: border::rounded(99),
        ..button::Style::default()
    }
}

/// A button that is only the picture inside it.
pub fn bare(theme: &Theme, _: button::Status) -> button::Style {
    button::Style {
        text_color: theme.palette().text,
        ..button::Style::default()
    }
}

pub fn field(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let p = theme.palette();
    let edge = match status {
        text_input::Status::Focused { .. } => p.primary,
        text_input::Status::Hovered => tone(theme, 0.35),
        _ => tone(theme, 0.16),
    };
    let width = if matches!(status, text_input::Status::Focused { .. }) {
        2.0
    } else {
        1.0
    };
    text_input::Style {
        background: surface(theme).into(),
        border: border::rounded(ROUND).width(width).color(edge),
        placeholder: tone(theme, 0.5),
        ..text_input::default(theme, status)
    }
}

pub fn toggle(theme: &Theme, status: toggler::Status) -> toggler::Style {
    let p = theme.palette();
    let (on_now, works) = match status {
        toggler::Status::Active { is_toggled } | toggler::Status::Hovered { is_toggled } => {
            (is_toggled, true)
        }
        toggler::Status::Disabled { is_toggled } => (is_toggled, false),
    };
    let ground = match (on_now, works) {
        (true, true) => p.primary,
        (true, false) => tint(theme, 0.6),
        (false, _) => tone(theme, 0.22),
    };
    toggler::Style {
        background: ground.into(),
        foreground: if on_now { p.warning } else { surface(theme) }.into(),
        ..toggler::default(theme, status)
    }
}

/// Only a thin line, that is clearer under the mouse.
pub fn scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let used = !matches!(status, scrollable::Status::Active { .. });
    let mut out = scrollable::default(theme, status);
    out.vertical_rail.background = None;
    out.vertical_rail.scroller = scrollable::Scroller {
        background: tone(theme, if used { 0.45 } else { 0.22 }).into(),
        border: border::rounded(99),
    };
    out
}

/// Black or white, whichever is easier to read on a colour.
fn on(background: Color) -> Color {
    let black = color!(0x11151c);
    if black.relative_contrast(background) > Color::WHITE.relative_contrast(background) {
        black
    } else {
        Color::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_accent_can_be_read() {
        for dark in [true, false] {
            for accent in [0x000000, 0xffffff, 0xffff00, 0xf7a8c4, 0x101030, 0x8fb996] {
                let [_, r, g, b] = u32::to_be_bytes(accent);
                let p = palette(dark, Color::from_rgb8(r, g, b));
                assert!(
                    p.primary.relative_contrast(p.background) >= 4.5,
                    "{accent:x}"
                );
                assert!(p.warning.relative_contrast(p.primary) >= 4.0, "{accent:x}");
            }
        }
    }
}
