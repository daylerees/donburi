//! A small drawing of a desktop in an environment's own colours, with the parts it has. It
//! stands in for a screenshot, and tells environments apart in the list.

use std::collections::BTreeMap;

use donburi_core::{common::Role, pantry::Listing};
use iced::{
    Color, Point, Rectangle, Renderer, Size, Theme,
    border::Radius,
    mouse,
    widget::canvas::{Frame, Geometry, Path, Program},
};

use crate::jobs::Item;

pub struct Desk {
    background: Color,
    surface: Color,
    text: Color,
    accent: Color,
    bar: bool,
    dock: bool,
    notice: bool,
    round: Option<Radius>,
    /// How much of it is there, from 0 to 1.
    shown: f32,
}

impl Desk {
    pub fn new(item: &Item) -> Self {
        let on = item.parts.iter().filter(|p| p.on);
        let roles: Vec<_> = on.flat_map(|p| p.roles.iter().copied()).collect();
        Desk::of(&item.env.manifest.appearance.palette, &roles)
    }

    /// For a rice that has no picture in its pantry.
    pub fn listed(rice: &Listing, roles: &[Role]) -> Self {
        Desk::of(&rice.palette, roles)
    }

    pub fn of(palette: &BTreeMap<String, String>, roles: &[Role]) -> Self {
        let has = |role| roles.contains(&role);
        let get = |name, or| colour(palette, name).unwrap_or(or);
        // Greys, so that a package without colours is not shown as if it had some.
        let background = get("background", Color::from_rgb8(0x5b, 0x62, 0x6c));
        let text = get("text", Color::from_rgb8(0xe6, 0xe8, 0xeb));
        Desk {
            background,
            surface: get("surface", Color::from_rgb8(0x3f, 0x45, 0x4e)),
            text,
            accent: get("accent", Color::from_rgb8(0xa9, 0xb0, 0xba)),
            bar: has(Role::Bar),
            dock: has(Role::Dock),
            notice: has(Role::Notifications),
            round: None,
            shown: 1.0,
        }
    }

    pub fn shown(mut self, shown: f32) -> Self {
        self.shown *= shown;
        self
    }

    /// With these corners, where it fills something else.
    pub fn round(mut self, round: impl Into<Radius>) -> Self {
        self.round = Some(round.into());
        self
    }
}

/// A colour of a palette, if it has it.
pub fn colour(palette: &BTreeMap<String, String>, name: &str) -> Option<Color> {
    palette.get(name)?.parse().ok()
}

impl<Message> Program<Message> for Desk {
    type State = ();

    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let Size { width, height } = bounds.size();
        // Everything is in parts of the height, so it looks the same small and large.
        let u = height / 100.0;
        let mut block = |x: f32, y: f32, w: f32, h: f32, round: Radius, colour: Color| {
            let path =
                Path::rounded_rectangle(Point::new(x, y), Size::new(w.max(1.0), h.max(1.0)), round);
            frame.fill(&path, colour.scale_alpha(self.shown));
        };
        block(
            0.0,
            0.0,
            width,
            height,
            self.round
                .unwrap_or_else(|| ((4.0 * u).clamp(3.0, 6.0)).into()),
            self.background,
        );
        let mut top = 7.0 * u;
        if self.bar {
            block(
                4.0 * u,
                4.0 * u,
                width - 8.0 * u,
                8.0 * u,
                (2.0 * u).into(),
                self.surface,
            );
            block(
                7.0 * u,
                6.5 * u,
                9.0 * u,
                3.0 * u,
                (1.5 * u).into(),
                self.accent,
            );
            for n in 0..2 {
                block(
                    (19.0 + 6.0 * n as f32) * u,
                    6.5 * u,
                    3.0 * u,
                    3.0 * u,
                    (1.5 * u).into(),
                    self.text,
                );
            }
            block(
                width - 24.0 * u,
                6.5 * u,
                17.0 * u,
                3.0 * u,
                (1.5 * u).into(),
                self.text,
            );
            top = 18.0 * u;
        }
        let bottom = if self.dock { 82.0 * u } else { 93.0 * u };
        let gap = 5.0 * u;
        let left = (width - 14.0 * u - gap) * 0.58;
        let tall = bottom - top;
        let right = 7.0 * u + left + gap;
        block(7.0 * u, top, left, tall, (2.5 * u).into(), self.surface);
        block(
            right,
            top,
            width - right - 7.0 * u,
            tall,
            (2.5 * u).into(),
            self.surface,
        );
        for (n, share) in [0.42, 0.66, 0.3, 0.55].into_iter().enumerate() {
            let y = top + (9.0 + 9.0 * n as f32) * u;
            let colour = if n == 0 { self.accent } else { self.text };
            block(13.0 * u, y, left * share, 2.5 * u, (1.2 * u).into(), colour);
        }
        if self.notice {
            let w = 38.0 * u;
            block(
                width - w - 11.0 * u,
                top + 4.0 * u,
                w,
                15.0 * u,
                (2.0 * u).into(),
                self.background,
            );
            block(
                width - w - 7.0 * u,
                top + 8.0 * u,
                7.0 * u,
                7.0 * u,
                (3.5 * u).into(),
                self.accent,
            );
            block(
                width - w + 4.0 * u,
                top + 10.5 * u,
                20.0 * u,
                2.5 * u,
                (1.2 * u).into(),
                self.text,
            );
        }
        if self.dock {
            let w = 50.0 * u;
            block(
                (width - w) / 2.0,
                86.0 * u,
                w,
                10.0 * u,
                (3.0 * u).into(),
                self.surface,
            );
            for n in 0..5 {
                let x = (width - w) / 2.0 + (4.0 + 9.0 * n as f32) * u;
                block(x, 88.0 * u, 6.0 * u, 6.0 * u, (2.0 * u).into(), self.accent);
            }
        }
        vec![frame.into_geometry()]
    }
}
