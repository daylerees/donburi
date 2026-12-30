//! What the window shows, and what happens when something is pressed.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use donburi_core::{
    details::{self, Details},
    export::Draft,
    manifest::ColorScheme,
    pantry::{FRESH, Query},
    store::{Env, Error, Paths},
    switch::{Change, Desktop, Status},
    update::Update,
};
use iced::{
    Subscription, Task, Theme, clipboard, event, keyboard, system,
    theme::Mode,
    widget::{image::Handle, operation, scrollable},
    window,
};

use crate::{
    jobs::{Card, Done, Found, Item, Job, Programs, Secret, Shelf, by_hand, cover},
    style,
};

/// The part of the window that scrolls, and the text field in it.
pub const PAGE: &str = "page";
pub const FIELD: &str = "field";

/// Cards on the pantry page. More are found by searching.
pub const CARDS: usize = 60;

/// What fills the main part of the window.
pub enum Page {
    /// The chosen environment, or a welcome if there are none.
    Home,
    Pantry,
    Import,
    Review(Arc<Found>),
    Create,
    Export,
    Details,
    Update,
    Changes(Arc<Update>),
    Use(Desktop, Vec<Change>),
    Remove,
    /// Asks for the password, where the desktop has no window for that. Also gives the commands
    /// that do the same in a terminal.
    Password(Vec<String>),
}

/// What the password is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    AddLogin,
    TakeOffLogin,
    Remove,
}

/// The details page as typed, saved only when asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Form {
    pub name: String,
    pub version: String,
    pub summary: String,
    pub authors: String,
    pub license: String,
    pub tags: String,
    pub homepage: String,
    pub repository: String,
    /// Pictures by file, with their descriptions.
    pub alts: Vec<(String, String)>,
}

impl Form {
    fn of(env: &Env) -> Self {
        let d = Details::of(env);
        let pictures = env.manifest.package.previews.iter();
        Form {
            name: d.name,
            version: d.version,
            summary: d.summary,
            authors: d.authors.join(", "),
            license: d.license,
            tags: d.tags.join(", "),
            homepage: d.homepage,
            repository: d.repository,
            alts: pictures.map(|p| (p.file.clone(), p.alt.clone())).collect(),
        }
    }

    fn details(&self) -> Details {
        Details {
            name: self.name.clone(),
            version: self.version.clone(),
            summary: self.summary.clone(),
            authors: details::split(&self.authors),
            license: self.license.clone(),
            tags: details::split(&self.tags),
            homepage: self.homepage.clone(),
            repository: self.repository.clone(),
        }
    }

