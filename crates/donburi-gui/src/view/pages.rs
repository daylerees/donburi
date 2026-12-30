//! Pages where something is typed or looked over first.

use donburi_core::{
    common::Role,
    details::LICENSES,
    update::{self, Update},
};
use iced::{
    Center, Fill,
    widget::{column, container, row, space, text, toggler},
};

use super::parts::{
    View, act, body, bold, field, heading, list, notice, opening, panel, press, small, tile, title,
};
use crate::{
    app::{App, Browse, Field, Message, Picture},
    art::Desk,
    icon::{Icon, spinner},
    jobs::{Found, Item, cover},
    style::{self, GAP, Look, ROUND},
};

impl App {
    /// Asks which compositor to take, when the files have several.
    pub fn choose_one(&self) -> Option<View<'_>> {
        (!self.choices.is_empty()).then(|| {
            let each = self
                .choices
                .iter()
                .map(|id| press(id, Look::Plain, self.free(Message::Compositor(id.clone()))));
            column![
                heading("Which desktop do you want?"),
                small("These files have a config for each of these."),
                row(each).spacing(8).wrap()
            ]
            .spacing(6)
            .into()
        })
    }

    pub fn import(&self) -> View<'_> {
        let ready = !self.field.trim().is_empty() && self.choices.is_empty();
        column![
            opening(
                "Import",
                "Give a .rice file, a folder, or the git address of someone's dotfiles."
            ),
            self.input("https://example.com/them/dotfiles"),
            row![
                tile(
                    Icon::File,
                    "Choose a file",
                    "A package that ends in .rice",
                    self.free(Message::Browse(Browse::Rice))
                ),
                tile(
                    Icon::Folder,
                    "Choose a folder",
                    "A package or dotfiles on this computer",
                    self.free(Message::Browse(Browse::Folder))
                ),
            ]
            .spacing(16),
            self.choose_one(),
            small("You see what is in it before it is added. Nothing in it runs until you use it."),
            self.answers("Look inside", Look::Main, ready),
        ]
        .spacing(20)
        .into()
    }

    pub fn review<'a>(&'a self, found: &'a Found) -> View<'a> {
        let p = &found.manifest.package;
        let r = &found.review;
        let parts: Vec<_> = r
            .components
            .iter()
            .map(|(name, how)| format!("{name}: {how}"))
            .collect();
        let palette = &found.manifest.appearance.palette;
        // The pantry's picture, if it was seen there.
        let seen = self.cover_of(&p.id);
        let key = seen.clone().unwrap_or_default();
        let desk = Desk::of(palette, &[Role::Bar]);
        let head = column![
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
            .spacing(8),
            self.answers("Add it", Look::Main, true),
        ]
        .spacing(18)
        .width(Fill);
        column![
            row![
                container(self.shot(&key, seen.is_some(), desk, 200.0, style::LARGE, 1.0)).width(320),
                head
            ]
            .spacing(24)
            .align_y(Center),
            notice(
                true,
                body(
                "These are programs as well as settings. Once you use it, it can do anything you can, so add it only if you trust where it comes from."
            )),
            list("Warnings", &r.warnings),
            list("Scripts in it", &r.scripts),
            list("Started by the compositor's own config", &r.autostart),
            list("Parts", &parts),
            list("To know", &found.package.notes),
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

    pub fn create(&self) -> View<'_> {
        let ready = !self.field.trim().is_empty() && self.choices.is_empty();
        column![
            opening("Copy my desktop", "Makes an environment from the desktop you use now. Your files are only read, and the copy is yours to change."),
            self.input("my-desktop"),
            small("Small letters, numbers and dashes. Put your name in front to share it: sam/my-desktop."),
            self.choose_one(),
            self.answers("Make the copy", Look::Main, ready),
        ]
        .spacing(16)
        .into()
    }

    /// One line of the details page.
    pub fn line<'a>(
        &'a self,
        name: &'a str,
        hint: &'a str,
        now: &'a str,
        which: Field,
    ) -> View<'a> {
        let input = field(hint, now)
            .on_input_maybe(
                self.busy
                    .is_none()
                    .then_some(move |text| Message::Edit(which, text)),
            )
            .on_submit_maybe(self.free(Message::Submit));
        column![text(name).size(14).font(bold()), input]
            .spacing(7)
            .into()
    }

    pub fn edit(&self) -> View<'_> {
        let Some(item) = self.item() else {
            return space().into();
        };
        let f = &self.form;
        let long = f.summary.chars().count();
        let licenses = LICENSES.iter().map(|(id, means)| {
            column![
                press(
                    id,
                    Look::Pill(f.license == *id),
                    self.free(Message::Edit(Field::License, (*id).into()))
                ),
                small(*means)
            ]
            .spacing(5)
            .width(178)
            .into()
        });
        column![
            opening(
                "Edit details",
                "This is what people see when you share it. It does not change how the desktop looks."
            ),
            panel(
                column![
                    self.line("Name", "Quiet Forest", &f.name, Field::Name),
                    self.line("Summary", "One sentence about the desktop", &f.summary, Field::Summary),
                    (long > 120).then(|| {
                        text(format!("{long} characters. Lists show the first 120."))
                            .size(13)
                            .style(style::words(style::bad_ink))
                    }),
                    self.line("Words for searching", "minimal, dark, green", &f.tags, Field::Tags),
                ]
                .spacing(16)
            ),
            self.pictures(item),
            panel(
                column![
                    row![
                        self.line("Version", "1.0.0", &f.version, Field::Version),
                        self.line("Authors", "Names or handles, with commas between", &f.authors, Field::Authors),
                    ]
                    .spacing(GAP),
                    small("Raise the version each time you share a change. Author names are public."),
                    self.line("Web page", "https://", &f.homepage, Field::Homepage),
                    self.line("Source files", "https://", &f.repository, Field::Repository),
                ]
                .spacing(16)
            ),
            panel(
                column![
                    self.line("Licence", "None, so others may not reuse it", &f.license, Field::License),
                    row(licenses).spacing(8).wrap().vertical_spacing(12),
                    small("Choose one only for work that is yours. If parts are from someone else, keep their licence."),
                ]
                .spacing(14)
            ),
            list("Needed before it can be listed publicly", &item.missing),
            self.answers("Save", Look::Main, true),
        ]
        .spacing(20)
        .into()
    }

    pub fn pictures<'a>(&'a self, item: &'a Item) -> View<'a> {
        let each = self.form.alts.iter().enumerate().map(|(n, (file, alt))| {
            let key = (item.env.id().to_owned(), file.clone());
            let shown: View<'_> = match self.pictures.get(&key) {
                Some(Picture::Broken) => container(small("Cannot be shown")).width(190).into(),
                _ => container(self.shot(&key, true, Desk::new(item), 119.0, ROUND, 1.0))
                    .width(190)
                    .into(),
            };
            let remove = act(
                Icon::Trash,
                "Remove",
                Look::Bare,
                self.free(Message::RemovePicture(file.clone())),
            );
            let words = self.line(
                "What it shows, for people who cannot see it",
                "",
                alt,
                Field::Picture(n),
            );
            panel(row![shown, column![words, remove].spacing(8)].spacing(16))
        });
        let running = self.in_use(item.env.id()).is_some();
        let hint = if running {
            "You have 5 seconds to show a workspace you like. Hide anything private first. The picture is of the whole screen."
        } else {
            "To take one here, log in to this environment first, and open Donburi in it."
        };
        column![
            heading("Pictures"),
            column(each).spacing(8),
            row![
                press(
                    "Take a picture",
                    Look::Plain,
                    self.free(Message::Photograph).filter(|_| running)
                ),
                press(
                    "Add a picture",
                    Look::Plain,
                    self.free(Message::Browse(Browse::Picture))
                ),
            ]
            .spacing(8),
            small(hint),
        ]
        .spacing(8)
        .into()
    }

    pub fn update_from(&self) -> View<'_> {
        let ready = !self.field.trim().is_empty();
        let undo = self.item().filter(|i| update::can_undo(&i.env)).map(|_| {
            column![
                heading("Go back"),
                small("The version before the last update is kept, with your changes from then."),
                act(
                    Icon::Undo,
                    "Return to it",
                    Look::Plain,
                    self.free(Message::UndoUpdate)
                ),
            ]
            .spacing(6)
        });
        column![
            opening(
                "Update",
                "Get a newer version from where it came from. Your own changes are kept."
            ),
            self.input("A rice in the pantry, a .rice file, a folder or a git address"),
            row![
                tile(
                    Icon::File,
                    "Choose a file",
                    "A package that ends in .rice",
                    self.free(Message::Browse(Browse::Rice))
                ),
                tile(
                    Icon::Folder,
                    "Choose a folder",
                    "A newer copy on this computer",
                    self.free(Message::Browse(Browse::Folder))
                ),
            ]
            .spacing(16),
            small("You see what would change first."),
            self.answers("Look for changes", Look::Main, ready),
            undo,
        ]
        .spacing(16)
        .into()
    }

    pub fn changes<'a>(&'a self, u: &'a Update) -> View<'a> {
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
                    .size(24)
                    .style(style::toggle)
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
            self.answers("Update", Look::Main, true),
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

    pub fn export(&self) -> View<'_> {
        let Some(draft) = &self.draft else {
            let waits = self.busy.map(|doing| {
                column![
                    row![
                        spinner(18.0, self.clock(), style::accent_ink),
                        body(format!("{doing}…"))
                    ]
                    .spacing(10)
                    .align_y(Center),
                    self.blank(Fill, 44.0, ROUND),
                    panel(self.blank_lines(&[300.0, 380.0, 340.0, 260.0])),
                ]
                .spacing(20)
            });
            return column![
                title("Export"),
                waits,
                press("Cancel", Look::Bare, self.free(Message::Back)),
            ]
            .spacing(20)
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
                notice(true, column![list("Looks private", &findings),
                        small("Change these in the environment's files, or say below that they may be shared."),
                    ]
                    .spacing(8)),
                toggler(self.private_is_fine)
                    .label("I have looked at these, and they are fine to share")
                    .text_size(15)
                    .style(style::toggle)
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
                .style(style::toggle)
                .on_toggle_maybe(self.busy.is_none().then_some(Message::KeepChoices))
        });
        column![
            opening(
                "Export",
                "Anyone you give the file to can read all of this."
            ),
            private,
            choices,
            row![
                container(self.input("File to write")).width(Fill),
                act(
                    Icon::Folder,
                    "Choose",
                    Look::Plain,
                    self.free(Message::Browse(Browse::Save))
                )
            ]
            .spacing(8),
            unlicensed,
            self.answers("Write the file", Look::Main, self.may_write()),
            list("Not text, so look at these yourself", &draft.search.unread),
            list("Left out", &draft.left_out),
            list("Hidden details removed from", &draft.cleaned),
            list("It will contain", &files),
        ]
        .spacing(20)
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
mod tests {
    #[test]
    fn sizes_are_readable() {
        assert_eq!(super::size(999), "999 bytes");
        assert_eq!(super::size(2_300_000), "2.3 MB");
    }
}
