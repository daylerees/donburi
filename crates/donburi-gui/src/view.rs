//! Every page of the window.

use donburi_core::{
    activation::{SelfStarter, State},
    details::LICENSES,
    login,
    manifest::ColorScheme,
    packages::Need,
    pantry::News,
    switch::{Change, Desktop},
    update::{self, Update},
};
use iced::{
    Center, Element, Fill, Font, font,
    widget::{
        button, canvas, column, container, image, row, rule, scrollable, space, text,
        text::Wrapping, text_input, toggler,
    },
};

use crate::{
    app::{App, Browse, CARDS, FIELD, Field, Go, Message, Notice, PAGE, Page, Pending},
    art::Desk,
    jobs::{Card, Found, Item, Part, cover},
    style::{self, GAP},
};

type View<'a> = Element<'a, Message>;

/// Long lists are cut here, with a line that says how many more there are.
const MOST: usize = 200;

/// Text from packages can come from anyone, so control characters are left out. That includes
/// those that change the direction of text and could make a path look like another.
fn clean(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    text.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !hidden(*c))
        .collect()
}

fn bold() -> Font {
    Font {
        weight: font::Weight::Semibold,
        ..Font::DEFAULT
    }
}

fn title<'a>(words: &str) -> View<'a> {
    text(clean(words)).size(28).font(bold()).into()
}

fn heading<'a>(words: impl Into<String>) -> View<'a> {
    text(words.into()).size(17).font(bold()).into()
}

fn body<'a>(words: impl Into<String>) -> View<'a> {
    text(clean(&words.into()))
        .size(15)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

fn small<'a>(words: impl Into<String>) -> View<'a> {
    text(clean(&words.into()))
        .size(13)
        .wrapping(Wrapping::WordOrGlyph)
        .style(style::quiet)
        .into()
}

fn code<'a>(words: &str) -> View<'a> {
    text(clean(words))
        .size(13)
        .font(Font::MONOSPACE)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

type Look = fn(&iced::Theme, button::Status) -> button::Style;

/// A button that is off when it has nothing to do.
fn press<'a>(words: &'a str, look: Look, message: Option<Message>) -> View<'a> {
    button(text(words).size(15))
        .padding([8, 14])
        .style(look)
        .on_press_maybe(message)
        .into()
}

/// The same, as wide as the sidebar.
fn wide<'a>(words: &'a str, look: Look, message: Option<Message>) -> View<'a> {
    button(text(words).size(15).width(Fill).center())
        .padding([8, 14])
        .width(Fill)
        .style(look)
        .on_press_maybe(message)
        .into()
}

/// A titled list, or nothing if it is empty.
fn list<'a>(name: &str, lines: &[String]) -> Option<View<'a>> {
    (!lines.is_empty()).then(|| {
        let more = lines.len().saturating_sub(MOST);
        column![heading(name)]
            .extend(lines.iter().take(MOST).map(body))
            .push((more > 0).then(|| small(format!("and {more} more"))))
            .spacing(5)
            .into()
    })
}

fn panel<'a>(inside: impl Into<View<'a>>) -> View<'a> {
    container(inside)
        .padding(14)
        .width(Fill)
        .style(style::panel)
        .into()
}