    fn set(&mut self, field: Field, text: String) {
        let place = match field {
            Field::Name => &mut self.name,
            Field::Version => &mut self.version,
            Field::Summary => &mut self.summary,
            Field::Authors => &mut self.authors,
            Field::License => &mut self.license,
            Field::Tags => &mut self.tags,
            Field::Homepage => &mut self.homepage,
            Field::Repository => &mut self.repository,
            Field::Picture(n) => match self.alts.get_mut(n) {
                Some((_, alt)) => alt,
                None => return,
            },
        };
        *place = text;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Version,
    Summary,
    Authors,
    License,
    Tags,
    Homepage,
    Repository,
    /// The description of a picture, by its place in the list.
    Picture(usize),
}

/// A result to tell the user about, until the next thing they do.
pub struct Notice {
    pub bad: bool,
    pub title: String,
    pub lines: Vec<String>,
}

pub struct App {
    pub paths: Paths,
    pub items: Vec<Item>,
    pub status: Option<Status>,
    pub chosen: Option<String>,
    pub page: Page,
    /// By environment and file. Without a handle if it cannot be shown.
    pub pictures: BTreeMap<(String, String), Option<Handle>>,
    pub form: Form,
    /// Files that both sides changed, and of which the new one is wanted.
    pub take: BTreeSet<String>,
    pub programs: Option<(String, Option<Arc<Programs>>)>,
    /// What is being done, while buttons that change something are off.
    pub busy: Option<&'static str>,
    pub notice: Option<Notice>,
    /// Import: address or path. Create: name. Export: file to write.
    pub field: String,
    /// Compositors to choose from, when the files have several.
    pub choices: Vec<String>,
    pub draft: Option<Arc<Draft>>,
    pub keep_choices: bool,
    pub private_is_fine: bool,
    pub copied: Option<String>,
    pub shelf: Option<Arc<Shelf>>,
    pub query: Query,
    /// The package that is looked at came from the pantry page, so going back leads there.
    from_pantry: bool,
    /// Typed, and forgotten as soon as it was used or the page is left.
    pub password: String,
    pub pending: Option<Pending>,
    dark: bool,
}

#[derive(Clone)]
pub enum Message {
    Choose(String),
    Go(Go),
    Back,
    /// The Escape key, which must not throw away what was typed.
    Escape,
    Edit(Field, String),
    Photograph,
    Take(String, bool),
    UndoUpdate,
    RemovePicture(String),
    Field(String),
    /// What to search for in the pantry.
    Words(String),
    OnlyCompositor(Option<String>),
    OnlyScheme(Option<ColorScheme>),
    /// Fetch the pantries again, however new the list is.
    LookAgain,
    Password(String),
    /// Fetch a rice from the pantry, by its address.
    Look(String),
    /// Goes ahead with the page: fetch, import, make, write, switch or remove.
    Submit,
    Compositor(String),
    Toggle(String, bool),
    KeepChoices(bool),
    Isolate(bool),
    PrivateIsFine(bool),
    Recover,
    Dismiss,
    Copy(String),
    Open(PathBuf),
    Browse(Browse),
    Browsed(Option<PathBuf>),
    Focused,
    Mode(Mode),
    Done(Box<Result<Done, Error>>, Kind),
}

/// Which page to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Pantry,
    Import,
    Create,
    Export,
    Details,
    Update,
    Use,
    Off,
    Login,
    /// Take it off the login screen.
    Logoff,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Browse {
    Folder,
    Rice,
    Save,
    Picture,
}

/// Whether the user is waiting for a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Asked,
    Quiet,
}

/// Something to do outside the window's own state.
pub enum Effect {
    Run(Box<Job>, Kind),
    Browse(Browse),
    Copy(String),
}

impl App {
    pub fn new(paths: Paths) -> Self {
        App {
            paths,
            items: Vec::new(),
            status: None,
            chosen: None,
            page: Page::Home,
            pictures: BTreeMap::new(),
            form: Form::default(),
            take: BTreeSet::new(),
            programs: None,
            busy: None,
            notice: None,
            field: String::new(),
            choices: Vec::new(),
            draft: None,
            keep_choices: false,
            private_is_fine: false,
            copied: None,
            shelf: None,
            query: Query::default(),
            from_pantry: false,
            password: String::new(),
            pending: None,
            dark: false,
        }
    }

    pub fn start(paths: Paths) -> (Self, Task<Message>) {
        let app = App::new(paths);
        let load = app.perform(Effect::Run(Box::new(Job::Load), Kind::Quiet));
        let news = app.perform(Effect::Run(Box::new(Job::LookForNews), Kind::Quiet));
        (
            app,
            Task::batch([load, news, system::theme().map(Message::Mode)]),
        )
    }

