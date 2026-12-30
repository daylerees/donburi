//! What the pages are made of.

use std::collections::BTreeMap;

use iced::{
    Center, Element, Fill, Font, border, font,
    widget::{
        button, canvas, column, container, image, row, rule, sensor, space, stack, text,
        text::Wrapping, text_input, tooltip,
    },
};

use crate::{
    app::{App, FIELD, Message, Picture, Want},
    art::Desk,
    icon::{Icon, icon, spinner},
    style::{self, Look, ROUND},
};

pub type View<'a> = Element<'a, Message>;

/// Long lists are cut here, with a line that says how many more there are.
pub const MOST: usize = 200;

/// Text from packages can come from anyone, so control characters are left out. That includes
/// those that change the direction of text and could make a path look like another.
pub fn clean(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    text.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !hidden(*c))
        .collect()
}

pub fn bold() -> Font {
    Font {
        weight: font::Weight::Semibold,
        ..Font::DEFAULT
    }
}

pub fn title<'a>(words: &str) -> View<'a> {
    text(clean(words)).size(30).font(bold()).into()
}

pub fn heading<'a>(words: impl Into<String>) -> View<'a> {
    text(words.into()).size(16).font(bold()).into()
}

pub fn body<'a>(words: impl Into<String>) -> View<'a> {
    text(clean(&words.into()))
        .size(15)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

pub fn small<'a>(words: impl Into<String>) -> View<'a> {
    text(clean(&words.into()))
        .size(13)
        .wrapping(Wrapping::WordOrGlyph)
        .style(style::words(style::quiet_ink))
        .into()
}

pub fn code<'a>(words: &str) -> View<'a> {
    text(clean(words))
        .size(13)
        .font(Font::MONOSPACE)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

/// A title, and what the page is for.
pub fn opening<'a>(words: &str, about: impl Into<String>) -> View<'a> {
    column![title(words), body(about)].spacing(8).into()
}

/// A button that is off when it has nothing to do.
pub fn press<'a>(words: &'a str, look: Look, message: Option<Message>) -> View<'a> {
    button(text(words).size(14).font(bold()))
        .padding([9, 16])
        .style(move |theme, status| look.style(theme, status))
        .on_press_maybe(message)
        .into()
}

pub fn act<'a>(which: Icon, words: &'a str, look: Look, message: Option<Message>) -> View<'a> {
    let works = message.is_some();
    button(
        row![
            icon(which, 16.0, move |theme| look.ink(theme, works)),
            text(words).size(14).font(bold())
        ]
        .spacing(8)
        .align_y(Center),
    )
    .padding([9, if look == Look::Bare { 11 } else { 15 }])
    .style(move |theme, status| look.style(theme, status))
    .on_press_maybe(message)
    .into()
}

/// A large button with a picture, and words about what it does.
pub fn tile<'a>(which: Icon, words: &'a str, about: &'a str, message: Option<Message>) -> View<'a> {
    let plate = container(icon(which, 22.0, style::accent_ink))
        .center(44)
        .style(style::plate);
    button(
        column![
            plate,
            column![text(words).size(15).font(bold()), small(about)].spacing(4)
        ]
        .spacing(14),
    )
    .width(Fill)
    .height(154)
    .padding(18)
    .style(style::card)
    .on_press_maybe(message)
    .into()
}

pub fn chip<'a>(
    which: Option<Icon>,
    words: impl Into<String>,
    ink: fn(&iced::Theme) -> iced::Color,
) -> View<'a> {
    container(
        row![
            which.map(|i| icon(i, 13.0, ink)),
            text(clean(&words.into()))
                .size(12)
                .font(bold())
                .style(style::words(ink))
        ]
        .spacing(5)
        .align_y(Center),
    )
    .padding([4, 10])
    .style(style::chip(ink))
    .into()
}

