//! Rices to choose from.

use donburi_core::manifest::ColorScheme;
use iced::{
    Center, Fill, Shrink, border,
    widget::{button, column, container, grid, row, sensor, space, stack, text, text::Wrapping},
};

use super::parts::{View, act, body, bold, clean, field, opening, press, small};
use crate::{
    app::{App, FIELD, Message, Want},
    art::Desk,
    icon::{Icon, icon, spinner},
    jobs::{Card, cover},
    style::{self, Look},
};

/// The widest a card gets, the height of its picture, and of the whole card.
const WIDTH: f32 = 340.0;
const PICTURE: f32 = 168.0;
const HEIGHT: f32 = 326.0;

impl App {
    pub fn pantry(&self) -> View<'_> {
        let opening = opening(
            "Pantry",
            "Rices that people share, free to use. Somebody looked at each version before it was listed, but nobody can promise that it is safe.",
        );
        // Before the first fetch there is a list, but nothing on it.
        let known = self
            .shelf
            .as_ref()
            .filter(|s| self.busy.is_none() || s.pantries == 0 || !s.cards.is_empty());
        let Some(shelf) = known else {
            let shown = if self.busy.is_some() {
                column![
                    self.blank(Fill, 44.0, style::ROUND),
                    cards((0..6).map(|_| self.blank_card()))
                ]
                .spacing(20)
            } else {
                column![
                    body("The pantry could not be read."),
                    act(
                        Icon::Refresh,
                        "Try again",
                        Look::Main,
                        Some(Message::LookAgain)
                    )
                ]
                .spacing(16)
            };
            return column![opening, shown].spacing(24).into();
        };
        if shelf.pantries == 0 {
            return column![
                opening,
                body("Donburi has no pantry to look in. Give the git address of one."),
                self.input("https://example.com/them/pantry"),
                self.answers("Look in it", Look::Main, !self.field.trim().is_empty()),
            ]
            .spacing(16)
            .into();
        }
        let search = stack![
            field("Search by name, tag or program", &self.query.words)
                .id(FIELD)
                .on_input(Message::Words)
                .padding(iced::padding::vertical(11).left(42).right(13)),
            container(icon(Icon::Search, 17.0, style::quiet_ink))
                .center_y(Fill)
                .padding(iced::padding::left(14)),
        ];
        let refresh: View<'_> = if self.waiting().is_some() && self.looking.is_none() {
            container(spinner(18.0, self.clock(), style::accent_ink))
                .padding([10, 40])
                .into()
        } else {
            act(
                Icon::Refresh,
                "Refresh",
                Look::Plain,
                self.free(Message::LookAgain),
            )
        };
        let pill = |words, on, message| press(words, Look::Pill(on), Some(message));
        // Pressing the one that is on lets everything through again.
        let compositors = shelf.compositors.iter().map(|(id, name)| {
            let on = self.query.compositor.as_ref() == Some(id);
            let to = (!on).then(|| id.clone());
            pill(name, on, Message::OnlyCompositor(to))
        });
        let schemes = [("Dark", ColorScheme::Dark), ("Light", ColorScheme::Light)]
            .into_iter()
            .map(|(name, scheme)| {
                let on = self.query.scheme == Some(scheme);
                pill(name, on, Message::OnlyScheme((!on).then_some(scheme)))
            });
        let found = self.cards();
        let count = found.len();
        let says = match (shelf.cards.len(), count) {
            (0, _) => "Nothing is listed yet.".to_owned(),
            (_, 0) => "Nothing matches.".to_owned(),
            (_, 1) => "1 rice".to_owned(),
            (_, n) => format!("{n} rices"),
        };
        // More are added when the end of these comes near.
        let more = (count > self.cards).then(|| {
            sensor(cards((0..3).map(|_| self.blank_card())))
                .on_show(|_| Message::MoreCards)
                .key((self.cards, self.query.words.clone()))
                .anticipate(600)
        });
        column![
            opening,
            column![
                row![container(search).width(Fill), refresh]
                    .spacing(8)
                    .align_y(Center),
                row(compositors.chain(schemes))
                    .spacing(8)
                    .wrap()
                    .vertical_spacing(8),
            ]
            .spacing(12),
            small(says),
            cards(found.into_iter().take(self.cards).map(|c| self.card(c))),
            more,
        ]
        .spacing(20)
        .into()
    }

    fn card<'a>(&'a self, card: &'a Card) -> View<'a> {
        let r = &card.found.rice;
        let address = card.found.address();
        let key = cover(&card.found);
        let desk = Desk::listed(r, &card.roles);
        let round = border::top(style::LARGE - 1.0);
        let picture = self.shot(&key, r.picture.is_some(), desk, PICTURE, round, 1.0);
        let picture = if r.picture.is_some() {
            self.lazy(picture, Want::Cover(address.clone()), &key.1)
        } else {
            picture
        };
        let author = r.id.split('/').next().unwrap_or_default();
        let have = self.items.iter().any(|i| i.env.id() == r.id);
        let coming = self.looking.as_ref() == Some(&address);
        let label = |which, words: &'a str, ink: fn(&iced::Theme) -> iced::Color| {
            row![
                icon(which, 15.0, ink),
                text(words).size(13).font(bold()).style(style::words(ink))
            ]
            .spacing(6)
            .align_y(Center)
        };
        let foot = if coming {
            row![
                spinner(15.0, self.clock(), style::accent_ink),
                small("Getting the files…")
            ]
            .spacing(6)
            .align_y(Center)
        } else if have {
            label(Icon::Check, "You have it", style::good_ink)
        } else if r.unavailable {
            label(
                Icon::Warning,
                "Its repository cannot be reached now",
                style::bad_ink,
            )
        } else {
            label(Icon::Eye, "Look inside", style::accent_ink)
        };
        let message = if have {
            Some(Message::Choose(r.id.clone()))
        } else {
            (!r.unavailable).then_some(Message::Look(address))
        };
        let words = column![
            text(clean(&r.name))
                .size(16)
                .font(bold())
                .wrapping(Wrapping::None),
            text(clean(&format!(
                "{}  ·  {}  ·  {author}",
                card.compositor, r.version
            )))
            .size(12)
            .wrapping(Wrapping::None)
            .style(style::words(style::quiet_ink)),
            container(small(&*r.summary)).height(Fill).clip(true),
            foot,
        ]
        .spacing(5);
        button(column![
            picture,
            container(words)
                .padding(iced::padding::all(14).top(12))
                .height(Fill)
                .clip(true)
        ])
        .width(Fill)
        .height(HEIGHT)
        .padding(1)
        .style(style::card)
        .on_press_maybe(message.and_then(|m| self.free(m)))
        .into()
    }

    fn blank_card<'a>(&self) -> View<'a> {
        container(column![
            self.blank(Fill, PICTURE, border::top(style::LARGE - 1.0)),
            container(self.blank_lines(&[130.0, 180.0, 210.0])).padding(14),
            space().height(Fill),
        ])
        .padding(1)
        .height(HEIGHT)
        .width(Fill)
        .style(style::panel)
        .into()
    }
}

fn cards<'a>(all: impl Iterator<Item = View<'a>>) -> View<'a> {
    grid(all).fluid(WIDTH).spacing(18).height(Shrink).into()
}
