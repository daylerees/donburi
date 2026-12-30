//! Colours and shapes. The window itself stays quiet, so that the environments give the colour.

use iced::{
    Border, Color, Theme, border, color,
    theme::Palette,
    widget::{button, container, text},
};

pub const GAP: f32 = 12.0;
const ROUND: f32 = 6.0;

pub fn theme(dark: bool) -> Theme {
    if dark {
        Theme::custom(
            "Donburi dark",
            Palette {
                background: color!(0x171b22),
                text: color!(0xe4e8ef),
                primary: color!(0x9db8ec),
                success: color!(0x9cc58f),
                warning: color!(0xe0b868),
                danger: color!(0xf09a90),
            },
        )
    } else {
        Theme::custom(
            "Donburi light",
            Palette {
                background: color!(0xf3f5f8),
                text: color!(0x1c2431),
                primary: color!(0x2f4d8c),
                success: color!(0x3d6b35),
                warning: color!(0x7d5700),
                danger: color!(0xa8322a),
            },
        )
    }
}

fn mix(a: Color, b: Color, amount: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * amount,
        g: a.g + (b.g - a.g) * amount,
        b: a.b + (b.b - a.b) * amount,
        a: 1.0,
    }
}

/// The background with some of the text colour in it.
fn tone(theme: &Theme, amount: f32) -> Color {
    let p = theme.palette();
    mix(p.background, p.text, amount)
}

/// Something raised above the background: white in the light theme.
fn surface(theme: &Theme) -> Color {
    if theme.palette().background.r > 0.5 {
        Color::WHITE
    } else {
        tone(theme, 0.05)
    }
}

pub fn quiet(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(tone(theme, 0.68)),
    }
}

pub fn bad(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().danger),
    }
}

pub fn good(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(theme.palette().success),
    }
}

pub fn sidebar(theme: &Theme) -> container::Style {
    container::Style::default().background(tone(theme, 0.05))
}

pub fn panel(theme: &Theme) -> container::Style {
    container::Style::default()
        .background(surface(theme))
        .border(border::rounded(ROUND).width(1).color(tone(theme, 0.12)))
}

pub fn notice(bad: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let p = theme.palette();
        let colour = if bad { p.danger } else { p.success };
        container::Style::default()
            .background(mix(p.background, colour, 0.12))
            .border(border::rounded(ROUND))
    }
}

fn filled(background: Color, text: Color, theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Active => background,
        button::Status::Hovered => mix(background, text, 0.12),
        button::Status::Pressed => mix(background, text, 0.2),
        button::Status::Disabled => tone(theme, 0.1),
    };
    button::Style {
        background: Some(background.into()),
        text_color: if status == button::Status::Disabled {
            tone(theme, 0.5)
        } else {
            text
        },
        border: border::rounded(ROUND),
        ..button::Style::default()
    }
}

pub fn main_button(theme: &Theme, status: button::Status) -> button::Style {
    let p = theme.palette();
    filled(p.primary, on(p.primary), theme, status)
}

pub fn danger_button(theme: &Theme, status: button::Status) -> button::Style {
    let p = theme.palette();
    filled(p.danger, on(p.danger), theme, status)
}

pub fn plain_button(theme: &Theme, status: button::Status) -> button::Style {
    let style = filled(surface(theme), theme.palette().text, theme, status);
    button::Style {
        border: Border {
            width: 1.0,
            color: tone(theme, 0.2),
            ..style.border
        },
        ..style
    }
}

/// A row in the list of environments.
pub fn entry(chosen: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let background = match status {
            _ if chosen && theme.palette().background.r > 0.5 => Some(Color::WHITE),
            _ if chosen => Some(tone(theme, 0.16)),
            button::Status::Hovered | button::Status::Pressed => Some(tone(theme, 0.1)),
            _ => None,
        };
        button::Style {
            background: background.map(Into::into),
            text_color: theme.palette().text,
            border: border::rounded(ROUND),
            ..button::Style::default()
        }
    }
}

/// Black or white, whichever is easier to read on a colour.
fn on(background: Color) -> Color {
    if background.relative_luminance() > 0.3 {
        color!(0x11151c)
    } else {
        Color::WHITE
    }
}