/// A titled list, or nothing if it is empty.
pub fn list<'a>(name: &str, lines: &[String]) -> Option<View<'a>> {
    (!lines.is_empty()).then(|| {
        let more = lines.len().saturating_sub(MOST);
        column![
            heading(name),
            panel(
                column(lines.iter().take(MOST).map(body))
                    .push((more > 0).then(|| small(format!("and {more} more"))))
                    .spacing(7)
            )
        ]
        .spacing(8)
        .into()
    })
}

pub fn panel<'a>(inside: impl Into<View<'a>>) -> View<'a> {
    container(inside)
        .padding(18)
        .width(Fill)
        .style(style::panel)
        .into()
}

pub fn notice<'a>(bad: bool, inside: impl Into<View<'a>>) -> View<'a> {
    let which = if bad { Icon::Warning } else { Icon::Check };
    let ink = if bad { style::bad_ink } else { style::good_ink };
    container(
        row![icon(which, 20.0, ink), inside.into()]
            .spacing(12)
            .align_y(Center),
    )
    .padding(16)
    .width(Fill)
    .style(style::notice(bad))
    .into()
}

pub fn field<'a>(hint: &'a str, now: &'a str) -> text_input::TextInput<'a, Message> {
    text_input(hint, now)
        .size(15)
        .padding([11, 13])
        .style(style::field)
}

/// How a picture is shown.
#[derive(Clone, Copy)]
pub struct Frame {
    height: f32,
    round: border::Radius,
    /// How much of it is there, from 0 to 1.
    shown: f32,
    zoom: f32,
    /// Whether there is a picture to wait for.
    expected: bool,
}

impl Frame {
    pub fn new(height: f32, round: impl Into<border::Radius>) -> Self {
        Frame {
            height,
            round: round.into(),
            shown: 1.0,
            zoom: 1.0,
            expected: false,
        }
    }

    pub fn expected(self, expected: bool) -> Self {
        Frame { expected, ..self }
    }

    pub fn shown(self, shown: f32) -> Self {
        Frame { shown, ..self }
    }

    pub fn zoom(self, zoom: f32) -> Self {
        Frame { zoom, ..self }
    }
}

/// The colours of a palette, as dots.
pub fn swatches<'a>(palette: &BTreeMap<String, String>, size: f32) -> View<'a> {
    let each = palette.iter().take(8).filter_map(|(name, value)| {
        let colour = value.parse().ok()?;
        let dot = container(space()).width(size).height(size);
        let says = container(small(format!("{name}  {value}")))
            .padding([5, 9])
            .style(style::panel);
        let dot = dot.style(style::swatch(colour));
        Some(tooltip(dot, says, tooltip::Position::Top).into())
    });
    row(each).spacing(if size > 18.0 { 3 } else { 0 }).into()
}

/// Lines with a rule between them.
pub fn divided<'a>(lines: impl Iterator<Item = View<'a>>) -> View<'a> {
    let mut out = column![].spacing(13);
    for (n, line) in lines.enumerate() {
        out = out
            .push((n > 0).then(|| rule::horizontal(1).style(rule::weak)))
            .push(line);
    }
    out.into()
}

impl App {
    /// The message, unless something is going on. Until that is shown, pressing does nothing.
    pub fn free(&self, message: Message) -> Option<Message> {
        self.waiting().is_none().then_some(message)
    }

    pub fn input<'a>(&'a self, hint: &'a str) -> View<'a> {
        field(hint, &self.field)
            .id(FIELD)
            .on_input_maybe(self.busy.is_none().then_some(Message::Field))
            .on_submit_maybe(self.free(Message::Submit))
            .into()
    }

    /// The button that goes ahead, and the one that goes back. The first says what is going on
    /// while it is.
    pub fn answers<'a>(&'a self, yes: &'a str, look: Look, may: bool) -> View<'a> {
        let yes = match self.waiting() {
            Some(doing) => button(
                row![
                    spinner(16.0, self.clock(), style::accent_ink),
                    text(format!("{doing}…")).size(14).font(bold())
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding([9, 16])
            .style(move |theme, status| look.style(theme, status))
            .into(),
            None => press(yes, look, may.then_some(Message::Submit)),
        };
        row![yes, press("Cancel", Look::Bare, self.free(Message::Back)),]
            .spacing(8)
            .into()
    }

    /// A place that something will fill soon.
    pub fn blank<'a>(
        &self,
        width: impl Into<iced::Length>,
        height: f32,
        round: impl Into<border::Radius>,
    ) -> View<'a> {
        container(space())
            .width(width)
            .height(height)
            .style(style::shimmer(self.clock(), 1.0, round.into()))
            .into()
    }

