//! Questions that are asked on top of an environment's page.

use donburi_core::{
    login,
    switch::{Change, Desktop},
};
use iced::widget::column;

use super::parts::{View, body, field, list, small, title};
use crate::{
    app::{App, FIELD, Message, Pending},
    style::Look,
};

impl App {
    pub fn confirm_use<'a>(&'a self, to: &'a Desktop, changes: &'a [Change]) -> View<'a> {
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
                Look::Main,
                true
            ),
            list("Set aside, and returned when you go back", &kept),
            list("Added or changed", &new),
            list("Returned to how it was", &back),
        ]
        .spacing(18)
        .into()
    }

    pub fn password<'a>(&'a self, commands: &'a [String]) -> View<'a> {
        let input = field("Password", &self.password)
            .id(FIELD)
            .secure(true)
            .on_input_maybe(self.busy.is_none().then_some(Message::Password))
            .on_submit_maybe(self.free(Message::Submit));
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
            self.answers("Continue", Look::Main, !self.password.is_empty()),
            (!commands.is_empty())
                .then(|| self.commands("Or do that part yourself in a terminal", commands)),
        ]
        .spacing(16)
        .into()
    }

    pub fn confirm_remove(&self) -> View<'_> {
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
            self.answers("Remove", Look::Danger, true),
        ]
        .spacing(16)
        .into()
    }
}
