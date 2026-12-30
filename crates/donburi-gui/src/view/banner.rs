//! The picture at the top of a page, as wide as the page, with the name on its lower part.

use std::collections::BTreeMap;

use iced::{
    Center, Color, Fill, Theme, border,
    widget::{
        button, column, container, image, mouse_area, opaque, row, space, stack, text,
        text::Wrapping,
    },
};

use super::parts::{Frame, View, bold, clean, press, small, swatches};
use crate::{
    app::{App, Message, Page, Picture},
    art::Desk,
    icon::{Icon, icon},
    style::{self, GAP, Look},
};

const HEIGHT: f32 = 390.0;

type Key = (String, String);

pub struct Banner<'a> {
    /// The large picture.
    pub picture: Option<Key>,
    /// A small one that may be there earlier, and is a softer sight than a drawing.
    pub soft: Option<Key>,
    /// Whether any picture is to be waited for.
    pub coming: bool,
    pub desk: Desk,
    /// What was here before, and how far it is covered.
    pub leaving: Option<(Key, Desk, f32)>,
    pub chips: Vec<View<'a>>,
    pub name: &'a str,
    pub facts: Vec<String>,
    pub palette: &'a BTreeMap<String, String>,
}

impl App {
    pub fn banner<'a>(&'a self, banner: Banner<'a>) -> View<'a> {
        let frame = Frame::new(HEIGHT, 0.0);
        let leaves = banner.leaving.is_some();
        let (below, shown) = match banner.leaving {
            Some((key, desk, shown)) => (Some(self.shot(&key, desk, frame)), shown),
            None => (None, 1.0),
        };
        let frame = frame.shown(shown);
        let soft = banner.soft.filter(|key| self.is_ready(key));
        let desk = banner.desk.shown(if soft.is_some() { 0.0 } else { 1.0 });
        let expected = banner.coming && soft.is_none();
        // The drawing below is never seen, as the picture is there.
        let soft = soft.map(|key| {
            let desk = Desk::of(banner.palette, &[]);
            self.shot(&key, desk, frame)
        });
        let ready = banner
            .picture
            .as_ref()
            .is_some_and(|key| self.is_ready(key));
        let key = banner.picture.unwrap_or_default();
        let none = || space().into();
        let picture = stack![
            below.unwrap_or_else(none),
            soft.unwrap_or_else(none),
            self.shot(&key, desk, frame.expected(expected)),
        ]
        .width(Fill)
        .height(HEIGHT);
        let picture: View<'_> = if ready {
            mouse_area(picture)
                .on_press(Message::Zoom(true))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        } else {
            picture.into()
        };
        let words = column![
            row(banner.chips).spacing(6),
            text(clean(banner.name))
                .size(40)
                .font(bold())
                .wrapping(Wrapping::WordOrGlyph),
            row![
                container(small(banner.facts.join("  ·  "))).width(Fill),
                swatches(banner.palette, 22.0)
            ]
            .spacing(GAP)
            .align_y(Center),
        ]
        .spacing(8);
        let see = ready.then(|| {
            container(
                button(
                    row![
                        icon(Icon::Eye, 15.0, |_: &Theme| Color::WHITE),
                        text("See the picture").size(13)
                    ]
                    .spacing(7)
                    .align_y(Center),
                )
                .padding([7, 13])
                .style(style::glass)
                .on_press(Message::Zoom(true)),
            )
            .align_right(Fill)
            .padding(18)
        });
        stack![
            picture,
            container(space())
                .width(Fill)
                .height(Fill)
                .style(style::horizon),
            container(container(words).max_width(super::WIDE).width(Fill))
                .align_bottom(Fill)
                .center_x(Fill)
                .padding(iced::padding::horizontal(super::SIDE)),
            container(space())
                .width(Fill)
                .height(Fill)
                .style(style::mist(if leaves { self.page_shown() } else { 1.0 })),
            see,
        ]
        .height(HEIGHT)
        .width(Fill)
        .into()
    }

    /// The picture of this page, and what it shows.
    fn large(&self) -> Option<(Key, &str)> {
        if let Page::Review(found) = &self.page {
            return found.preview();
        }
        let env = &self.item()?.env;
        let first = env.manifest.package.previews.first()?;
        Some(((env.id().to_owned(), first.file.clone()), &first.alt))
    }

    /// The picture as large as the window.
    pub fn zoomed(&self) -> Option<View<'_>> {
        let (key, alt) = self.large().filter(|_| self.zoom)?;
        let Some(Picture::Ready(handle, ..)) = self.pictures.get(&key) else {
            return None;
        };
        let words = (!alt.is_empty()).then(|| {
            text(clean(alt))
                .size(14)
                .center()
                .width(Fill)
                .color(Color::WHITE)
        });
        let shown = column![
            image(handle.clone())
                .width(Fill)
                .height(Fill)
                .border_radius(border::radius(12)),
            words,
            press("Close the picture", Look::Plain, Some(Message::Zoom(false)))
        ]
        .spacing(14)
        .align_x(Center);
        Some(opaque(
            mouse_area(
                container(shown)
                    .center(Fill)
                    .padding(36)
                    .style(style::veil(1.0, 0.86)),
            )
            .on_press(Message::Zoom(false)),
        ))
    }
}
