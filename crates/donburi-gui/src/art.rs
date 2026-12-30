//! A small drawing of a desktop in an environment's own colours, with the parts it has. It
//! stands in for a screenshot, and tells environments apart in the list.

use std::collections::BTreeMap;

use donburi_core::{
    common::Role,
    pantry::Listing,
    starter::{self, Plan, Shape},
};
use iced::{
    Color, Point, Rectangle, Renderer, Size, Theme,
    border::Radius,
    mouse,
    widget::canvas::{Frame, Geometry, Path, Program, Stroke},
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

/// How the desktop of a new rice will look: its wallpaper, bar, windows and a notification.
pub struct Sketch<'a>(pub &'a Plan);

impl<Message> Program<Message> for Sketch<'_> {
    type State = ();

    #[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let plan = self.0;
        let set = plan.set();
        let mut frame = Frame::new(renderer, bounds.size());
        let Size { width, height } = bounds.size();
        let get = |c: &str| c.parse().unwrap_or(Color::BLACK);
        let (ground, raised, text, dim) = (
            get(set.background),
            get(set.surface),
            get(set.text),
            get(set.dim),
        );
        let accent: Color = plan.accent().parse().unwrap_or(raised);
        // An own picture is shown below this one.
        if plan.picture.is_none() {
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), ground);
        }
        if plan.picture.is_none() {
            for (shape, [r, g, b]) in starter::scene(plan) {
                let colour = Color::from_rgb8(r, g, b);
                match shape {
                    Shape::Disc { x, y, r } => {
                        let disc = Path::circle(Point::new(x * height, y * height), r * height);
                        frame.fill(&disc, colour);
                    }
                    Shape::Ring { x, y, r, wide } => {
                        let middle = (r - wide / 2.0) * height;
                        let ring = Path::circle(Point::new(x * height, y * height), middle);
                        let line = Stroke::default()
                            .with_width(wide * height)
                            .with_color(colour);
                        frame.stroke(&ring, line);
                    }
                    Shape::Hill { .. } => {
                        let hill = Path::new(|p| {
                            p.move_to(Point::new(0.0, height));
                            for n in 0..=80 {
                                let x = width * n as f32 / 80.0;
                                p.line_to(Point::new(x, shape.top(x / height) * height));
                            }
                            p.line_to(Point::new(width, height));
                            p.close();
                        });
                        frame.fill(&hill, colour);
                    }
                }
            }
        }
        // One pixel of a screen that is 1080 high, and a little more, or the lines would vanish.
        let u = height / 1080.0 * 1.5;
        let gap = f32::from(plan.gaps) * u;
        let round = f32::from(plan.corners) * u;
        let line = 2.0 * u;

        // The bar, and what it leaves for the windows.
        let (mut top, mut left, mut bottom) = (0.0, 0.0, height);
        let bar = match plan.shell.as_str() {
            "waybar" => plan.bar.as_str(),
            starter::NONE => "",
            "polybar" => "top",
            _ => "floating",
        };
        let away = (f32::from(plan.gaps).max(8.0)) * u;
        let tall = if ["floating", "islands"].contains(&bar) {
            38.0 * u
        } else {
            32.0 * u
        };
        let small = (round - 4.0 * u).max(0.0);
        match bar {
            "floating" | "islands" => {
                let w = width - 2.0 * away;
                let pieces = if bar == "floating" {
                    vec![(away, w)]
                } else {
                    vec![
                        (away, 100.0 * u),
                        (width / 2.0 - 70.0 * u, 140.0 * u),
                        (width - away - 170.0 * u, 170.0 * u),
                    ]
                };
                for (x, w) in pieces {
                    let edge = 2.0 * line;
                    block(&mut frame, x, away, w, tall, round, raised);
                    block(
                        &mut frame,
                        x + line,
                        away + line,
                        w - edge,
                        tall - edge,
                        round - line,
                        ground,
                    );
                }
                top = away + tall;
                words(
                    &mut frame,
                    away,
                    away,
                    w,
                    tall,
                    u,
                    small,
                    [text, dim, accent],
                );
            }
            "top" | "bottom" => {
                let y = if bar == "top" { 0.0 } else { height - tall };
                block(&mut frame, 0.0, y, width, tall, 0.0, ground);
                let edge = if bar == "top" { tall - u } else { y };
                block(&mut frame, 0.0, edge, width, u, 0.0, raised);
                words(&mut frame, 0.0, y, width, tall, u, 0.0, [text, dim, accent]);
                if bar == "top" {
                    top = tall;
                } else {
                    bottom = y;
                }
            }
            "side" => {
                let w = 48.0 * u;
                block(&mut frame, 0.0, 0.0, w, height, 0.0, ground);
                block(
                    &mut frame,
                    8.0 * u,
                    10.0 * u,
                    32.0 * u,
                    30.0 * u,
                    small,
                    accent,
                );
                for n in 0..2 {
                    let y = (58.0 + 34.0 * n as f32) * u;
                    block(&mut frame, 20.0 * u, y, 8.0 * u, 8.0 * u, 4.0 * u, text);
                }
                let y = height - 58.0 * u;
                block(&mut frame, 8.0 * u, y, 32.0 * u, 48.0 * u, small, accent);
                left = w;
            }
            _ => {}
        }

        // Two windows, the first one in use. The second leaves room for the wallpaper.
        let free = plan.compositor == "labwc";
        let (x, y) = (left + gap, top + gap);
        let w = (width - left - 3.0 * gap) / 2.0;
        let h = bottom - top - 2.0 * gap;
        let mut windows = [
            (x, y, w, h, accent),
            (x + w + gap, y + h * 0.56, w, h * 0.44, raised),
        ];
        // Not in tiles, but wherever they were put, with a title.
        let title = if free { 30.0 * u } else { 0.0 };
        if free {
            windows = [
                (width * 0.44, y + h * 0.42, w * 0.96, h * 0.5, raised),
                (width * 0.08, y + h * 0.1, w * 1.1, h * 0.66, accent),
            ];
        }
        for (x, y, w, h, edge) in windows {
            block(&mut frame, x, y, w, h, round, edge);
            let inner = (round - line).max(0.0);
            let (w, h) = (w - 2.0 * line, h - 2.0 * line);
            block(&mut frame, x + line, y + line, w, h, inner, ground);
            if free {
                let (y, long) = (y + 15.0 * u, 120.0 * u);
                let middle = x + (w - long) / 2.0;
                block(&mut frame, middle, y, long, 6.0 * u, 3.0 * u, dim);
                for n in 0..3 {
                    let x = x + w - (18.0 + 22.0 * n as f32) * u;
                    block(&mut frame, x, y - 2.0 * u, 9.0 * u, 9.0 * u, 2.0 * u, text);
                }
            }
            let each = set.terminal[1..7].iter().map(|c| get(c));
            for (n, colour) in [accent, text, text].into_iter().chain(each).enumerate() {
                let share = [0.3, 0.62, 0.46, 0.2, 0.34, 0.27, 0.4, 0.22, 0.3][n];
                let down = y + title + (24.0 + 26.0 * n as f32) * u;
                if down + 20.0 * u < y + h {
                    block(
                        &mut frame,
                        x + 20.0 * u,
                        down,
                        w * share,
                        8.0 * u,
                        4.0 * u,
                        colour,
                    );
                }
            }
        }
        if plan.notifications != starter::NONE || plan.is_complete_shell() {
            let (w, h) = (300.0 * u, 74.0 * u);
            let (x, y) = (width - w - 26.0 * u, top + gap + 14.0 * u);
            let inner = (round - line).max(0.0);
            block(&mut frame, x, y, w, h, round, accent);
            let edge = 2.0 * line;
            block(
                &mut frame,
                x + line,
                y + line,
                w - edge,
                h - edge,
                inner,
                ground,
            );
            for (n, w) in [110.0, 210.0].into_iter().enumerate() {
                let y = y + (22.0 + 24.0 * n as f32) * u;
                block(&mut frame, x + 18.0 * u, y, w * u, 8.0 * u, 4.0 * u, text);
            }
        }
        vec![frame.into_geometry()]
    }
}

fn block(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, round: f32, colour: Color) {
    let round = round.min(h / 2.0).min(w / 2.0).max(0.0);
    let size = Size::new(w.max(0.5), h.max(0.5));
    let path = Path::rounded_rectangle(Point::new(x, y), size, round.into());
    frame.fill(&path, colour);
}

/// What is on a bar: workspaces, a clock, and a few words at the end.
#[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
fn words(
    frame: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    tall: f32,
    u: f32,
    round: f32,
    [text, dim, accent]: [Color; 3],
) {
    let middle = y + tall / 2.0 - 4.0 * u;
    let mut word = |x: f32, w: f32, colour| block(frame, x, middle, w, 8.0 * u, 4.0 * u, colour);
    word(x + 46.0 * u, 8.0 * u, text);
    word(x + 72.0 * u, 8.0 * u, dim);
    word(x + w / 2.0 - 45.0 * u, 90.0 * u, text);
    for n in 0..3 {
        word(x + w - (50.0 + 48.0 * n as f32) * u, 32.0 * u, dim);
    }
    let (x, y) = (x + 5.0 * u, y + 5.0 * u);
    block(frame, x, y, 28.0 * u, tall - 10.0 * u, round, accent);
}
