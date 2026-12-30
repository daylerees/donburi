//! The window: a sidebar, a page, and what is shown on top of it.

mod banner;
mod dialogs;
mod home;
mod new;
mod pages;
mod pantry;
mod parts;
mod review;

use donburi_core::{pantry::News, switch::Desktop};
use iced::{
    Center, ContentFit, Fill,
    widget::{
        button, column, container, image, mouse_area, opaque, row, scrollable, space, stack, text,
        text::Wrapping,
    },
};

use crate::{
    app::{App, Go, Message, Notice, PAGE, Page, Want},
    art::Desk,
    icon::{Icon, icon, logo, spinner},
    jobs::{Item, THUMB},
    style::{self, GAP, Look},
};
use parts::{Frame, MOST, View, act, body, bold, clean, notice, press, small};

/// The widest a page gets, and the pantry, and the room beside them.
const WIDE: f32 = 900.0;
const PANTRY: f32 = 1420.0;
const SIDE: f32 = 36.0;

impl App {
    pub fn view(&self) -> View<'_> {
        let mut banner = None;
        let page = match &self.page {
            // Dialogs are shown over the environment.
            Page::Home | Page::Use(..) | Page::Password(_) | Page::Remove => match self.item() {
                Some(item) => {
                    banner = Some(self.item_banner(item));
                    self.details(item)
                }
                None => self.welcome(),
            },
            Page::Pantry => self.pantry(),
            Page::Import => self.import(),
            Page::Peek(peek) => {
                banner = Some(self.peek_banner(peek));
                self.peek(peek)
            }
            Page::Review(found) => {
                banner = Some(self.found_banner(found));
                self.review(found)
            }
            Page::Create => self.create(),
            Page::New => self.new_rice(),
            Page::Export => self.export(),
            Page::Details => self.edit(),
            Page::Update => self.update_from(),
            Page::Changes(update) => self.changes(update),
        };
        let shown = self.page_shown();
        let wide = if matches!(self.page, Page::Pantry) {
            PANTRY
        } else {
            WIDE
        };
        // A new page comes up a little as it appears.
        let top = if banner.is_some() { 18.0 } else { 36.0 } + (1.0 - shown) * 14.0;
        let page = container(container(page).max_width(wide).width(Fill))
            .center_x(Fill)
            .padding(iced::padding::horizontal(SIDE).top(top).bottom(56));
        // The pantry has some of its colour behind its first lines.
        let glow = matches!(self.page, Page::Pantry).then(|| {
            container(space())
                .width(Fill)
                .height(420)
                .style(style::glow)
        });
        // Between environments the picture stays, and only the words below it appear.
        let whole = if self.leaving().is_some() { 1.0 } else { shown };
        let words = (whole > shown).then(|| {
            container(space())
                .width(Fill)
                .height(Fill)
                .style(style::curtain(shown))
        });
        let page = scrollable(column![
            banner,
            stack![page, words].push_under(glow.map_or_else(|| space().into(), View::from))
        ])
        .id(PAGE)
        .on_scroll(|at| Message::Scrolled(at.absolute_offset().y))
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(7)
                .scroller_width(7)
                .margin(3),
        ))
        .style(style::scroll)
        .height(Fill)
        .width(Fill);
        let curtain = container(space())
            .width(Fill)
            .height(Fill)
            .style(style::curtain(whole));
        // What is made stays in view while its parts are chosen.
        let pinned = matches!(self.page, Page::New).then(|| {
            let inside = container(self.new_rice_top()).max_width(WIDE).width(Fill);
            container(inside)
                .center_x(Fill)
                .padding(iced::padding::horizontal(SIDE).top(28).bottom(18))
                .style(style::sidebar)
        });
        let trouble = self.interrupted().map(|says| {
            container(says)
                .padding(iced::padding::horizontal(SIDE).top(16).bottom(8))
                .width(Fill)
        });
        let main = stack![
            column![trouble, stack![column![pinned, page], curtain]],
            self.told(),
            self.progress(),
        ];
        // Always the same layers, so that nothing below forgets where it was.
        let dialog = self.dialog().unwrap_or_else(|| space().into());
        let zoomed = self.zoomed().unwrap_or_else(|| space().into());
        // The page before lies above it all and goes away. The mouse does not feel it.
        let before = self.before().map_or_else(
            || space().into(),
            |(handle, seen)| {
                let picture = image(handle.clone()).width(Fill).height(Fill);
                View::from(
                    picture
                        .content_fit(ContentFit::Fill)
                        .filter_method(image::FilterMethod::Nearest)
                        .opacity(seen),
                )
            },
        );
        stack![row![self.sidebar(), main], dialog, zoomed, before].into()
    }

    /// A line along the top for as long as something is being done.
    fn progress(&self) -> Option<View<'_>> {
        (self.waiting().is_some() || self.peeking()).then(|| {
            container(space())
                .width(Fill)
                .height(3)
                .style(style::sweep(self.clock()))
                .into()
        })
    }

    fn dialog(&self) -> Option<View<'_>> {
        let inside = match &self.page {
            Page::Use(to, changes) => self.confirm_use(to, changes),
            Page::Password(commands) => self.password(commands),
            Page::Remove => self.confirm_remove(),
            _ => return None,
        };
        let shown = self.dialog_shown();
        let inside = scrollable(container(inside).padding(28).width(Fill))
            .style(style::scroll)
            .width(Fill);
        let card = container(inside).max_width(580).style(style::dialog);
        let place = container(opaque(card))
            .center(Fill)
            .padding(iced::padding::all(40).top(40.0 + (1.0 - shown) * 36.0))
            .style(style::veil(shown, 0.55));
        // The dialog is left by pressing beside it.
        Some(opaque(mouse_area(place).on_press(Message::Escape)))
    }

    fn sidebar(&self) -> View<'_> {
        let brand = row![logo(34.0), text("Donburi").size(20).font(bold())]
            .spacing(10)
            .align_y(Center);
        let place = |which, words: &'static str, here: bool, to| -> View<'_> {
            let message = self.free(Message::Go(to));
            let works = message.is_some();
            let look = Look::Row(here);
            let ink = move |theme: &iced::Theme| {
                if here {
                    style::accent_ink(theme)
                } else {
                    look.ink(theme, works)
                }
            };
            button(
                row![icon(which, 18.0, ink), text(words).size(14).font(bold())]
                    .spacing(11)
                    .align_y(Center),
            )
            .width(Fill)
            .padding([9, 11])
            .style(move |theme, status| look.style(theme, status))
            .on_press_maybe(message)
            .into()
        };
        let reviewing = matches!(self.page, Page::Review(_) | Page::Peek(_));
        let places = column![
            place(
                Icon::Grid,
                "Pantry",
                matches!(self.page, Page::Pantry) || (reviewing && self.from_pantry),
                Go::Pantry
            ),
            place(
                Icon::Plus,
                "New rice",
                matches!(self.page, Page::New),
                Go::New
            ),
            place(
                Icon::Down,
                "Import",
                matches!(self.page, Page::Import) || (reviewing && !self.from_pantry),
                Go::Import
            ),
            place(
                Icon::Copy,
                "Copy my desktop",
                matches!(self.page, Page::Create),
                Go::Create
            ),
        ]
        .spacing(2);
        let label = (!self.items.is_empty())
            .then(|| container(small("Your environments")).padding(iced::padding::left(11).top(6)));
        let entries: View<'_> = if self.status.is_none() && !self.stalled {
            let blank = || self.blank(Fill, 52.0, style::ROUND);
            column![blank(), blank(), blank()].spacing(8).into()
        } else {
            column(self.items.iter().map(|item| self.entry(item)))
                .spacing(3)
                .into()
        };
        let used = matches!(&self.status, Some(s) if matches!(s.current, Desktop::Environment(_)));
        let doing = self.waiting().map(|doing| {
            row![
                spinner(15.0, self.clock(), style::accent_ink),
                small(format!("{doing}…"))
            ]
            .spacing(9)
            .align_y(Center)
            .padding([4, 11])
        });
        let back = used.then(|| {
            act(
                Icon::Undo,
                "Use my own files",
                Look::Plain,
                self.free(Message::Go(Go::Off)),
            )
        });
        container(
            column![
                container(brand).padding([6, 8]),
                places,
                label,
                scrollable(entries)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new().width(5).scroller_width(5)
                    ))
                    .style(style::scroll)
                    .height(Fill),
                doing,
                back,
            ]
            .spacing(GAP),
        )
        .width(264)
        .height(Fill)
        .padding(GAP)
        .style(style::sidebar)
        .into()
    }

    fn entry<'a>(&'a self, item: &'a Item) -> View<'a> {
        let id = item.env.id();
        // Many people call theirs "Dotfiles", so the author is shown too.
        let author = id.split('/').next().unwrap_or_default();
        let (says, ink): (String, fn(&iced::Theme) -> iced::Color) =
            match (self.in_use(id), &item.news) {
                (Some(true), _) => ("Running now".into(), style::good_ink),
                (Some(false), _) => ("In use".into(), style::good_ink),
                (None, Some(News::Harmful(_))) => ("Reported as harmful".into(), style::bad_ink),
                (None, Some(_)) => ("Newer version available".into(), style::accent_ink),
                (None, None) => (format!("{}, {author}", item.compositor), style::quiet_ink),
            };
        let first = item.env.manifest.package.previews.first();
        let key = (id.to_owned(), THUMB.to_owned());
        let thumb = self.shot(
            &key,
            Desk::new(item),
            Frame::new(38.0, 7.0).expected(first.is_some()),
        );
        let thumb = match first {
            Some(p) => self.lazy(thumb, Want::Thumb(id.to_owned()), &p.file),
            None => thumb,
        };
        let about = self.page.is_dialog()
            || matches!(
                self.page,
                Page::Home | Page::Export | Page::Details | Page::Update | Page::Changes(_)
            );
        let look = Look::Row(about && self.chosen.as_deref() == Some(id));
        button(
            row![
                container(thumb).width(60),
                column![
                    text(clean(&item.env.manifest.package.name))
                        .size(14)
                        .font(bold())
                        .wrapping(Wrapping::WordOrGlyph),
                    text(clean(&says)).size(12).style(style::words(ink))
                ]
                .spacing(2),
            ]
            .spacing(11)
            .align_y(Center),
        )
        .width(Fill)
        .padding(7)
        .style(move |theme, status| look.style(theme, status))
        .on_press(Message::Choose(id.to_owned()))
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
            let fix = press("Put them back", Look::Main, self.free(Message::Recover));
            return Some(notice(true, row![words, fix].spacing(GAP).align_y(Center)));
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
            notice(true, words)
        })
    }

    /// What happened, at the bottom of the window.
    fn told(&self) -> Option<View<'_>> {
        let notice = self.notice.as_ref()?;
        let Notice {
            bad, title, lines, ..
        } = notice;
        let more = (!lines.is_empty()).then(|| {
            let lines = column(lines.iter().take(MOST).map(small)).spacing(4);
            container(scrollable(lines.width(Fill)).style(style::scroll)).max_height(140)
        });
        let words = column![body(title.clone()), more].spacing(4).width(Fill);
        let (which, ink): (_, fn(&iced::Theme) -> iced::Color) = if *bad {
            (Icon::Warning, style::bad_ink)
        } else {
            (Icon::Check, style::good_ink)
        };
        // Runs out as the message is about to leave.
        let left = self.stays(notice).map(|left| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let part = (left * 1000.0) as u16;
            row![
                container(space())
                    .width(iced::FillPortion(part.max(1)))
                    .height(3)
                    .style(style::filled(ink)),
                space().width(iced::FillPortion(1001 - part.min(1000)))
            ]
        });
        let card = container(
            column![
                row![
                    icon(which, 20.0, ink),
                    words,
                    press("Close", Look::Bare, Some(Message::Dismiss))
                ]
                .spacing(GAP)
                .align_y(Center),
                left
            ]
            .spacing(8),
        )
        .padding([12, 16])
        .max_width(580)
        .style(style::toast(*bad));
        let up = 24.0 * self.notice_shown(notice);
        Some(
            container(opaque(card))
                .center_x(Fill)
                .align_bottom(Fill)
                .padding(iced::padding::horizontal(24).bottom(up))
                .into(),
        )
    }
}
