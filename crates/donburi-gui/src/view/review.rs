//! Something that is not imported yet. For a rice from the pantry the page is there before its
//! files are, with what the list says about it.

use iced::{
    Center, Fill,
    widget::{column, container, row, space, stack, text},
};

use super::{
    banner::Banner,
    parts::{
        View, act, body, bold, chip, clean, divided, heading, list, notice, panel, press, small,
    },
};
use crate::{
    app::{App, Message, Peek},
    art::Desk,
    icon::{Icon, spinner},
    jobs::{Found, cover},
    style::{self, Look},
};

const TRUST: &str = "These are programs as well as settings. Once you use it, it can do anything you can, so add it only if you trust where it comes from.";

fn facts(
    compositor: &str,
    version: &str,
    authors: &[String],
    license: Option<&str>,
) -> Vec<String> {
    let mut facts = vec![compositor.to_owned(), format!("version {version}")];
    facts.push(format!("by {}", authors.join(", ")));
    facts.extend(license.map(str::to_owned));
    facts
}

fn tags<'a>(tags: &[String]) -> Option<View<'a>> {
    (!tags.is_empty()).then(|| {
        let each = tags
            .iter()
            .take(12)
            .map(|tag| chip(None, tag.as_str(), style::quiet_ink));
        row(each).spacing(6).wrap().vertical_spacing(6).into()
    })
}

/// A part, with something about it beside its name.
fn part<'a>(name: &str, about: View<'a>) -> View<'a> {
    row![
        container(text(clean(name)).size(15).font(bold())).width(150),
        container(about).width(Fill)
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

impl App {
    pub fn peek_banner<'a>(&'a self, peek: &'a Peek) -> View<'a> {
        let r = &peek.card.found.rice;
        self.banner(Banner {
            picture: None,
            soft: Some(cover(&peek.card.found)),
            coming: r.picture.is_some(),
            desk: Desk::listed(r, &peek.card.roles),
            leaving: None,
            chips: Vec::new(),
            name: &r.name,
            facts: facts(
                &peek.card.compositor,
                &r.version,
                &r.authors,
                Some(&r.license),
            ),
            palette: &r.palette,
        })
    }

    /// What is known of a rice before its files are here, and places for the rest.
    pub fn peek<'a>(&'a self, peek: &'a Peek) -> View<'a> {
        let r = &peek.card.found.rice;
        let cancel = press("Cancel", Look::Bare, Some(Message::Back));
        let (answers, parts): (View<'_>, View<'_>) = if peek.failed {
            let again = Message::Look(peek.card.found.address());
            (
                row![
                    act(Icon::Refresh, "Try again", Look::Main, Some(again)),
                    cancel
                ]
                .spacing(8)
                .into(),
                small("The files could not be fetched, so there is no more to show."),
            )
        } else {
            let lines = r
                .programs
                .iter()
                .zip([230.0, 180.0, 260.0].into_iter().cycle());
            let lines = lines.map(|(name, width)| part(name, self.blank(width, 14.0, 7.0)));
            (
                row![
                    press("Add it", Look::Main, None),
                    cancel,
                    spinner(16.0, self.clock(), style::accent_ink),
                    small("Getting the files…")
                ]
                .spacing(8)
                .align_y(Center)
                .into(),
                panel(divided(lines)),
            )
        };
        column![
            body(&*r.summary),
            tags(&r.tags),
            answers,
            notice(true, body(TRUST)),
            column![heading("Parts"), parts].spacing(8),
        ]
        .spacing(20)
        .into()
    }

    pub fn found_banner<'a>(&'a self, found: &'a Found) -> View<'a> {
        let p = &found.manifest.package;
        let palette = &found.manifest.appearance.palette;
        self.banner(Banner {
            picture: found.preview().map(|(key, _)| key),
            soft: self.cover_of(&p.id),
            coming: !p.previews.is_empty(),
            desk: Desk::of(palette, &[donburi_core::common::Role::Bar]),
            leaving: None,
            chips: Vec::new(),
            name: &p.name,
            facts: facts(
                &found.compositor,
                &p.version,
                &p.authors,
                p.license.as_deref(),
            ),
            palette,
        })
    }

    pub fn review<'a>(&'a self, found: &'a Found) -> View<'a> {
        let p = &found.manifest.package;
        let r = &found.review;
        let parts = r
            .components
            .iter()
            .map(|(name, how)| part(name, small(how.as_str())));
        let rest = column![
            list("Warnings", &r.warnings),
            list("Scripts in it", &r.scripts),
            list("Started by the compositor's own config", &r.autostart),
            (!r.components.is_empty())
                .then(|| column![heading("Parts"), panel(divided(parts))].spacing(8)),
            list("To know", &found.package.notes),
        ]
        .spacing(20);
        column![
            body(&*p.summary),
            tags(&p.tags),
            self.answers("Add it", Look::Main, true),
            notice(true, body(TRUST)),
            // This takes the place of what was still missing.
            stack![
                rest,
                container(space())
                    .width(Fill)
                    .height(Fill)
                    .style(style::curtain(self.arrived()))
            ],
        ]
        .spacing(20)
        .into()
    }

    /// The key of a rice's picture in the pantry, if it was read.
    fn cover_of(&self, id: &str) -> Option<(String, String)> {
        let cards = self.shelf.iter().flat_map(|s| &s.cards);
        cards
            .filter(|c| c.found.rice.id == id)
            .map(|c| cover(&c.found))
            .find(|key| self.pictures.contains_key(key))
    }
}