    /// Lines of text that are not there yet.
    pub fn blank_lines<'a>(&self, widths: &[f32]) -> View<'a> {
        column(widths.iter().map(|w| self.blank(*w, 14.0, 7.0)))
            .spacing(12)
            .into()
    }

    /// A picture, over a drawing that stands in for it until it is there and if there is none.
    pub fn shot<'a>(&'a self, key: &(String, String), desk: Desk, frame: Frame) -> View<'a> {
        let Frame {
            height,
            round,
            shown,
            zoom,
            expected,
        } = frame;
        // On the graphics card, iced 0.14 gives each corner of an image the radius of the opposite
        // one. Its software renderer does not round them at all.
        let turned = border::Radius {
            top_left: round.bottom_right,
            top_right: round.bottom_left,
            bottom_right: round.top_left,
            bottom_left: round.top_right,
        };
        let picture = self.pictures.get(key);
        // While it appears over something else, the drawing would only be seen through it.
        let there =
            matches!(picture, Some(Picture::Ready(_, since, _)) if self.shown(Some(*since)) >= 1.0);
        let drawn = if there && shown < 1.0 { 0.0 } else { shown };
        let below = canvas(desk.round(round).shown(drawn))
            .width(Fill)
            .height(height);
        let over: Option<View<'a>> = match picture {
            Some(Picture::Ready(handle, since, _)) => Some(
                image(handle.clone())
                    .width(Fill)
                    .height(height)
                    .content_fit(iced::ContentFit::Cover)
                    .border_radius(turned)
                    .scale(zoom)
                    .opacity(self.shown(Some(*since)) * shown)
                    .into(),
            ),
            Some(Picture::Broken) => None,
            None if !expected => None,
            Some(Picture::Loading) | None => Some(
                container(space())
                    .width(Fill)
                    .height(height)
                    .style(style::shimmer(self.clock(), 1.1 * shown, round))
                    .into(),
            ),
        };
        stack![below, over].width(Fill).height(height).into()
    }

    pub fn is_ready(&self, key: &(String, String)) -> bool {
        matches!(self.pictures.get(key), Some(Picture::Ready(..)))
    }

    /// Asks for a picture once this is about to be seen.
    pub fn lazy<'a>(&self, inside: View<'a>, want: Want, version: &str) -> View<'a> {
        let key = (want.clone(), version.to_owned(), self.round);
        sensor(inside)
            .on_show(move |_| Message::Want(want.clone()))
            .key(key)
            .anticipate(300)
            .into()
    }

    /// Several paths or commands, each with a button.
    pub fn commands<'a>(&'a self, words: &'a str, commands: &[String]) -> View<'a> {
        let lines = commands.iter().map(|command| {
            let copied = self.copied.as_ref() == Some(command);
            let (which, says) = if copied {
                (Icon::Check, "Copied")
            } else {
                (Icon::Copy, "Copy")
            };
            container(
                row![
                    container(code(command)).width(Fill),
                    act(
                        which,
                        says,
                        Look::Plain,
                        Some(Message::Copy(command.clone()))
                    )
                ]
                .spacing(12)
                .align_y(Center),
            )
            .padding([10, 14])
            .style(|theme| {
                container::Style::default()
                    .background(style::tone(theme, 0.06))
                    .border(border::rounded(ROUND))
            })
            .into()
        });
        column![small(words)].extend(lines).spacing(8).into()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hidden_characters_are_left_out() {
        assert_eq!(super::clean("a\u{202e}b\n\u{1b}[31m"), "ab[31m");
    }
}
