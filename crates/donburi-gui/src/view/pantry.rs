//! Rices to choose from.

use donburi_core::manifest::ColorScheme;
use iced::{
    Center, Fill, FillPortion, Shrink, border,
    widget::{
        button, column, container, grid, mouse_area, row, sensor, space, stack, text,
        text::Wrapping,
    },
};

use super::parts::{Frame, View, act, body, bold, clean, field, opening, small, swatches};
use crate::{
    app::{App, FIELD, Message, Want},
    art::{Desk, colour},
    icon::{Icon, icon, spinner},
    jobs::{Card, cover},
    style::{self, Look, Own},
};

/// The widest a card gets, the height of its picture, and of the whole card.
const WIDTH: f32 = 340.0;
const PICTURE: f32 = 168.0;
const HEIGHT: f32 = 326.0;
/// The height of the rice that is picked out.
const PICK: f32 = 290.0;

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
        let refresh: View<'_> = if self.waiting().is_some() {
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
        let pill = |words: &'_ str, count: usize, on, message| -> View<'_> {
            let look = Look::Pill(on);
            let count = text(count.to_string())
                .size(12)
                .style(move |theme: &iced::Theme| text::Style {
                    color: Some(look.ink(theme, true).scale_alpha(0.6)),
                });
            button(
                row![text(words.to_owned()).size(14).font(bold()), count]
                    .spacing(7)
                    .align_y(Center),
            )
            .padding([8, 15])
            .style(move |theme, status| look.style(theme, status))
            .on_press(message)
            .into()
        };
        let rices = || shelf.cards.iter().map(|c| &c.found.rice);
        // Pressing the one that is on lets everything through again.
        let compositors = shelf.compositors.iter().map(|(id, name)| {
            let on = self.query.compositor.as_ref() == Some(id);
            let to = (!on).then(|| id.clone());
            let count = rices().filter(|r| r.compositor == *id).count();
            pill(name, count, on, Message::OnlyCompositor(to))
        });
        let schemes = [("Dark", ColorScheme::Dark), ("Light", ColorScheme::Light)]
            .into_iter()
            .map(|(name, scheme)| {
                let on = self.query.scheme == Some(scheme);
                let count = rices().filter(|r| r.color_scheme == Some(scheme)).count();
                pill(
                    name,
                    count,
                    on,
                    Message::OnlyScheme((!on).then_some(scheme)),
                )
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
        // Somebody who searches knows what they want.
        let all = self.query.words.trim().is_empty()
            && self.query.compositor.is_none()
            && self.query.scheme.is_none();
        let pick = self.picked().filter(|_| all && count > 1);
        column![
            opening,
            pick.map(|(card, before)| self.pick(card, before)),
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
            cards(
                found
                    .into_iter()
                    .take(self.cards)
                    .enumerate()
                    .map(|(n, c)| self.card(n, c))
            ),
            more,
        ]
        .spacing(20)
        .into()
    }

    /// One rice in its own colours, over the one that was picked before.
    fn pick<'a>(&'a self, card: &'a Card, before: Option<(&'a Card, f32)>) -> View<'a> {
        let r = &card.found.rice;
        let shown = before.map_or(1.0, |(_, shown)| shown);
        let own = Own::of(&r.palette);
        let own = before.map_or(own, |(old, shown)| {
            Own::between(Own::of(&old.found.rice.palette), own, shown)
        });
        let round = border::right(21.0);
        let picture = |card: &'a Card, shown| {
            let frame = Frame::new(PICK, round).expected(true).shown(shown);
            let desk = Desk::listed(&card.found.rice, &card.roles);
            let key = cover(&card.found);
            let picture = self.shot(&key, desk, frame);
            self.lazy(picture, Want::Cover(card.found.address()), &key.1)
        };
        let below = before.map_or_else(|| space().into(), |(old, _)| picture(old, 1.0));
        // The words are there at once in the end, and fade while the colours do.
        let ink = move |amount: f32| own.ink.scale_alpha(amount * (0.25 + 0.75 * shown));
        let have = self.items.iter().any(|i| i.env.id() == r.id);
        let (words, message) = if have {
            ("Open it", self.free(Message::Choose(r.id.clone())))
        } else {
            ("Have a look", Some(Message::Look(card.found.address())))
        };
        let press = |words: &'a str, main, message| {
            button(text(words).size(14).font(bold()))
                .padding([10, 18])
                .style(own.button(main))
                .on_press_maybe(message)
        };
        let about = column![
            text(if self.asked_another() {
                "How about this one?"
            } else {
                "Today's pick"
            })
            .size(13)
            .font(bold())
            .color(own.accent()),
            text(clean(&r.name)).size(32).font(bold()).color(ink(1.0)),
            container(text(clean(&r.summary)).size(15).color(ink(0.85)))
                .max_height(66)
                .clip(true),
            text(clean(&format!(
                "{}  ·  by {}",
                card.compositor,
                r.authors.join(", ")
            )))
            .size(13)
            .wrapping(Wrapping::None)
            .color(ink(0.65)),
            space().height(6),
            row![
                press(words, true, message),
                press("Another one", false, Some(Message::Another))
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(9);
        container(
            row![
                container(about)
                    .padding(iced::padding::horizontal(28))
                    .center_y(Fill)
                    .width(FillPortion(9))
                    .clip(true),
                container(stack![below, picture(card, shown)].width(Fill).height(PICK))
                    .width(FillPortion(11)),
            ]
            .height(PICK),
        )
        .padding(1)
        .width(Fill)
        .style(own.panel())
        .into()
    }

    fn card<'a>(&'a self, place: usize, card: &'a Card) -> View<'a> {
        let r = &card.found.rice;
        let address = card.found.address();
        let key = cover(&card.found);
        let desk = Desk::listed(r, &card.roles);
        let round = border::top(style::LARGE - 1.0);
        let frame = Frame::new(PICTURE, round)
            .expected(r.picture.is_some())
            .zoom(1.0 + 0.07 * self.drawn_out(&address));
        let picture = self.shot(&key, desk, frame);
        let picture = if r.picture.is_some() {
            self.lazy(picture, Want::Cover(address.clone()), &key.1)
        } else {
            picture
        };
        let author = r.id.split('/').next().unwrap_or_default();
        let have = self.items.iter().any(|i| i.env.id() == r.id);
        let label = |which, words: &'a str, ink: fn(&iced::Theme) -> iced::Color| {
            row![
                icon(which, 15.0, ink),
                text(words).size(13).font(bold()).style(style::words(ink))
            ]
            .spacing(6)
            .align_y(Center)
        };
        let foot = if have {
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
            self.free(Message::Choose(r.id.clone()))
        } else {
            (!r.unavailable).then_some(Message::Look(address.clone()))
        };
        let words = column![
            row![
                container(
                    text(clean(&r.name))
                        .size(16)
                        .font(bold())
                        .wrapping(Wrapping::None)
                )
                .width(Fill)
                .clip(true),
                swatches(&r.palette, 16.0)
            ]
            .spacing(8)
            .align_y(Center),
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
        let light = colour(&r.palette, "accent").unwrap_or(style::BLUE);
        let card = button(column![
            picture,
            container(words)
                .padding(iced::padding::all(14).top(12))
                .height(Fill)
                .clip(true)
        ])
        .width(Fill)
        .height(HEIGHT)
        .padding(1)
        .style(style::glowing(light))
        .on_press_maybe(message);
        let shown = self.dealt(place);
        stack![
            mouse_area(card)
                .on_enter(Message::Hover(address.clone(), true))
                .on_exit(Message::Hover(address, false)),
            container(space())
                .width(Fill)
                .height(Fill)
                .style(style::cover(shown)),
        ]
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
