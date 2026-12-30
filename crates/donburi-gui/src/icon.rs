//! Small line drawings for buttons and lists, in the colour of the words beside them.

use std::{collections::BTreeMap, sync::LazyLock};

use iced::{
    Color, Element, Radians, Rotation, Theme,
    widget::{
        Svg,
        svg::{self, Handle},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Icon {
    Box,
    Check,
    Copy,
    Down,
    Eye,
    File,
    Folder,
    Grid,
    Login,
    Logout,
    Pencil,
    Plus,
    Refresh,
    Screen,
    Search,
    Share,
    Sliders,
    Spinner,
    Trash,
    Undo,
    Up,
    Warning,
}

/// What is inside a square of 24, drawn with a line of 2.
const SHAPES: [(Icon, &str); 22] = [
    (Icon::Box, "M4 8l8-4 8 4v8l-8 4-8-4z M4 8l8 4 8-4 M12 12v8"),
    (Icon::Check, "M5 12.5l4.5 4.5L19 7.5"),
    (Icon::Copy, "M9 9h11v11H9z M15 9V4H4v11h5"),
    (Icon::Down, "M12 4v11 M7 10.5l5 5 5-5 M5 20h14"),
    (
        Icon::Eye,
        "M2.5 12C5 7.5 8.5 5.5 12 5.5s7 2 9.5 6.5c-2.5 4.5-6 6.5-9.5 6.5S5 16.5 2.5 12z M14.5 12a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z",
    ),
    (Icon::File, "M6 3h8l5 5v13H6z M14 3v5h5"),
    (Icon::Folder, "M3 6h6l2 3h10v10H3z"),
    (
        Icon::Grid,
        "M4 4h6v6H4z M14 4h6v6h-6z M4 14h6v6H4z M14 14h6v6h-6z",
    ),
    (Icon::Login, "M13 4h6v16h-6 M4 12h10 M10 8l4 4-4 4"),
    (Icon::Logout, "M11 4H5v16h6 M10 12h10 M16 8l4 4-4 4"),
    (
        Icon::Pencil,
        "M4 20l1-4.5L16 4.5l3.5 3.5L8.5 19z M13.5 7l3.5 3.5",
    ),
    (Icon::Plus, "M12 5v14 M5 12h14"),
    (
        Icon::Refresh,
        "M20 12a8 8 0 1 1-2.4-5.7L20 8.5 M20 4v4.5h-4.5",
    ),
    (Icon::Screen, "M3 5h18v12H3z M8 21h8 M12 17v4"),
    (
        Icon::Search,
        "M17 10.5a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0z M15.5 15.5L20 20",
    ),
    (Icon::Share, "M12 15V4 M7.5 8L12 3.5 16.5 8 M5 13v7h14v-7"),
    (
        Icon::Sliders,
        "M4 7h9 M19 7h1 M4 17h1 M11 17h9 M19 7a3 3 0 1 1-6 0 3 3 0 0 1 6 0z M11 17a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
    ),
    (Icon::Spinner, "M12 3.5a8.5 8.5 0 1 1-8.5 8.5"),
    (
        Icon::Trash,
        "M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v5 M14 11v5",
    ),
    (Icon::Undo, "M8 5L4 9l4 4 M4 9h10a5.5 5.5 0 0 1 0 11H9"),
    (Icon::Up, "M12 20V9 M7 13.5l5-5 5 5 M5 4h14"),
    (Icon::Warning, "M12 4L2.5 20h19z M12 10v4.5 M12 17.2v.1"),
];

static HANDLES: LazyLock<BTreeMap<Icon, Handle>> = LazyLock::new(|| {
    let draw = |shape: &str| {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path d=\"{shape}\" fill=\"none\" stroke=\"#000\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>"
        );
        Handle::from_memory(svg.into_bytes())
    };
    SHAPES
        .iter()
        .map(|(icon, shape)| (*icon, draw(shape)))
        .collect()
});

static LOGO: LazyLock<Handle> =
    LazyLock::new(|| Handle::from_memory(include_bytes!("../../../assets/donburi.svg").as_slice()));

fn sized<'a>(handle: Handle, size: f32) -> Svg<'a> {
    Svg::new(handle).width(size).height(size)
}

pub fn icon<'a, M: 'a>(
    which: Icon,
    size: f32,
    colour: impl Fn(&Theme) -> Color + 'a,
) -> Element<'a, M> {
    sized(HANDLES[&which].clone(), size)
        .style(move |theme, _| svg::Style {
            color: Some(colour(theme)),
        })
        .into()
}

/// Turns once a second.
pub fn spinner<'a, M: 'a>(
    size: f32,
    clock: f32,
    colour: impl Fn(&Theme) -> Color + 'a,
) -> Element<'a, M> {
    sized(HANDLES[&Icon::Spinner].clone(), size)
        .rotation(Rotation::Floating(Radians(
            clock.fract() * std::f32::consts::TAU,
        )))
        .style(move |theme, _| svg::Style {
            color: Some(colour(theme)),
        })
        .into()
}

pub fn logo<'a, M: 'a>(size: f32) -> Element<'a, M> {
    sized(LOGO.clone(), size).into()
}
