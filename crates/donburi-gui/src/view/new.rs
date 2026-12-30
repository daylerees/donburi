//! A new rice: from a few choices with a drawing that follows them, or from an environment.

use donburi_core::{
    manifest::ColorScheme,
    starter::{self, Choice, Colors, Plan},
};
use iced::{
    Center, Color, Fill,
    widget::{button, canvas, column, container, row, slider, space, stack, text},
};

use super::parts::{Frame, View, act, bold, clean, field, heading, panel, press, small};
use crate::{
    app::{App, Browse, FIELD, Go, Message, Want},
    art::{Desk, Sketch},
    icon::{Icon, icon},
    jobs::{Item, THUMB, wallpaper},
    style::{self, GAP, Look, ROUND},
};

/// The height of the drawing, which has the shape of most screens.
const HIGH: f32 = 230.0;

impl App {
    /// The name and the button, beside what the rice will look like.
    pub fn new_rice_top(&self) -> View<'_> {
        let begin = &self.begin;
        let from = self.copied_item();
        let picture: View<'_> = match from {
            Some(item) if begin.copying => self.thumb(item, HIGH, 4.0),
            _ if begin.copying => self.blank(Fill, HIGH, 4.0),
            _ => {
                let below = begin.plan.picture.as_ref().map(|path| {
                    let empty = Desk::of(&begin.plan.palette(), &[]);
                    let frame = Frame::new(HIGH, 0.0).expected(true);
                    self.shot(&wallpaper(path), empty, frame)
                });
                let above = canvas(Sketch(&begin.plan)).width(Fill).height(HIGH);
                stack![below, above].width(Fill).height(HIGH).into()
            }
        };
        let screen = container(picture)
            .width(HIGH * 16.0 / 9.0 + 16.0)
            .padding(8)
            .style(style::monitor);
        let named = !self.field.trim().is_empty();
        let ready = named && (!begin.copying || from.is_some());
        let about = match (begin.copying, from) {
            (true, Some(item)) => Some(format!(
                "A copy of {}, with your changes in it.",
                item.env.manifest.package.name
            )),
            (true, None) => Some("Choose the rice to start from.".into()),
            (false, _) => missing(&begin.plan, begin.installed.as_ref()),
        };
        let name = field("Quiet Forest, or sam/Quiet Forest to share it", &self.field)
            .id(FIELD)
            .on_input_maybe(self.busy.is_none().then_some(Message::Field))
            .on_submit_maybe(self.free(Message::Submit).filter(|_| ready));
        row![
            screen,
            column![
                text("New rice").size(26).font(bold()),
                name,
                small("It goes on the login screen, for which you may be asked for your password. Choose it there to work on it."),
                about.map(small),
                space().height(Fill),
                self.answers("Make it", Look::Main, ready),
            ]
            .spacing(10)
            .height(HIGH + 16.0)
            .width(Fill),
        ]
        .spacing(26)
        .into()
    }

    pub fn new_rice(&self) -> View<'_> {
        let copying = self.begin.copying;
        let ways = row![
            press(
                "From scratch",
                Look::Pill(!copying),
                self.free(Message::Copying(false))
            ),
            press(
                "From a rice you have",
                Look::Pill(copying),
                self.free(Message::Copying(true))
            ),
        ]
        .spacing(8);
        let rest = if copying {
            self.rices()
        } else {
            self.choices()
        };
        column![ways, rest].spacing(20).into()
    }

    fn thumb<'a>(&'a self, item: &'a Item, height: f32, round: f32) -> View<'a> {
        let id = item.env.id().to_owned();
        let first = item.env.manifest.package.previews.first();
        // The large picture is only read for the environment that is looked at.
        let large = first.map(|p| (id.clone(), p.file.clone()));
        let key = large
            .filter(|key| height > 150.0 && self.is_ready(key))
            .unwrap_or_else(|| (id.clone(), THUMB.to_owned()));
        let frame = Frame::new(height, round).expected(first.is_some());
        let shot = self.shot(&key, Desk::new(item), frame);
        match first {
            Some(p) => self.lazy(shot, Want::Thumb(id), &p.file),
            None => shot,
        }
    }

    /// The environments that a new one can start from.
    fn rices(&self) -> View<'_> {
        let find = |words| {
            act(
                Icon::Grid,
                words,
                Look::Plain,
                self.free(Message::Go(Go::Pantry)),
            )
        };
        if self.items.is_empty() {
            return column![
                small("You have none yet. Add one from the pantry first, and come back to make it your own."),
                find("Open the pantry"),
            ]
            .spacing(14)
            .into();
        }
        let each = self.items.iter().map(|item| -> View<'_> {
            let chosen = self.begin.from.as_deref() == Some(item.env.id());
            let p = &item.env.manifest.package;
            let words = column![
                text(clean(&p.name)).size(15).font(bold()),
                small(format!("{}, {}", item.compositor, p.authors.join(", "))),
            ]
            .spacing(2);
            button(column![self.thumb(item, 130.0, ROUND), words].spacing(10))
                .width(264)
                .padding(10)
                .style(style::option(chosen))
                .on_press_maybe(self.free(Message::CopyOf(item.env.id().to_owned())))
                .into()
        });
        column![
            row(each).spacing(14).wrap().vertical_spacing(14),
            row![
                small("Want to start from another one? Add it from the pantry first."),
                find("Open the pantry")
            ]
            .spacing(GAP)
            .align_y(Center)
        ]
        .spacing(20)
        .into()
    }

    fn choices(&self) -> View<'_> {
        let plan = &self.begin.plan;
        let set = plan.set();
        let shell_does_it = plan.is_complete_shell();
        let bars = (plan.shell == "waybar").then(|| {
            column![
                heading("Bar"),
                self.pills(starter::BARS, &plan.bar, |p, id| p.bar = id)
            ]
            .spacing(10)
        });
        let programs: View<'_> = if shell_does_it {
            small("Noctalia starts apps and shows notifications by itself.")
        } else {
            column![
                heading("Launcher"),
                self.options(starter::LAUNCHERS, &plan.launcher, |p, id| p.launcher = id),
                space().height(6),
                heading("Notifications"),
                self.options(starter::NOTIFICATIONS, &plan.notifications, |p, id| {
                    p.notifications = id;
                }),
            ]
            .spacing(10)
            .into()
        };
        let part = |name: &str, inside| column![heading(name), inside].spacing(10);
        column![
            part(
                "Window manager",
                self.options(starter::COMPOSITORS, &plan.compositor, |p, id| {
                    p.compositor = id;
                })
            ),
            part(
                "Shell",
                self.options(starter::SHELLS, &plan.shell, |p, id| p.shell = id)
            ),
            bars,
            programs,
            part(
                "Terminal",
                self.options(starter::TERMINALS, &plan.terminal, |p, id| p.terminal = id)
            ),
            part("Colours", self.colours(plan)),
            panel(
                column![
                    part("Accent", self.accents(plan, set)),
                    row![
                        self.amount("Corners", plan.corners, |p, n| p.corners = n),
                        self.amount("Gaps", plan.gaps, |p, n| p.gaps = n),
                    ]
                    .spacing(30),
                    part(
                        "Font",
                        self.pills(starter::FONTS, &plan.font, |p, id| p.font = id)
                    ),
                    part("Wallpaper", self.wallpapers(plan)),
                ]
                .spacing(22)
            ),
        ]
        .spacing(26)
        .into()
    }

    /// The message for the plan with one thing changed.
    fn with(&self, change: impl FnOnce(&mut Plan)) -> Option<Message> {
        let mut plan = Box::new(self.begin.plan.clone());
        change(&mut plan);
        plan.settle();
        self.free(Message::Plan(plan))
    }

    /// Programs as cards, with whether they are here.
    fn options<'a>(
        &'a self,
        all: &'static [Choice],
        now: &str,
        set: fn(&mut Plan, String),
    ) -> View<'a> {
        let manager = &self.begin.plan.compositor;
        let card = |c: &'static Choice| -> View<'a> {
            let chosen = c.id == now;
            // A window manager can always be chosen, and the rest follows it.
            let works = starter::COMPOSITORS.contains(c) || starter::suits(manager, c.id);
            let here = self.begin.installed.as_ref().map(|i| i.contains(c.id));
            let state = match here {
                _ if !works => {
                    let name = starter::COMPOSITORS.iter().find(|m| m.id == manager);
                    let says = format!("Not with {}", name.map_or("this", |m| m.name));
                    Some(text(says).style(style::words(style::quiet_ink)))
                }
                Some(true) => Some(text("Installed").style(style::words(style::good_ink))),
                Some(false) if c.id != starter::NONE => {
                    Some(text("Not installed").style(style::words(style::quiet_ink)))
                }
                _ => None,
            };
            let mark = chosen.then(|| icon(Icon::Check, 16.0, style::accent_ink));
            button(
                column![
                    row![
                        container(text(c.name).size(15).font(bold())).width(Fill),
                        mark
                    ]
                    .align_y(Center),
                    small(c.about),
                    space().height(Fill),
                    state.map(|s| s.size(12)),
                ]
                .spacing(4),
            )
            .width(Fill)
            .height(116)
            .padding([13, 15])
            .style(style::option(chosen))
            .on_press_maybe(self.with(|p| set(p, c.id.into())).filter(|_| works))
            .into()
        };
        // Rows of the same width, with empty places at the end of the last one.
        let across = if all.len() == 6 { 3 } else { 4.min(all.len()) };
        let rows = all.chunks(across).map(|some| -> View<'a> {
            let empty = (some.len()..across).map(|_| space().width(Fill).into());
            row(some.iter().map(card).chain(empty)).spacing(GAP).into()
        });
        column(rows).spacing(GAP).into()
    }

    fn pills<'a>(
        &'a self,
        all: &'static [Choice],
        now: &str,
        set: fn(&mut Plan, String),
    ) -> View<'a> {
        let each = all.iter().map(|c| {
            let message = self.with(|p| set(p, c.id.into()));
            press(c.name, Look::Pill(c.id == now), message)
        });
        row(each).spacing(8).wrap().into()
    }

    fn colours(&self, plan: &Plan) -> View<'_> {
        let each = starter::COLORS.iter().map(|c| -> View<'_> {
            let get = |c: &str| c.parse().unwrap_or(Color::BLACK);
            let dots = [c.accent]
                .into_iter()
                .chain(c.terminal[1..7].iter().copied().filter(|d| *d != c.accent))
                .take(6)
                .map(|d| {
                    let ground = get(c.background);
                    container(space())
                        .width(16)
                        .height(16)
                        .style(move |_| {
                            container::Style::default()
                                .background(get(d))
                                .border(iced::border::rounded(99).width(1).color(ground))
                        })
                        .into()
                });
            let kind = match c.scheme {
                ColorScheme::Dark => "Dark",
                ColorScheme::Light => "Light",
            };
            let chosen = c.id == plan.colors;
            button(
                column![
                    text(c.name).size(14).font(bold()),
                    row(dots).spacing(4),
                    text(kind).size(12)
                ]
                .spacing(8),
            )
            .width(196)
            .padding([13, 15])
            .style(style::sample(get(c.background), get(c.text), chosen))
            .on_press_maybe(self.with(|p| {
                p.colors = c.id.into();
                p.accent = None;
            }))
            .into()
        });
        row(each).spacing(GAP).wrap().vertical_spacing(GAP).into()
    }

    fn accents(&self, plan: &Plan, set: &'static Colors) -> View<'_> {
        let dots = set.accents().into_iter().map(|c| -> View<'_> {
            let colour = c.parse().unwrap_or(Color::BLACK);
            button(space())
                .width(32)
                .height(32)
                .style(style::dot(colour, c == plan.accent()))
                .on_press_maybe(self.with(|p| p.accent = Some(c.into())))
                .into()
        });
        let typed = self.begin.plan.accent.as_deref().unwrap_or_default();
        let own =
            field(set.accent, typed)
                .width(120)
                .on_input_maybe(self.busy.is_none().then_some(|to: String| {
                    let accent = Some(to.trim().to_owned()).filter(|t| !t.is_empty());
                    Message::Plan(Box::new(Plan {
                        accent,
                        ..self.begin.plan.clone()
                    }))
                }));
        row![row(dots).spacing(8), own, small("or your own")]
            .spacing(16)
            .align_y(Center)
            .into()
    }

    fn amount<'a>(&'a self, name: &'a str, now: u8, set: fn(&mut Plan, u8)) -> View<'a> {
        let says = match now {
            0 => "None".to_owned(),
            n => format!("{n} pixels"),
        };
        let slide = slider(0..=28, now, move |n| {
            let mut plan = Box::new(self.begin.plan.clone());
            set(&mut plan, n);
            Message::Plan(plan)
        });
        column![
            row![container(heading(name)).width(Fill), small(says)].align_y(Center),
            slide.height(20)
        ]
        .spacing(10)
        .width(Fill)
        .into()
    }

    fn wallpapers<'a>(&'a self, plan: &'a Plan) -> View<'a> {
        let drawn = starter::WALLPAPERS.iter().map(|c| {
            let message = self.with(|p| {
                p.wallpaper = c.id.into();
                p.picture = None;
            });
            let chosen = plan.picture.is_none() && c.id == plan.wallpaper;
            press(c.name, Look::Pill(chosen), message)
        });
        let own = press(
            "Your own picture",
            Look::Pill(plan.picture.is_some()),
            self.free(Message::Browse(Browse::Picture)),
        );
        let file = plan
            .picture
            .as_ref()
            .map(|p| small(format!("{} is copied into the rice.", p.display())));
        column![row(drawn.chain([own])).spacing(8).wrap(), file]
            .spacing(10)
            .into()
    }
}

/// Which of the chosen programs are not here, in a sentence.
fn missing(
    plan: &Plan,
    installed: Option<&std::collections::BTreeSet<&'static str>>,
) -> Option<String> {
    let installed = installed?;
    let mut chosen = vec![
        (starter::COMPOSITORS, &plan.compositor),
        (starter::SHELLS, &plan.shell),
        (starter::TERMINALS, &plan.terminal),
    ];
    if !plan.is_complete_shell() {
        chosen.push((starter::LAUNCHERS, &plan.launcher));
        chosen.push((starter::NOTIFICATIONS, &plan.notifications));
    }
    let names: Vec<_> = chosen
        .into_iter()
        .filter_map(|(all, id)| all.iter().find(|c| c.id == id))
        .filter(|c| c.id != starter::NONE && !installed.contains(c.id))
        .map(|c| c.name)
        .collect();
    (!names.is_empty()).then(|| format!("Not installed yet: {}.", names.join(", ")))
}
