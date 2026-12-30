//! An environment, or a welcome where there are none.

use donburi_core::{
    activation::{SelfStarter, State},
    login,
    packages::Need,
    pantry::News,
};
use iced::{
    Center, Fill, Theme,
    widget::{button, column, container, row, rule, space, text, toggler},
};

use super::banner::Banner;
use super::parts::{
    View, act, body, bold, chip, clean, code, divided, heading, list, notice, panel, press, small,
    tile,
};
use crate::{
    app::{App, Go, Message, Tab},
    art::Desk,
    icon::{Icon, icon, logo},
    jobs::{Item, Part, THUMB},
    style::{self, GAP, Look},
};

impl App {
    pub fn welcome(&self) -> View<'_> {
        if self.status.is_none() {
            return if self.stalled {
                column![
                    body("Your environments could not be read"),
                    act(Icon::Refresh, "Try again", Look::Main, Some(Message::Retry))
                ]
                .spacing(16)
                .into()
            } else {
                self.blank_home()
            };
        }
        let tiles = row![
            tile(
                Icon::Plus,
                "New rice",
                "Choose the parts and colours",
                self.free(Message::Go(Go::New))
            ),
            tile(
                Icon::Grid,
                "Open the pantry",
                "Rices that people share",
                self.free(Message::Go(Go::Pantry))
            ),
            tile(
                Icon::Down,
                "Import",
                "A file, or someone's dotfiles",
                self.free(Message::Go(Go::Import))
            ),
            tile(
                Icon::Copy,
                "Copy my desktop",
                "Start from what you use now",
                self.free(Message::Go(Go::Create))
            ),
        ]
        .spacing(16);
        column![
            space().height(30),
            logo(104.0),
            text("No environments yet").size(32).font(bold()),
            container(
                text("An environment is a whole desktop: its look, its programs and their settings. Your own files stay where they are.")
                    .size(16)
                    .center()
                    .style(style::words(style::quiet_ink))
            )
            .max_width(520),
            space().height(8),
            tiles,
        ]
        .spacing(16)
        .align_x(Center)
        .width(Fill)
        .into()
    }

    /// The shape of the page while the environments are read.
    fn blank_home(&self) -> View<'_> {
        column![
            self.blank(Fill, 250.0, style::LARGE),
            self.blank(280.0, 34.0, 10.0),
            self.blank_lines(&[420.0, 360.0]),
            row![
                self.blank(170.0, 38.0, style::ROUND),
                self.blank(110.0, 38.0, style::ROUND)
            ]
            .spacing(8),
            self.blank(Fill, 180.0, style::LARGE),
        ]
        .spacing(20)
        .into()
    }

    /// The top of an environment's page.
    pub fn item_banner<'a>(&'a self, item: &'a Item) -> View<'a> {
        let p = &item.env.manifest.package;
        let state = self.in_use(item.env.id()).map(|session| {
            let words = if session { "Running now" } else { "In use" };
            chip(Some(Icon::Check), words, style::good_ink)
        });
        let listed = (item.login == login::State::Present)
            .then(|| chip(Some(Icon::Login), "On the login screen", style::accent_ink));
        let missing = self.missing(item);
        let missing = (missing > 0).then(|| {
            let words = match missing {
                1 => "1 program missing".to_owned(),
                n => format!("{n} programs missing"),
            };
            button(chip(Some(Icon::Warning), words, style::bad_ink))
                .padding(0)
                .style(style::bare)
                .on_press(Message::Tab(Tab::Programs))
                .into()
        });
        let mut facts = vec![item.compositor.clone(), format!("version {}", p.version)];
        facts.push(format!("by {}", p.authors.join(", ")));
        facts.extend(p.license.clone());
        self.banner(Banner {
            picture: preview_key(item),
            // The small picture of the list is there already.
            soft: Some((item.env.id().to_owned(), THUMB.to_owned())),
            coming: !p.previews.is_empty(),
            desk: Desk::new(item),
            leaving: self
                .leaving()
                .map(|(old, shown)| (preview_key(old).unwrap_or_default(), Desk::new(old), shown)),
            chips: [state, listed, missing].into_iter().flatten().collect(),
            name: &p.name,
            facts,
            palette: &item.env.manifest.appearance.palette,
        })
    }

    /// How many programs are known to be missing.
    fn missing(&self, item: &Item) -> usize {
        match &self.programs {
            Some((id, Some(found))) if id == item.env.id() => found.needs.missing.len(),
            _ => 0,
        }
    }

    pub fn details<'a>(&'a self, item: &'a Item) -> View<'a> {
        let state = self.in_use(item.env.id());
        let use_here = match state {
            Some(_) => None,
            None if self.in_session() => None,
            None => self.free(Message::Go(Go::Use)),
        };
        let go = |to| self.free(Message::Go(to));
        let actions = row![
            match item.login {
                login::State::Absent => act(
                    Icon::Login,
                    "Add to login screen",
                    Look::Main,
                    go(Go::Login)
                ),
                login::State::Present => act(
                    Icon::Logout,
                    "Take off login screen",
                    Look::Plain,
                    go(Go::Logoff)
                ),
                // It was made by another version, or Donburi has moved.
                login::State::Old => act(
                    Icon::Login,
                    "Repair login screen entry",
                    Look::Main,
                    go(Go::Login)
                ),
            },
            (state == Some(true)).then(|| {
                act(
                    Icon::Folder,
                    "Open its files",
                    Look::Main,
                    Some(Message::Open(item.env.dir.join("live"))),
                )
            }),
            act(Icon::Screen, "Use on this desktop", Look::Plain, use_here),
            act(
                Icon::Copy,
                "Make your own version",
                Look::Bare,
                go(Go::Remix)
            ),
            act(Icon::Up, "Update", Look::Bare, go(Go::Update)),
            act(Icon::Pencil, "Edit details", Look::Bare, go(Go::Details)),
            act(Icon::Share, "Export", Look::Bare, go(Go::Export)),
            act(
                Icon::Trash,
                "Remove",
                Look::Bare,
                go(Go::Remove).filter(|_| state.is_none())
            ),
        ]
        .spacing(6)
        .wrap()
        .vertical_spacing(8);
        let tab = |tab, which, words: &'a str, count: usize| -> View<'a> {
            let here = self.tab == tab;
            let look = Look::Tab(here);
            let badge = (count > 0).then(|| chip(None, count.to_string(), style::bad_ink));
            let line = container(space())
                .width(Fill)
                .height(3)
                .style(move |theme: &Theme| {
                    if here {
                        style::filled(style::accent_ink)(theme)
                    } else {
                        container::Style::default()
                    }
                });
            button(
                column![
                    container(
                        row![
                            icon(which, 16.0, move |theme| look.ink(theme, true)),
                            text(words).size(14).font(bold()),
                            badge
                        ]
                        .spacing(8)
                        .height(26)
                        .align_y(Center)
                    )
                    .padding([6, 14]),
                    line
                ]
                .width(iced::Shrink),
            )
            .padding(0)
            .style(move |theme, status| look.style(theme, status))
            .on_press(Message::Tab(tab))
            .into()
        };
        let tabs = column![
            row![
                tab(Tab::Parts, Icon::Sliders, "Parts", 0),
                tab(Tab::Programs, Icon::Box, "Programs", self.missing(item)),
                tab(Tab::Files, Icon::Folder, "Files", 0),
            ]
            .spacing(4),
            rule::horizontal(1).style(rule::weak)
        ];
        let shown = match self.tab {
            Tab::Parts => self.parts(item),
            Tab::Programs => self.programs(),
            Tab::Files => self.files(item),
        };
        column![
            body(&*item.env.manifest.package.summary),
            self.news(item),
            actions,
            column![tabs, shown].spacing(18),
        ]
        .spacing(22)
        .into()
    }

    fn news<'a>(&'a self, item: &'a Item) -> Option<View<'a>> {
        let news = item.news.as_ref()?;
        let harmful = matches!(news, News::Harmful(_));
        let see = (!harmful).then(|| {
            press(
                "Update to it",
                Look::Main,
                self.free(Message::Go(Go::Update)),
            )
        });
        Some(notice(
            harmful,
            row![container(body(news.sentence())).width(Fill), see]
                .spacing(GAP)
                .align_y(Center),
        ))
    }

    fn parts<'a>(&'a self, item: &'a Item) -> View<'a> {
        if item.parts.is_empty() {
            return small("The compositor is all there is to this environment.");
        }
        let line = |part: &'a Part| -> View<'a> {
            let words = column![
                text(clean(&part.name)).size(15).font(bold()),
                small(&*part.about)
            ]
            .spacing(3)
            .width(Fill);
            let switch = toggler(part.on)
                .size(24)
                .style(style::toggle)
                .on_toggle_maybe(
                    self.waiting()
                        .is_none()
                        .then_some(|on| Message::Toggle(part.key.clone(), on)),
                );
            row![words, switch].spacing(GAP).align_y(Center).into()
        };
        column![
            small("Parts that are off are not started and not needed."),
            panel(divided(item.parts.iter().map(line)))
        ]
        .spacing(10)
        .into()
    }

    fn programs(&self) -> View<'_> {
        if self.checking_programs() {
            return if self.stalled {
                small("The programs could not be checked.")
            } else {
                column![
                    small("Looking at what is installed…"),
                    panel(self.blank_lines(&[260.0, 340.0, 300.0]))
                ]
                .spacing(10)
                .into()
            };
        }
        let Some((_, Some(found))) = &self.programs else {
            return small("Donburi does not know this distribution's package names.");
        };
        let need = |n: &Need| {
            let unknown = if n.packages.is_none() {
                " (find this one yourself: no package name is known here)"
            } else {
                ""
            };
            format!("{}: {}{unknown}", n.name, n.reason)
        };
        let missing: Vec<_> = found.needs.missing.iter().map(need).collect();
        let unknown: Vec<_> = found.needs.unknown.iter().map(need).collect();
        let install = if missing.is_empty() {
            "To install the rest, which you may not need, run this in a terminal"
        } else {
            "To install, run this in a terminal"
        };
        let all_there = missing
            .is_empty()
            .then(|| notice(false, body("Every program Donburi knows is installed")));
        column![
            all_there,
            list("Not installed", &missing),
            (!found.commands.is_empty()).then(|| self.commands(install, &found.commands)),
            self.self_starters(&found.self_starters),
            list("Also needed", &unknown),
            list(
                "Donburi does not know what these need, so check them yourself",
                &found.needs.others
            ),
        ]
        .spacing(20)
        .into()
    }

    /// Installing a program can change the user's normal desktop. This says so, and offers a way out.
    fn self_starters<'a>(&'a self, found: &[SelfStarter]) -> Option<View<'a>> {
        if found.is_empty() {
            return None;
        }
        let any = |f: fn(&State) -> bool| found.iter().any(|s| f(&s.state));
        let free = any(|s| matches!(s, State::Free(_)));
        let undo = any(|s| matches!(s, State::Stopped { by_donburi: true }));
        let later = any(|s| *s == State::NotInstalled);
        let button = if free {
            Some(press(
                "Keep them off my normal desktop",
                Look::Plain,
                self.free(Message::Isolate(true)),
            ))
        } else {
            undo.then(|| {
                press(
                    "Let them start again",
                    Look::Plain,
                    self.free(Message::Isolate(false)),
                )
            })
        };
        Some(
            column![
                heading("Your normal desktop"),
                panel(
                    column(found.iter().map(|s| body(s.sentence())))
                        .push(later.then(|| small("Come back here after installing to stop that.")))
                        .push(button)
                        .spacing(10)
                )
            ]
            .spacing(8)
            .into(),
        )
    }

    fn files<'a>(&'a self, item: &'a Item) -> View<'a> {
        let local = &item.env.manifest.local;
        let own = (!local.is_empty()).then(|| {
            let lines = local.values().map(|l| {
                column![
                    body(&*l.description),
                    file(item.env.dir.join("local").join(&l.file))
                ]
                .spacing(4)
                .into()
            });
            column![
                heading("Settings for this computer"),
                small("These are never exported."),
                panel(divided(lines))
            ]
            .spacing(8)
        });
        column![
            column![
                small("Edit these to change the environment. The original package is kept too."),
                panel(file(item.env.dir.join("live"))),
            ]
            .spacing(10),
            own
        ]
        .spacing(20)
        .into()
    }
}

fn preview_key(item: &Item) -> Option<(String, String)> {
    let first = item.env.manifest.package.previews.first()?;
    Some((item.env.id().to_owned(), first.file.clone()))
}

fn file<'a>(path: std::path::PathBuf) -> View<'a> {
    row![
        container(code(&path.display().to_string())).width(Fill),
        act(Icon::Folder, "Open", Look::Plain, Some(Message::Open(path)))
    ]
    .spacing(GAP)
    .align_y(Center)
    .into()
}