impl App {
    pub fn view(&self) -> View<'_> {
        let page = match &self.page {
            Page::Home => match self.item() {
                Some(item) => self.details(item),
                None => self.welcome(),
            },
            Page::Pantry => self.pantry(),
            Page::Import => self.import(),
            Page::Review(found) => self.review(found),
            Page::Create => self.create(),
            Page::Export => self.export(),
            Page::Details => self.edit(),
            Page::Update => self.update_from(),
            Page::Changes(update) => self.changes(update),
            Page::Use(to, changes) => self.confirm_use(to, changes),
            Page::Password(commands) => self.password(commands),
            Page::Remove => self.confirm_remove(),
        };
        let page = container(page).padding([24, 32]).max_width(860);
        // Messages stay in sight while the page scrolls.
        let messages = column![self.interrupted(), self.told()].spacing(8);
        let messages = (self.notice.is_some() || self.needs_a_word()).then(|| {
            container(messages)
                .padding(iced::padding::top(16).horizontal(32))
                .max_width(860)
        });
        row![
            self.sidebar(),
            column![
                messages,
                scrollable(container(page).width(Fill))
                    .id(PAGE)
                    .height(Fill)
                    .width(Fill)
            ]
        ]
        .into()
    }

    fn needs_a_word(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.interrupted || !s.replaced.is_empty())
    }

    fn free(&self, message: Message) -> Option<Message> {
        self.busy.is_none().then_some(message)
    }

    fn sidebar(&self) -> View<'_> {
        let entries = self.items.iter().map(|item| {
            let id = item.env.id();
            let state = match self.in_use(id) {
                Some(true) => "Running now",
                Some(false) => "In use",
                None => "",
            };
            // Many people call theirs "Dotfiles", so the author is shown too.
            let author = id.split('/').next().unwrap_or_default();
            let state = if state.is_empty() && item.news.is_some() {
                match item.news {
                    Some(News::Harmful(_)) => "Reported as harmful".into(),
                    _ => "Newer version available".into(),
                }
            } else if state.is_empty() {
                format!("{}, {author}", item.compositor)
            } else {
                state.to_owned()
            };
            let state = text(clean(&state))
                .size(13)
                .style(if self.in_use(id).is_some() {
                    style::good
                } else {
                    style::quiet
                });
            button(
                row![
                    canvas(Desk::new(item)).width(64).height(40),
                    column![
                        text(clean(&item.env.manifest.package.name))
                            .size(15)
                            .wrapping(Wrapping::WordOrGlyph),
                        state
                    ]
                    .spacing(2),
                ]
                .spacing(10)
                .align_y(Center),
            )
            .width(Fill)
            .padding(8)
            .style(style::entry(self.chosen.as_deref() == Some(id)))
            .on_press(Message::Choose(id.to_owned()))
            .into()
        });
        let used = matches!(&self.status, Some(s) if matches!(s.current, Desktop::Environment(_)));
        let foot = column![
            used.then(|| {
                wide(
                    "Use my own files",
                    style::plain_button,
                    self.free(Message::Go(Go::Off)),
                )
            }),
            wide(
                "Pantry",
                style::plain_button,
                self.free(Message::Go(Go::Pantry))
            ),
            wide(
                "Import",
                style::plain_button,
                self.free(Message::Go(Go::Import))
            ),
            wide(
                "Copy my desktop",
                style::plain_button,
                self.free(Message::Go(Go::Create))
            ),
        ]
        .spacing(8);
        container(
            column![
                scrollable(column(entries).spacing(4)).height(Fill),
                text(self.busy.map(|b| format!("{b}…")).unwrap_or_default())
                    .size(13)
                    .style(style::quiet),
                foot
            ]
            .spacing(GAP),
        )
        .width(256)
        .height(Fill)
        .padding(GAP)
        .style(style::sidebar)
        .into()
    }

    fn interrupted(&self) -> Option<View<'_>> {
        let status = self.status.as_ref()?;
        if status.interrupted {
            let words = column![
                body("The last switch or session was interrupted"),
                small("Some of your files may still be set aside. This puts them back."),
            ]
            .spacing(4)
            .width(Fill);
            let fix = press(
                "Put them back",
                style::main_button,
                self.free(Message::Recover),
            );
            return Some(
                container(row![words, fix].spacing(GAP).align_y(Center))
                    .padding(14)
                    .style(style::notice(true))
                    .into(),
            );
        }
        let paths: Vec<_> = status
            .replaced
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        (!paths.is_empty()).then(|| {
            let words = column![body(
                "Changed by another program, so Donburi leaves these alone"
            )]
            .extend(paths.iter().take(5).map(small))
            .push((paths.len() > 5).then(|| small(format!("and {} more", paths.len() - 5))))
            .spacing(4)
            .width(Fill);
            container(words)
                .padding(14)
                .style(style::notice(true))
                .into()
        })
    }

    fn told(&self) -> Option<View<'_>> {
        let Notice { bad, title, lines } = self.notice.as_ref()?;
        let more = (!lines.is_empty()).then(|| {
            let lines = column(lines.iter().take(MOST).map(small)).spacing(4);
            container(scrollable(lines.width(Fill))).max_height(140)
        });
        let words = column![body(title.clone()), more].spacing(4).width(Fill);
        Some(
            container(
                row![
                    words,
                    press("Close", style::plain_button, Some(Message::Dismiss))
                ]
                .spacing(GAP),
            )
            .padding(14)
            .style(style::notice(*bad))
            .into(),
        )
    }

    fn welcome(&self) -> View<'_> {
        if self.status.is_none() {
            return space().into();
        }
        column![
            title("No environments yet"),
            body(
                "Choose a rice from the pantry, import someone's package or dotfiles, or make a copy of the desktop you use now. Your own files stay where they are."
            ),
            row![
                press(
                    "Open the pantry",
                    style::main_button,
                    self.free(Message::Go(Go::Pantry))
                ),
                press(
                    "Import",
                    style::plain_button,
                    self.free(Message::Go(Go::Import))
                ),
                press(
                    "Copy my desktop",
                    style::plain_button,
                    self.free(Message::Go(Go::Create))
                ),
            ]
            .spacing(GAP)
        ]
        .spacing(16)
        .into()
    }

    fn details<'a>(&'a self, item: &'a Item) -> View<'a> {
        let p = &item.env.manifest.package;
        let mut facts = vec![item.compositor.clone(), format!("version {}", p.version)];
        facts.push(format!("by {}", p.authors.join(", ")));
        facts.extend(p.license.clone());
        let state = self.in_use(item.env.id());
        let use_here = match state {
            Some(_) => None,
            None if self.in_session() => None,
            None => self.free(Message::Go(Go::Use)),
        };
        let actions = row![
            match item.login {
                login::State::Absent => press(
                    "Add to login screen",
                    style::main_button,
                    self.free(Message::Go(Go::Login))
                ),
                login::State::Present => press(
                    "Take off login screen",
                    style::plain_button,
                    self.free(Message::Go(Go::Logoff))
                ),
                // It was made by another version, or Donburi has moved.
                login::State::Old => press(
                    "Repair login screen entry",
                    style::main_button,
                    self.free(Message::Go(Go::Login))
                ),
            },
            press("Use on this desktop", style::plain_button, use_here),
            press(
                "Update",
                style::plain_button,
                self.free(Message::Go(Go::Update))
            ),
            press(
                "Edit details",
                style::plain_button,
                self.free(Message::Go(Go::Details))
            ),
            press(
                "Export",
                style::plain_button,
                self.free(Message::Go(Go::Export))
            ),
            press(
                "Remove",
                style::plain_button,
                self.free(Message::Go(Go::Remove))
                    .filter(|_| state.is_none())
            ),
        ]
        .spacing(8)
        .wrap();
        column![
            column![
                title(&p.name),
                small(facts.join("  ·  ")),
                body(&*p.summary)
            ]
            .spacing(6),
            self.news(item),
            self.preview(item),
            actions,
            self.parts(item),
            self.programs(item),
            self.local(item),
            column![
                heading("Files"),
                small("Edit these to change the environment. The original package is kept too."),
                self.file(item.env.dir.join("live")),
            ]
            .spacing(6),
        ]
        .spacing(24)
        .into()
    }

    fn news<'a>(&'a self, item: &'a Item) -> Option<View<'a>> {
        let news = item.news.as_ref()?;
        let harmful = matches!(news, News::Harmful(_));
        let see = (!harmful).then(|| {
            press(
                "Update to it",
                style::main_button,
                self.free(Message::Go(Go::Update)),
            )
        });
        Some(
            container(
                row![container(body(news.sentence())).width(Fill), see]
                    .spacing(GAP)
                    .align_y(Center),
            )
            .padding(14)
            .style(style::notice(harmful))
            .into(),
        )
    }

    /// Rices to choose from.
    fn pantry(&self) -> View<'_> {
        let about = body(
            "Rices that people share, free to use. Somebody looked at each version before it was listed, but nobody can promise that it is safe.",
        );
        let Some(shelf) = &self.shelf else {
            return column![title("Pantry"), about].spacing(16).into();
        };
        if shelf.pantries == 0 {
            return column![
                title("Pantry"),
                body("Donburi has no pantry to look in. Give the git address of one."),
                self.input("https://example.com/them/pantry"),
                self.answers(
                    "Look in it",
                    style::main_button,
                    !self.field.trim().is_empty()
                ),
            ]
            .spacing(16)
            .into();
        }
        let search = text_input("Search by name, tag or program", &self.query.words)
            .id(FIELD)
            .on_input(Message::Words)
            .size(15)
            .padding(10);
        let choice = |words, on: bool, message| {
            let look = if on {
                style::main_button
            } else {
                style::plain_button
            };
            press(words, look, Some(message))
        };
        // Pressing the one that is on lets everything through again.
        let compositors = shelf.compositors.iter().map(|(id, name)| {
            let on = self.query.compositor.as_ref() == Some(id);
            let to = (!on).then(|| id.clone());
            choice(name, on, Message::OnlyCompositor(to))
        });
        let schemes = [("Dark", ColorScheme::Dark), ("Light", ColorScheme::Light)]
            .into_iter()
            .map(|(name, scheme)| {
                let on = self.query.scheme == Some(scheme);
                choice(name, on, Message::OnlyScheme((!on).then_some(scheme)))
            });
        let cards = self.cards();
        let more = cards.len().saturating_sub(CARDS);
        let shown = cards.iter().take(CARDS).map(|c| self.card(c));
        column![
            title("Pantry"),
            about,
            row![
                container(search).width(Fill),
                press(
                    "Refresh",
                    style::plain_button,
                    self.free(Message::LookAgain)
                )
            ]
            .spacing(8)
            .align_y(Center),
            row(compositors.chain(schemes)).spacing(8).wrap(),
            cards.is_empty().then(|| {
                body(if shelf.cards.is_empty() {
                    "Nothing is listed yet."
                } else {
                    "Nothing matches."
                })
            }),
            row(shown).spacing(16).wrap().vertical_spacing(16),
            (more > 0).then(|| small(format!("and {more} more. Search to find them."))),
        ]
        .spacing(16)
        .into()
    }

    fn card<'a>(&'a self, card: &'a Card) -> View<'a> {
        const WIDTH: f32 = 229.0;
        const HEIGHT: f32 = 128.0;
        let r = &card.found.rice;
        let (id, commit) = cover(&card.found);
        let shown: View<'_> = match self.picture(&id, &commit) {
            Some(handle) => image(handle)
                .width(Fill)
                .height(HEIGHT)
                .content_fit(iced::ContentFit::Cover)
                .into(),
            None => canvas(Desk::listed(r, &card.roles))
                .width(Fill)
                .height(HEIGHT)
                .into(),
        };
        let author = r.id.split('/').next().unwrap_or_default();
        let have = self.items.iter().any(|i| i.env.id() == r.id);
        let action = if have {
            press(
                "You have it",
                style::plain_button,
                self.free(Message::Choose(r.id.clone())),
            )
        } else {
            press(
                "Look inside",
                style::plain_button,
                self.free(Message::Look(id)).filter(|_| !r.unavailable),
            )
        };
        let gone = r.unavailable.then(|| {
            text("Its repository cannot be reached now")
                .size(13)
                .style(style::bad)
        });
        container(
            column![
                shown,
                text(clean(&r.name)).size(15).font(bold()),
                small(format!(
                    "{}  ·  {}  ·  {author}",
                    card.compositor, r.version
                )),
                small(&*r.summary),
                gone,
                action,
            ]
            .spacing(6),
        )
        .padding(12)
        .width(WIDTH)
        .style(style::panel)
        .into()
    }

    fn picture(&self, id: &str, file: &str) -> Option<image::Handle> {
        let key = (id.to_owned(), file.to_owned());
        self.pictures.get(&key).cloned().flatten()
    }

    fn preview<'a>(&'a self, item: &'a Item) -> View<'a> {
        let first = item.env.manifest.package.previews.first();
        let shown = first.and_then(|p| self.picture(item.env.id(), &p.file));
        match (shown, first) {
            (Some(handle), Some(p)) => {
                column![image(handle).width(Fill), small(&*p.alt)].spacing(6)
            }
            _ => column![
                canvas(Desk::new(item)).width(400).height(225),
                small("There is no screenshot. This drawing shows its colours and parts.")
            ]
            .spacing(6),
        }
        .into()
    }

    fn parts<'a>(&'a self, item: &'a Item) -> Option<View<'a>> {
        if item.parts.is_empty() {
            return None;
        }
        let line = |part: &'a Part| -> View<'a> {
            let words = column![body(&*part.name), small(&*part.about)]
                .spacing(2)
                .width(Fill);
            let switch = toggler(part.on).size(22).on_toggle_maybe(
                self.busy
                    .is_none()
                    .then_some(|on| Message::Toggle(part.key.clone(), on)),
            );
            row![words, switch].spacing(GAP).align_y(Center).into()
        };
        let mut lines = column![].spacing(10);
        for (n, part) in item.parts.iter().enumerate() {
            lines = lines
                .push((n > 0).then(|| rule::horizontal(1).style(rule::weak)))
                .push(line(part));
        }
        Some(
            column![
                heading("Parts"),
                small("Parts that are off are not started and not needed."),
                panel(lines)
            ]
            .spacing(6)
            .into(),
        )
    }

    fn programs<'a>(&'a self, item: &'a Item) -> Option<View<'a>> {
        let (_, found) = self
            .programs
            .as_ref()
            .filter(|(id, _)| id == item.env.id())?;
        let Some(found) = found else {
            return Some(
                column![
                    heading("Programs"),
                    small("Donburi does not know this distribution's package names.")
                ]
                .spacing(6)
                .into(),
            );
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
        let summary = if missing.is_empty() {
            text("Every program Donburi knows is installed").style(style::good)
        } else {
            text(format!("{} not installed", missing.len())).style(style::bad)
        };
        Some(
            column![
                column![heading("Programs"), summary.size(15)].spacing(6),
                list("Not installed", &missing),
                self.self_starters(&found.self_starters),
                list("Also needed", &unknown),
                (!found.commands.is_empty())
                    .then(|| self.commands("To install, run this in a terminal", &found.commands)),
                list(
                    "Donburi does not know what these need, so check them yourself",
                    &found.needs.others
                ),
            ]
            .spacing(14)
            .into(),
        )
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
                style::plain_button,
                self.free(Message::Isolate(true)),
            ))
        } else {
            undo.then(|| {
                press(
                    "Let them start again",
                    style::plain_button,
                    self.free(Message::Isolate(false)),
                )
            })
        };
        Some(
            column![heading("Your normal desktop")]
                .extend(found.iter().map(|s| body(s.sentence())))
                .push(later.then(|| small("Come back here after installing to stop that.")))
                .push(button)
                .spacing(6)
                .into(),
        )
    }

    fn commands<'a>(&'a self, words: &'a str, commands: &[String]) -> View<'a> {
        let lines = commands.iter().map(|command| {
            let copied = self.copied.as_ref() == Some(command);
            panel(
                row![
                    container(code(command)).width(Fill),
                    press(
                        if copied { "Copied" } else { "Copy" },
                        style::plain_button,
                        Some(Message::Copy(command.clone()))
                    )
                ]
                .spacing(GAP)
                .align_y(Center),
            )
        });
        column![small(words)].extend(lines).spacing(6).into()
    }

    fn local<'a>(&'a self, item: &'a Item) -> Option<View<'a>> {
        let local = &item.env.manifest.local;
        if local.is_empty() {
            return None;
        }
        let lines = local.values().map(|l| {
            column![
                body(&*l.description),
                self.file(item.env.dir.join("local").join(&l.file))
            ]
            .spacing(4)
            .into()
        });
        Some(
            column![
                heading("Settings for this computer"),
                small("These are never exported."),
            ]
            .extend(lines)
            .spacing(6)
            .into(),
        )
    }

    fn file<'a>(&self, path: std::path::PathBuf) -> View<'a> {
        row![
            container(code(&path.display().to_string())).width(Fill),
            press("Open", style::plain_button, Some(Message::Open(path)))
        ]
        .spacing(GAP)
        .align_y(Center)
        .into()
    }

    fn input<'a>(&'a self, hint: &'a str) -> View<'a> {
        text_input(hint, &self.field)
            .id(FIELD)
            .on_input_maybe(self.busy.is_none().then_some(Message::Field))
            .on_submit_maybe(self.free(Message::Submit))
            .size(15)
            .padding(10)
            .into()
    }

    /// The button that goes ahead, and the one that goes back.
    fn answers<'a>(&'a self, yes: &'a str, look: Look, may: bool) -> View<'a> {
        row![
            press(yes, look, self.free(Message::Submit).filter(|_| may)),
            press("Cancel", style::plain_button, self.free(Message::Back)),
        ]
        .spacing(8)
        .into()
    }

    /// Asks which compositor to take, when the files have several.
    fn choose_one(&self) -> Option<View<'_>> {
        (!self.choices.is_empty()).then(|| {
            let each = self.choices.iter().map(|id| {
                press(
                    id,
                    style::plain_button,
                    self.free(Message::Compositor(id.clone())),
                )
            });
            column![
                heading("Which desktop do you want?"),
                small("These files have a config for each of these."),
                row(each).spacing(8).wrap()
            ]
            .spacing(6)
            .into()
        })
    }

    fn import(&self) -> View<'_> {
        let browse =
            |words, what| press(words, style::plain_button, self.free(Message::Browse(what)));
        let ready = !self.field.trim().is_empty() && self.choices.is_empty();
        column![
            title("Import"),
            body("Give a .rice file, a folder, or the git address of someone's dotfiles."),
            self.input("https://example.com/them/dotfiles"),
            row![
                browse("Choose a file", Browse::Rice),
                browse("Choose a folder", Browse::Folder),
            ]
            .spacing(8),
            self.choose_one(),
            small("You see what is in it before it is added. Nothing in it runs until you use it."),
            self.answers("Look inside", style::main_button, ready),
        ]
        .spacing(16)
        .into()
    }

    fn review<'a>(&'a self, found: &'a Found) -> View<'a> {
        let p = &found.manifest.package;
        let r = &found.review;
        let parts: Vec<_> = r
            .components
            .iter()
            .map(|(name, how)| format!("{name}: {how}"))
            .collect();
        column![
            column![
                title(&p.name),
                small(format!(
                    "{}  ·  version {}  ·  by {}",
                    found.manifest.environment.compositor,
                    p.version,
                    p.authors.join(", ")
                )),
                body(&*p.summary),
            ]
            .spacing(6),
            body(
                "These are programs as well as settings. Once you use it, it can do anything you can, so add it only if you trust where it comes from."
            ),
            self.answers("Add it", style::main_button, true),
            list("Warnings", &r.warnings),
            list("Scripts in it", &r.scripts),
            list("Started by the compositor's own config", &r.autostart),
            list("Parts", &parts),
            list("To know", &found.package.notes),
        ]
        .spacing(20)
        .into()
    }

    fn create(&self) -> View<'_> {
        let ready = !self.field.trim().is_empty() && self.choices.is_empty();
        column![
            title("Copy my desktop"),
            body(
                "Makes an environment from the desktop you use now. Your files are only read, and the copy is yours to change."
            ),
            self.input("my-desktop"),
            small("Small letters, numbers and dashes. Put your name in front to share it: sam/my-desktop."),
            self.choose_one(),
            self.answers("Make the copy", style::main_button, ready),
        ]
        .spacing(16)
        .into()
    }

    /// One line of the details page.
    fn line<'a>(&'a self, name: &'a str, hint: &'a str, now: &'a str, field: Field) -> View<'a> {
        let input = text_input(hint, now)
            .on_input_maybe(
                self.busy
                    .is_none()
                    .then_some(move |text| Message::Edit(field, text)),
            )
            .on_submit_maybe(self.free(Message::Submit))
            .size(15)
            .padding(10);
        column![text(name).size(15), input].spacing(5).into()
    }

    fn edit(&self) -> View<'_> {
        let Some(item) = self.item() else {
            return space().into();
        };
        let f = &self.form;
        let long = f.summary.chars().count();
        let licenses = LICENSES.iter().map(|(id, means)| {
            column![
                press(
                    id,
                    style::plain_button,
                    self.free(Message::Edit(Field::License, (*id).into()))
                ),
                small(*means)
            ]
            .spacing(3)
            .width(178)
            .into()
        });
        column![
            title("Edit details"),
            small("This is what people see when you share it. It does not change how the desktop looks."),
            self.line("Name", "Quiet Forest", &f.name, Field::Name),
            column![
                self.line("Summary", "One sentence about the desktop", &f.summary, Field::Summary),
                (long > 120).then(|| {
                    text(format!("{long} characters. Lists show the first 120."))
                        .size(13)
                        .style(style::bad)
                }),
            ]
            .spacing(5),
            self.pictures(item),
            row![
                self.line("Version", "1.0.0", &f.version, Field::Version),
                self.line("Authors", "Names or handles, with commas between", &f.authors, Field::Authors),
            ]
            .spacing(GAP),
            small("Raise the version each time you share a change. Author names are public."),
            column![
                self.line("Licence", "None, so others may not reuse it", &f.license, Field::License),
                row(licenses).spacing(8).wrap(),
                small("Choose one only for work that is yours. If parts are from someone else, keep their licence."),
            ]
            .spacing(8),
            self.line("Words for searching", "minimal, dark, green", &f.tags, Field::Tags),
            self.line("Web page", "https://", &f.homepage, Field::Homepage),
            self.line("Source files", "https://", &f.repository, Field::Repository),
            self.answers("Save", style::main_button, true),
            list("Needed before it can be listed publicly", &item.missing),
        ]
        .spacing(18)
        .into()
    }

    fn pictures<'a>(&'a self, item: &'a Item) -> View<'a> {
        let each = self.form.alts.iter().enumerate().map(|(n, (file, alt))| {
            let shown: View<'_> = match self.picture(item.env.id(), file) {
                Some(handle) => image(handle).width(150).into(),
                None => container(small("Cannot be shown")).width(150).into(),
            };
            let remove = press(
                "Remove",
                style::plain_button,
                self.free(Message::RemovePicture(file.clone())),
            );
            let words = self.line(
                "What it shows, for people who cannot see it",
                "",
                alt,
                Field::Picture(n),
            );
            panel(row![shown, column![words, remove].spacing(8)].spacing(GAP))
        });
        let running = self.in_use(item.env.id()).is_some();
        let hint = if running {
            "You have 5 seconds to show a workspace you like. Hide anything private first. The picture is of the whole screen."
        } else {
            "To take one here, log in to this environment first, and open Donburi in it."
        };
        column![
            text("Pictures").size(15),
            column(each).spacing(8),
            row![
                press(
                    "Take a picture",
                    style::plain_button,
                    self.free(Message::Photograph).filter(|_| running)
                ),
                press(
                    "Add a picture",
                    style::plain_button,
                    self.free(Message::Browse(Browse::Picture))
                ),
            ]
            .spacing(8),
            small(hint),
        ]
        .spacing(8)
        .into()
    }

    fn update_from(&self) -> View<'_> {
        let ready = !self.field.trim().is_empty();
        let undo = self.item().filter(|i| update::can_undo(&i.env)).map(|_| {
            column![
                heading("Go back"),
                small("The version before the last update is kept, with your changes from then."),
                press(
                    "Return to it",
                    style::plain_button,
                    self.free(Message::UndoUpdate)
                ),
            ]
            .spacing(6)
        });
        column![
            title("Update"),
            body("Get a newer version from where it came from. Your own changes are kept."),
            self.input("A rice in the pantry, a .rice file, a folder or a git address"),
            row![
                press(
                    "Choose a file",
                    style::plain_button,
                    self.free(Message::Browse(Browse::Rice))
                ),
                press(
                    "Choose a folder",
                    style::plain_button,
                    self.free(Message::Browse(Browse::Folder))
                ),
            ]
            .spacing(8),
            small("You see what would change first."),
            self.answers("Look for changes", style::main_button, ready),
            undo,
        ]
        .spacing(16)
        .into()
    }

    fn changes<'a>(&'a self, u: &'a Update) -> View<'a> {
        let clashes = (!u.conflicts.is_empty()).then(|| {
            let each = u.conflicts.iter().map(|file| {
                let taken = self.take.contains(file);
                let words = column![
                    body(&**file),
                    small(if taken { "The new version is used" } else { "Yours stays" })
                ]
                .spacing(2)
                .width(Fill);
                let switch = toggler(taken)
                    .size(22)
                    .on_toggle(|on| Message::Take(file.clone(), on));
                row![words, switch].spacing(GAP).align_y(Center).into()
            });
            column![
                heading("You both changed these"),
                small("Turn one on to use the new version. For those that stay yours, the new version is saved beside them, in the conflicts folder."),
                panel(column(each).spacing(10)),
            ]
            .spacing(6)
        });
        column![
            title(&u.title()),
            list("New or changed things that run", &u.runs),
            clashes,
            self.answers("Update", style::main_button, true),
            list("Your changes and theirs are put together", &u.merged),
            list("Changed", &u.changed),
            list("New", &u.added),
            list("Removed", &u.removed),
            list("Yours, and left alone", &u.kept),
            list("To know", &u.notes),
        ]
        .spacing(20)
        .into()
    }

    fn export(&self) -> View<'_> {
        let Some(draft) = &self.draft else {
            return column![
                title("Export"),
                self.busy.map(|_| body("Preparing the package…")),
                press("Cancel", style::plain_button, self.free(Message::Back)),
            ]
            .spacing(16)
            .into();
        };
        let env = self.item().map(|i| &i.env);
        let files: Vec<_> = draft
            .files
            .iter()
            .map(|(name, bytes)| format!("{name} ({})", size(*bytes)))
            .collect();
        let findings: Vec<_> = draft
            .search
            .findings
            .iter()
            .map(ToString::to_string)
            .collect();
        let private = (!findings.is_empty()).then(|| {
            column![
                container(
                    column![
                        list("Looks private", &findings),
                        small("Change these in the environment's files, or say below that they may be shared."),
                    ]
                    .spacing(8)
                )
                .padding(14)
                .width(Fill)
                .style(style::notice(true)),
                toggler(self.private_is_fine)
                    .label("I have looked at these, and they are fine to share")
                    .text_size(15)
                    .on_toggle(Message::PrivateIsFine),
            ]
            .spacing(GAP)
        });
        let unlicensed = env.is_some_and(|e| e.manifest.package.license.is_none()).then(|| {
            small("No licence is set, so others may not reuse it. If it is not all yours, ask its author first.")
        });
        let changed = env.is_some_and(|e| !e.settings.components.is_empty());
        let choices = changed.then(|| {
            toggler(self.keep_choices)
                .label("Make the parts I turned on or off the package's defaults")
                .text_size(15)
                .on_toggle_maybe(self.busy.is_none().then_some(Message::KeepChoices))
        });
        column![
            title("Export"),
            body("Anyone you give the file to can read all of this."),
            private,
            choices,
            row![
                container(self.input("File to write")).width(Fill),
                press(
                    "Choose",
                    style::plain_button,
                    self.free(Message::Browse(Browse::Save))
                )
            ]
            .spacing(8),
            unlicensed,
            self.answers("Write the file", style::main_button, self.may_write()),
            list("Not text, so look at these yourself", &draft.search.unread),
            list("Left out", &draft.left_out),
            list("Hidden details removed from", &draft.cleaned),
            list("It will contain", &files),
        ]
        .spacing(20)
        .into()
    }

    fn confirm_use<'a>(&'a self, to: &'a Desktop, changes: &'a [Change]) -> View<'a> {
        let own = matches!(to, Desktop::Original);
        let mut back = Vec::new();
        let mut kept = Vec::new();
        let mut new = Vec::new();
        for change in changes {
            let (group, path) = match change {
                Change::Restore(path) => (&mut back, path),
                Change::Repoint(path) => (&mut new, path),
                Change::Link {
                    target,
                    moves_original,
                } => (if *moves_original { &mut kept } else { &mut new }, target),
            };
            group.push(path.display().to_string());
        }
        column![
            title(if own {
                "Use your own files"
            } else {
                "Use on this desktop"
            }),
            body(if own {
                "The environment stays in the list, with your changes to it."
            } else {
                "This replaces your settings for the programs below until you go back. To keep them as they are, add the environment to the login screen instead."
            }),
            changes.is_empty().then(|| body("No files would change.")),
            self.answers(
                if own { "Use my own files" } else { "Use it" },
                style::main_button,
                true
            ),
            list("Set aside, and returned when you go back", &kept),
            list("Added or changed", &new),
            list("Returned to how it was", &back),
        ]
        .spacing(20)
        .into()
    }

    fn password<'a>(&'a self, commands: &'a [String]) -> View<'a> {
        let input = text_input("Password", &self.password)
            .id(FIELD)
            .secure(true)
            .on_input_maybe(self.busy.is_none().then_some(Message::Password))
            .on_submit_maybe(self.free(Message::Submit))
            .size(15)
            .padding(10);
        let does = match self.pending {
            Some(Pending::AddLogin) => "This adds the environment to the login screen.",
            Some(Pending::TakeOffLogin) => "This takes the environment off the login screen.",
            _ => {
                "This environment is on the login screen, and is taken off it before it is removed."
            }
        };
        column![
            title("Your password"),
            body(does),
            small("Only an administrator can change the login screen, and this desktop has no password window of its own. Donburi gives your password to sudo, and does not keep it."),
            input,
            self.answers("Continue", style::main_button, !self.password.is_empty()),
            (!commands.is_empty())
                .then(|| self.commands("Or do that part yourself in a terminal", commands)),
        ]
        .spacing(16)
        .into()
    }

    fn confirm_remove(&self) -> View<'_> {
        let name = self
            .item()
            .map(|i| i.env.manifest.package.name.as_str())
            .unwrap_or_default();
        column![
            title(&format!("Remove {name}?")),
            body(
                "This deletes the environment and every change you made to it. Export it first if you want to keep them."
            ),
            self.item()
                .is_some_and(|i| i.login != login::State::Absent)
                .then(|| small("It is also taken off the login screen, for which you may be asked for your password.")),
            self.answers("Remove", style::danger_button, true),
        ]
        .spacing(16)
        .into()
    }
}

fn size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let b = bytes as f64;
    match bytes {
        0..1000 => format!("{bytes} bytes"),
        1000..1_000_000 => format!("{:.0} kB", b / 1e3),
        _ => format!("{:.1} MB", b / 1e6),
    }
}

#[cfg(test)]
mod words {
    #[test]
    fn hidden_characters_are_left_out() {
        assert_eq!(super::clean("a\u{202e}b\n\u{1b}[31m"), "ab[31m");
    }

    #[test]
    fn sizes_are_readable() {
        assert_eq!(super::size(999), "999 bytes");
        assert_eq!(super::size(2_300_000), "2.3 MB");
    }
}