    pub fn theme(&self) -> Theme {
        style::theme(self.dark)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            system::theme_changes().map(Message::Mode),
            event::listen_with(|event, _, _| match event {
                iced::Event::Window(window::Event::Focused) => Some(Message::Focused),
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::Escape),
                _ => None,
            }),
        ])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let asked = matches!(message, Message::Go(_));
        let before = (std::mem::discriminant(&self.page), self.chosen.clone());
        let effects = self.step(message);
        let tasks = Task::batch(effects.into_iter().map(|e| self.perform(e)));
        if !asked && before == (std::mem::discriminant(&self.page), self.chosen.clone()) {
            return tasks;
        }
        // A new page is read from its top, and is ready to type in.
        let top = operation::snap_to(PAGE, scrollable::RelativeOffset::START);
        let focus = match self.page {
            Page::Pantry | Page::Import | Page::Create | Page::Update | Page::Password(_) => {
                operation::focus(FIELD)
            }
            _ => Task::none(),
        };
        Task::batch([tasks, top.chain(focus)])
    }

    fn perform(&self, effect: Effect) -> Task<Message> {
        match effect {
            Effect::Run(job, kind) => {
                let paths = self.paths.clone();
                Task::perform(async move { job.run(&paths) }, move |r| {
                    Message::Done(Box::new(r), kind)
                })
            }
            Effect::Copy(text) => clipboard::write(text),
            Effect::Browse(what) => {
                let dialog = rfd::AsyncFileDialog::new();
                let name = self.field.rsplit('/').next().unwrap_or_default().to_owned();
                Task::perform(
                    async move {
                        match what {
                            Browse::Folder => dialog.pick_folder().await,
                            Browse::Rice => {
                                dialog
                                    .add_filter("Donburi package", &["rice"])
                                    .pick_file()
                                    .await
                            }
                            Browse::Picture => {
                                dialog
                                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
                                    .pick_file()
                                    .await
                            }
                            Browse::Save => dialog.set_file_name(name).save_file().await,
                        }
                        .map(|f| f.path().to_owned())
                    },
                    Message::Browsed,
                )
            }
        }
    }

    pub fn item(&self) -> Option<&Item> {
        let id = self.chosen.as_ref()?;
        self.items.iter().find(|i| i.env.id() == id)
    }

    fn env(&self) -> Option<Env> {
        self.item().map(|i| i.env.clone())
    }

    /// Whether an environment is in use, and whether that is a session.
    pub fn in_use(&self, id: &str) -> Option<bool> {
        match &self.status.as_ref()?.current {
            Desktop::Environment(e) if e == id => Some(false),
            Desktop::Session(e) if e == id => Some(true),
            _ => None,
        }
    }

    pub fn in_session(&self) -> bool {
        matches!(&self.status, Some(s) if matches!(s.current, Desktop::Session(_)))
    }

    /// Starts something the user waits for. Only one at a time.
    fn ask(&mut self, doing: &'static str, job: Job) -> Vec<Effect> {
        if self.busy.is_some() {
            return Vec::new();
        }
        self.busy = Some(doing);
        self.notice = None;
        vec![Effect::Run(Box::new(job), Kind::Asked)]
    }

    fn home(&mut self) {
        self.page = Page::Home;
        self.field.clear();
        self.choices.clear();
        self.draft = None;
        self.keep_choices = false;
        self.private_is_fine = false;
        self.from_pantry = false;
        self.password.clear();
        self.pending = None;
    }

    /// Goes back one page, which is the start unless a rice from the pantry was looked at.
    fn back(&mut self) {
        let to_pantry = self.from_pantry && matches!(self.page, Page::Review(_));
        self.home();
        self.notice = None;
        if to_pantry {
            self.page = Page::Pantry;
        }
    }

    /// The rices that match, best first.
    pub fn cards(&self) -> Vec<&Card> {
        let Some(shelf) = &self.shelf else {
            return Vec::new();
        };
        let found = self.query.pick(shelf.cards.iter().map(|c| &c.found));
        let by: BTreeMap<_, _> = shelf.cards.iter().map(|c| (c.found.address(), c)).collect();
        found
            .iter()
            .filter_map(|f| by.get(&f.address()).copied())
            .collect()
    }

    /// Gets the pictures of the cards that are shown and have none yet.
    fn covers(&mut self) -> Vec<Effect> {
        let new: Vec<_> = self
            .cards()
            .into_iter()
            .take(CARDS)
            .filter(|c| !self.pictures.contains_key(&cover(&c.found)))
            .map(|c| c.found.clone())
            .collect();
        if new.is_empty() {
            return Vec::new();
        }
        // So that they are not asked for twice.
        self.pictures.extend(new.iter().map(|f| (cover(f), None)));
        vec![Effect::Run(Box::new(Job::Covers(new)), Kind::Quiet)]
    }

    fn tell(&mut self, title: impl Into<String>, lines: Vec<String>) {
        self.notice = Some(Notice {
            bad: false,
            title: title.into(),
            lines,
        });
    }

    /// Picks an environment, and looks up what is shown about it.
    fn choose(&mut self, id: Option<String>) -> Vec<Effect> {
        self.chosen = id;
        let Some(env) = self.env() else {
            return Vec::new();
        };
        let mut out = vec![Effect::Run(
            Box::new(Job::Programs(env.clone())),
            Kind::Quiet,
        )];
        // The first is shown with the environment, and the others where they are edited.
        let all = if matches!(self.page, Page::Details) {
            usize::MAX
        } else {
            1
        };
        for p in env.manifest.package.previews.iter().take(all) {
            let key = (env.id().to_owned(), p.file.clone());
            if !self.pictures.contains_key(&key) {
                let job = Job::Picture(env.clone(), key.1);
                out.push(Effect::Run(Box::new(job), Kind::Quiet));
            }
        }
        out
    }

    /// Whether the details page has changes that were not saved. Says so if it does.
    fn unsaved(&mut self) -> bool {
        let changed = matches!(self.page, Page::Details)
            && self.env().is_some_and(|env| Form::of(&env) != self.form);
        if changed {
            self.notice = Some(Notice {
                bad: true,
                title: "Your changes are not saved".into(),
                lines: vec!["Press Save, or Cancel to drop them.".into()],
            });
        }
        changed
    }

    fn fetch(&mut self, compositor: Option<String>) -> Vec<Effect> {
        let text = self.field.trim().to_owned();
        if text.is_empty() {
            return Vec::new();
        }
        match self.page {
            Page::Create => self.ask(
                "Copying your files",
                Job::Create {
                    name: text,
                    compositor,
                },
            ),
            _ => self.ask(
                "Getting the files",
                Job::Fetch {
                    from: self.full(&text),
                    compositor,
                },
            ),
        }
    }

    /// `~/x` typed by the user, as a full path.
    fn full(&self, text: &str) -> String {
        match text.strip_prefix("~/") {
            Some(rest) => self.paths.home.join(rest).display().to_string(),
            None => text.to_owned(),
        }
    }

    /// Changes the state, and returns what else must happen.
    pub fn step(&mut self, message: Message) -> Vec<Effect> {
        match message {
            Message::Choose(id) => {
                if self.busy.is_some() || self.unsaved() {
                    return Vec::new();
                }
                self.home();
                self.notice = None;
                self.copied = None;
                return self.choose(Some(id));
            }
            Message::Go(to) => return self.go(to),
            Message::Back => {
                if self.busy.is_none() {
                    self.back();
                }
            }
            Message::Escape => {
                if self.busy.is_none() && !self.unsaved() {
                    self.back();
                }
            }
            Message::Edit(field, text) => self.form.set(field, text),
            Message::Photograph => {
                if let Some(env) = self.env() {
                    return self.ask("Taking the picture in 5 seconds", Job::Photograph(env));
                }
            }
            Message::Take(file, on) => {
                if on {
                    self.take.insert(file);
                } else {
                    self.take.remove(&file);
                }
            }
            Message::UndoUpdate => {
                if let Some(env) = self.env() {
                    return self.ask("Going back", Job::UndoUpdate(env));
                }
            }
            Message::RemovePicture(file) => {
                if let Some(env) = self.env() {
                    // Another may get the same name later.
                    self.pictures.remove(&(env.id().to_owned(), file.clone()));
                    return self.ask("Removing the picture", Job::RemovePicture(env, file));
                }
            }
            Message::Field(text) => {
                self.field = text;
                self.choices.clear();
            }
            Message::Words(words) => {
                self.query.words = words;
                return self.covers();
            }
            Message::OnlyCompositor(id) => {
                self.query.compositor = id;
                return self.covers();
            }
            Message::OnlyScheme(scheme) => {
                self.query.scheme = scheme;
                return self.covers();
            }
            Message::Password(text) => self.password = text,
            Message::LookAgain => {
                let fetch = Some(Duration::ZERO);
                return self.ask("Looking in the pantry", Job::Shelf { fetch });
            }
            Message::Look(from) => {
                self.from_pantry = true;
                let job = Job::Fetch {
                    from,
                    compositor: None,
                };
                return self.ask("Getting the files", job);
            }
            Message::Submit => return self.submit(),
            Message::Compositor(id) => return self.fetch(Some(id)),
            Message::Toggle(part, on) => {
                if let Some(env) = self.env() {
                    return self.ask("Saving", Job::Toggle { env, part, on });
                }
            }
            Message::KeepChoices(on) => {
                if let (Some(env), None) = (self.env(), self.busy) {
                    self.keep_choices = on;
                    self.private_is_fine = false;
                    self.draft = None;
                    return self.ask(
                        "Preparing the package",
                        Job::Draft {
                            env,
                            keep_choices: on,
                        },
                    );
                }
            }
            Message::Isolate(on) => {
                if let Some(env) = self.env() {
                    return self.ask("Saving", Job::Isolate { env, on });
                }
            }
            Message::PrivateIsFine(on) => self.private_is_fine = on,
            Message::Recover => return self.ask("Putting things right", Job::Recover),
            Message::Dismiss => self.notice = None,
            Message::Copy(text) => {
                self.copied = Some(text.clone());
                return vec![Effect::Copy(text)];
            }
            Message::Open(path) => {
                return vec![Effect::Run(Box::new(Job::Open(path)), Kind::Quiet)];
            }
            Message::Browse(what) => return vec![Effect::Browse(what)],
            Message::Browsed(path) => {
                if let (Page::Details, Some(path), Some(env)) = (&self.page, &path, self.env()) {
                    let job = Job::AddPicture(env, path.clone());
                    return self.ask("Adding the picture", job);
                }
                if let Some(path) = path {
                    self.field = path.display().to_string();
                    self.choices.clear();
                }
            }
            // The command line may have changed something meanwhile.
            Message::Focused => {
                if self.busy.is_none() {
                    return vec![Effect::Run(Box::new(Job::Load), Kind::Quiet)];
                }
            }
            Message::Mode(mode) => self.dark = mode == Mode::Dark,
            Message::Done(result, kind) => {
                if kind == Kind::Asked {
                    self.busy = None;
                }
                return match *result {
                    Ok(done) => self.done(done),
                    Err(e) => {
                        self.failed(&e);
                        Vec::new()
                    }
                };
            }
        }
        Vec::new()
    }

    fn go(&mut self, to: Go) -> Vec<Effect> {
        if self.busy.is_some() || self.unsaved() {
            return Vec::new();
        }
        self.home();
        self.notice = None;
        self.copied = None;
        match (to, self.env()) {
            (Go::Pantry, _) => {
                self.page = Page::Pantry;
                // What is known already is shown while the newest is fetched.
                let mut out = Vec::new();
                if self.shelf.is_none() {
                    let job = Job::Shelf { fetch: None };
                    out.push(Effect::Run(Box::new(job), Kind::Quiet));
                }
                out.extend(self.ask("Looking in the pantry", Job::Shelf { fetch: Some(FRESH) }));
                return out;
            }
            (Go::Import, _) => self.page = Page::Import,
            (Go::Create, _) => self.page = Page::Create,
            (Go::Off, _) => return self.ask("Looking", Job::Plan(Desktop::Original)),
            (Go::Use, Some(env)) => {
                return self.ask(
                    "Looking",
                    Job::Plan(Desktop::Environment(env.id().to_owned())),
                );
            }
            (Go::Login, Some(_)) => return self.privileged(Pending::AddLogin, None),
            (Go::Logoff, Some(_)) => return self.privileged(Pending::TakeOffLogin, None),
            (Go::Details, Some(env)) => {
                self.form = Form::of(&env);
                self.page = Page::Details;
                return self.choose(Some(env.id().to_owned()));
            }
            (Go::Update, Some(env)) => {
                self.field = env.origin.unwrap_or_default();
                self.page = Page::Update;
            }
            (Go::Remove, Some(_)) => self.page = Page::Remove,
            (Go::Export, Some(env)) => {
                self.page = Page::Export;
                let p = &env.manifest.package;
                let name = format!("{}-{}.rice", p.id.replace('/', "-"), p.version);
                self.field = self.paths.home.join(name).display().to_string();
                return self.ask(
                    "Preparing the package",
                    Job::Draft {
                        env,
                        keep_choices: false,
                    },
                );
            }
            (_, None) => {}
        }
        Vec::new()
    }

    fn submit(&mut self) -> Vec<Effect> {
        match &self.page {
            Page::Import | Page::Create => self.fetch(None),
            Page::Pantry => {
                let address = self.full(self.field.trim());
                if address.is_empty() {
                    return Vec::new();
                }
                self.ask("Looking in the pantry", Job::AddPantry(address))
            }
            Page::Review(found) => {
                let job = Job::Import(found.clone());
                self.ask("Importing", job)
            }
            Page::Export if self.may_write() => {
                let Some(draft) = self.draft.clone() else {
                    return Vec::new();
                };
                let to = self.full(self.field.trim()).into();
                self.ask("Writing the file", Job::Write { draft, to })
            }
            Page::Use(to, _) => {
                let job = Job::Switch(to.clone());
                self.ask("Switching", job)
            }
            Page::Details => match self.env() {
                Some(env) => {
                    let job = Job::Details {
                        env,
                        to: self.form.details(),
                        alts: self.form.alts.clone(),
                    };
                    self.ask("Saving", job)
                }
                None => Vec::new(),
            },
            Page::Update => {
                let from = self.full(self.field.trim());
                match self.env() {
                    Some(env) if !from.is_empty() => {
                        self.ask("Getting the new version", Job::Prepare { env, from })
                    }
                    _ => Vec::new(),
                }
            }
            Page::Changes(update) => {
                let job = Job::Update {
                    update: update.clone(),
                    take: self.take.clone(),
                };
                self.ask("Updating", job)
            }
            Page::Remove => self.privileged(Pending::Remove, None),
            Page::Password(_) => match self.pending {
                Some(what) if !self.password.is_empty() => {
                    let password = Secret(std::mem::take(&mut self.password));
                    self.privileged(what, Some(password))
                }
                _ => Vec::new(),
            },
            Page::Home | Page::Export => Vec::new(),
        }
    }

    /// Something that changes the login screen. Without a password, the desktop asks for it.
    fn privileged(&mut self, what: Pending, password: Option<Secret>) -> Vec<Effect> {
        let Some(env) = self.env() else {
            return Vec::new();
        };
        self.pending = Some(what);
        match what {
            Pending::Remove => self.ask("Removing", Job::Remove(env, password)),
            Pending::AddLogin | Pending::TakeOffLogin => {
                let on = what == Pending::AddLogin;
                self.ask(
                    "Changing the login screen",
                    Job::Login { env, on, password },
                )
            }
        }
    }

    /// Whether the export may be written: anything that looks private needs a yes first.
    pub fn may_write(&self) -> bool {
        !self.field.trim().is_empty()
            && self
                .draft
                .as_ref()
                .is_some_and(|d| d.search.findings.is_empty() || self.private_is_fine)
    }

    /// Follows pictures that were added or removed, without touching what was typed.
    fn match_pictures(&mut self) {
        if let (Page::Details, Some(env)) = (&self.page, self.env()) {
            let old = std::mem::take(&mut self.form.alts);
            self.form.alts = Form::of(&env)
                .alts
                .into_iter()
                .map(|new| old.iter().find(|o| o.0 == new.0).cloned().unwrap_or(new))
                .collect();
        }
    }

    fn failed(&mut self, error: &Error) {
        self.choices.clone_from(&error.choices);
        if !self.choices.is_empty() {
            return;
        }
        if let (true, Some(what), Some(env)) = (error.password, self.pending, self.env()) {
            // The first time this only means that the desktop has no window for it.
            if !matches!(self.page, Page::Password(_)) {
                let commands = by_hand(&self.paths, &env, what == Pending::AddLogin);
                self.page = Page::Password(commands);
                return;
            }
        }
        let text = error.to_string();
        let mut lines = text.lines().map(str::to_owned);
        let first = lines.next().unwrap_or_default();
        let mut letters = first.chars();
        let title = letters
            .next()
            .map(|c| c.to_uppercase().chain(letters).collect())
            .unwrap_or_default();
        self.notice = Some(Notice {
            bad: true,
            title,
            lines: lines.collect(),
        });
    }

    fn done(&mut self, done: Done) -> Vec<Effect> {
        let reload = || vec![Effect::Run(Box::new(Job::Load), Kind::Quiet)];
        match done {
            Done::Loaded(items, status) => {
                self.items = items;
                let current = match &status.current {
                    Desktop::Environment(id) | Desktop::Session(id) => Some(id.clone()),
                    Desktop::Original => None,
                };
                self.status = Some(status);
                let known = |id: &String| self.items.iter().any(|i| i.env.id() == id);
                let id = self
                    .chosen
                    .clone()
                    .filter(known)
                    .or(current.filter(known))
                    .or(self.items.first().map(|i| i.env.id().to_owned()));
                self.chosen = id.clone();
                self.match_pictures();
                self.choose(id)
            }
            Done::Looked => reload(),
            Done::Shelf(shelf) => {
                if !shelf.problems.is_empty() {
                    self.notice = Some(Notice {
                        bad: true,
                        title: "This list may be out of date".into(),
                        lines: shelf.problems.clone(),
                    });
                }
                self.field.clear();
                self.shelf = Some(shelf);
                let mut out = self.covers();
                // There may be news about what the user has.
                out.extend(reload());
                out
            }
            Done::Covers(all) => {
                self.pictures.extend(all);
                Vec::new()
            }
            Done::Picture(id, file, handle) => {
                self.pictures.insert((id, file), handle);
                Vec::new()
            }
            Done::Programs(id, programs) => {
                self.programs = Some((id, programs));
                Vec::new()
            }
            Done::Fetched(found) => {
                self.choices.clear();
                self.page = Page::Review(found);
                Vec::new()
            }
            Done::Added { id, notes } => {
                self.home();
                self.chosen = Some(id);
                self.tell("Added. Nothing on your desktop has changed yet", notes);
                reload()
            }
            Done::Drafted(draft) => {
                self.draft = Some(draft);
                Vec::new()
            }
            Done::Wrote(path) => {
                self.home();
                self.tell(format!("Wrote {}", path.display()), Vec::new());
                Vec::new()
            }
            Done::Planned(to, changes) => {
                self.page = Page::Use(to, changes);
                Vec::new()
            }
            Done::Switched(to) => {
                self.home();
                self.tell(
                    match to {
                        Desktop::Original => "Your own files are back",
                        _ => "Your programs now use this environment's files",
                    },
                    vec!["Restart the programs that are running, or log out and in.".into()],
                );
                reload()
            }
            Done::Toggled => {
                if self.in_session() {
                    self.tell("Saved. This counts from the next session", Vec::new());
                }
                reload()
            }
            Done::Isolated | Done::Pictured => reload(),
            Done::Prepared(update) if update.same => {
                self.home();
                self.tell("There is nothing newer", Vec::new());
                Vec::new()
            }
            Done::Prepared(update) => {
                self.take.clear();
                self.page = Page::Changes(update);
                Vec::new()
            }
            Done::Updated => {
                self.home();
                self.pictures.clear();
                self.tell("Updated", vec!["Restart the programs that are running to see it. You can go back under Update.".into()]);
                reload()
            }
            Done::WentBack => {
                self.home();
                self.pictures.clear();
                self.tell(
                    "Went back to the other version",
                    vec!["Do the same again to return to the one you came from.".into()],
                );
                reload()
            }
            Done::Detailed => {
                self.home();
                self.tell("Saved", Vec::new());
                reload()
            }
            Done::Removed => {
                self.home();
                self.pictures.clear();
                self.chosen = None;
                self.tell("Removed", Vec::new());
                reload()
            }
            Done::Login(name, on, notes) => {
                self.home();
                if on {
                    let how = "Log out, and choose it from the list of sessions. Your current desktop stays as it is.";
                    let lines = std::iter::once(how.to_owned()).chain(notes).collect();
                    self.tell(format!("{name} is on the login screen"), lines);
                } else {
                    self.tell(format!("{name} is no longer on the login screen"), notes);
                }
                reload()
            }
            Done::Recovered => {
                self.tell("Everything is as it was before", Vec::new());
                reload()
            }
            Done::Opened => Vec::new(),
        }
    }
}
