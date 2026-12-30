//! What the window shows, and what happens when something is pressed.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use donburi_core::{
    details::{self, Details},
    export::Draft,
    manifest::ColorScheme,
    pantry::{FRESH, Query},
    starter::Plan,
    store::{Env, Error, Paths},
    switch::{Change, Desktop, Status},
    update::Update,
};
use iced::futures::{TryFutureExt, channel::oneshot};
use iced::{
    Color, Subscription, Task, Theme, clipboard, event, keyboard, system,
    theme::{Mode, Palette},
    widget::{image::Handle, operation, scrollable},
    window,
};
use iced_runtime::image::{self, Allocation};

use crate::{
    art,
    jobs::{
        Card, Done, Found, Item, Job, Programs, Secret, Shelf, THUMB, by_hand, cover, wallpaper,
    },
    style,
};

/// The part of the window that scrolls, and the text field in it.
pub const PAGE: &str = "page";
pub const FIELD: &str = "field";

/// Cards that are added to the pantry page each time its end comes near.
pub const CARDS: usize = 24;

/// How long things take to appear.
const FADE: Duration = Duration::from_millis(220);
/// How long the window's colours, and the picture at the top, take to change into others.
const CHANGE: Duration = Duration::from_millis(550);
/// How long one page takes to turn into another.
const CROSS: Duration = Duration::from_millis(280);
/// The most of that which passes from one drawing to the next. The first drawing of a page can take
/// long, and that must not make it jump.
const BEAT: Duration = Duration::from_millis(24);
/// How long a new page waits for the picture of the one before.
const PICTURE: Duration = Duration::from_millis(150);
/// Cards appear one after another, up to this many.
const STEP: Duration = Duration::from_millis(45);
const LAST: u32 = 11;
/// How long something may take before the window says that it is going on.
const PATIENCE: Duration = Duration::from_millis(250);
/// How long a message without details stays.
const STAY: Duration = Duration::from_secs(5);

/// What fills the main part of the window.
pub enum Page {
    /// The chosen environment, or a welcome if there are none.
    Home,
    Pantry,
    Import,
    /// A rice from the pantry, while its files are fetched. What the list says is shown already.
    Peek(Box<Peek>),
    Review(Arc<Found>),
    Create,
    /// A new rice, from choices or from an environment.
    New,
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

pub struct Peek {
    pub card: Card,
    /// Answers for another number come from a rice that was left.
    pub number: usize,
    pub failed: bool,
}

/// The card under the mouse, the one that was, and since when.
#[derive(Default)]
pub struct Hover {
    now: Option<String>,
    before: Option<String>,
    since: Option<Instant>,
}

impl Page {
    /// Whether it is asked on top of the environment's page.
    pub fn is_dialog(&self) -> bool {
        matches!(self, Page::Use(..) | Page::Remove | Page::Password(_))
    }
}

/// What a new rice is made from. It is kept while the user looks at something else.
#[derive(Default)]
pub struct Begin {
    pub plan: Plan,
    /// Whether the user chose something, which finding out what is installed must not undo.
    touched: bool,
    /// Nothing until that is known.
    pub installed: Option<BTreeSet<&'static str>>,
    /// From an environment instead, and which one.
    pub copying: bool,
    pub from: Option<String>,
}

/// What is shown about the chosen environment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Parts,
    Programs,
    Files,
}

/// A picture, which is only read once it is about to be seen.
#[derive(Debug, Clone)]
pub enum Picture {
    Loading,
    /// It cannot be shown.
    Broken,
    /// Since when it is there, so that it can fade in, and what keeps it on the graphics card.
    Ready(Handle, Instant, #[allow(dead_code)] Option<Allocation>),
}

/// A picture that came into view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Want {
    /// The small one of an environment, by its id.
    Thumb(String),
    /// Of a rice in the pantry, by its address.
    Cover(String),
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
    since: Instant,
}

impl Notice {
    fn new(bad: bool, title: impl Into<String>, lines: Vec<String>) -> Self {
        Notice {
            bad,
            title: title.into(),
            lines,
            since: Instant::now(),
        }
    }

    /// Only what is read at a glance goes away by itself.
    fn passes(&self) -> bool {
        !self.bad && self.lines.is_empty()
    }
}

/// The window as it was, which the next page is seen through.
#[derive(Clone)]
pub struct Before {
    handle: Handle,
    /// Keeps it on the graphics card, so that it is there from the first moment.
    _kept: Option<Allocation>,
}

impl Before {
    pub fn new(handle: Handle, kept: Option<Allocation>) -> Self {
        Before {
            handle,
            _kept: kept,
        }
    }
}

pub struct App {
    pub paths: Paths,
    pub items: Vec<Item>,
    pub status: Option<Status>,
    pub chosen: Option<String>,
    pub page: Page,
    /// By environment and file. Those that nobody looked at yet are not here.
    pub pictures: BTreeMap<(String, String), Picture>,
    /// Raised when pictures are forgotten, so that those in view are asked for again.
    pub round: usize,
    pub tab: Tab,
    /// Whether the picture is shown as large as the window.
    pub zoom: bool,
    /// How many cards the pantry page has so far.
    pub cards: usize,
    /// How many rices from the pantry were looked at.
    peeks: usize,
    /// When the files of the one that is looked at arrived.
    arrived: Option<Instant>,
    /// Which rice is picked out on the pantry page. It starts with another one each day.
    pub pick: usize,
    picked: Option<Instant>,
    /// When the cards of the pantry page began to appear.
    dealt: Option<Instant>,
    pub hover: Hover,
    /// The first look at the environments or their programs failed, so nothing is on its way.
    pub stalled: bool,
    pub form: Form,
    /// Files that both sides changed, and of which the new one is wanted.
    pub take: BTreeSet<String>,
    pub programs: Option<(String, Option<Arc<Programs>>)>,
    /// What is being done, while buttons that change something are off.
    pub busy: Option<&'static str>,
    busy_since: Option<Instant>,
    pub notice: Option<Notice>,
    /// Import: address or path. Create: name. Export: file to write.
    pub field: String,
    /// Compositors to choose from, when the files have several.
    pub choices: Vec<String>,
    pub begin: Begin,
    pub draft: Option<Arc<Draft>>,
    pub keep_choices: bool,
    pub private_is_fine: bool,
    pub copied: Option<String>,
    pub shelf: Option<Arc<Shelf>>,
    pub query: Query,
    /// The package that is looked at came from the pantry page, so going back leads there.
    pub from_pantry: bool,
    /// Typed, and forgotten as soon as it was used or the page is left.
    pub password: String,
    pub pending: Option<Pending>,
    /// A rice that was just made and goes on the login screen next, with things to know.
    fresh: Option<(String, Vec<String>)>,
    dark: bool,
    /// Whether the desktop said if it is dark. The first time, nothing has to fade.
    mode_known: bool,
    /// The desktop asks for no movement.
    still: bool,
    /// The time that is drawn. It only runs while something moves.
    now: Instant,
    born: Instant,
    /// When the page, and the dialog on it, were opened.
    turned: Option<Instant>,
    opened: Option<Instant>,
    /// What waits until there is a picture of the page that it may leave, in order.
    held: Option<Vec<Message>>,
    /// Counts those pictures, so that one that comes too late is not used.
    turns: usize,
    before: Option<(Before, Duration)>,
    /// The colour the window has, the one it had, and since when.
    tint: (Palette, Palette, Option<Instant>),
    /// The environment that was looked at before, while the next one's picture covers it.
    left: Option<String>,
    /// Where the pantry page was scrolled to.
    pantry_at: f32,
}

#[derive(Clone)]
pub enum Message {
    /// The next picture of something that moves.
    Frame(Instant),
    /// The picture of the window as it is, by its number, or that there is none.
    Before(usize, Option<Before>),
    Want(Want),
    Uploaded((String, String), Handle, Option<Allocation>),
    /// The end of the cards is near.
    MoreCards,
    Scrolled(f32),
    Tab(Tab),
    Zoom(bool),
    /// Pick out another rice.
    Another,
    /// The mouse came to a card, or left it.
    Hover(String, bool),
    /// Read the environments again, after that failed.
    Retry,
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
    /// The new rice with one choice changed.
    Plan(Box<Plan>),
    /// Whether the new rice starts from an environment.
    Copying(bool),
    CopyOf(String),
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
    New,
    /// The same, from the environment that is looked at.
    Remix,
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
    /// The files of a rice that is looked at, by its number.
    Peek(usize),
}

/// Something to do outside the window's own state.
pub enum Effect {
    Run(Box<Job>, Kind),
    Browse(Browse),
    Copy(String),
    /// Gets a picture ready to be drawn. Large ones take a moment.
    Upload((String, String), Handle),
}

/// The number of this day.
fn today() -> usize {
    let since = std::time::SystemTime::UNIX_EPOCH.elapsed();
    since.map_or(0, |s| usize::try_from(s.as_secs() / 86_400).unwrap_or(0))
}

/// Whether this can lead to another page.
fn may_turn(message: &Message) -> bool {
    matches!(
        message,
        Message::Go(_)
            | Message::Choose(_)
            | Message::Look(_)
            | Message::Back
            | Message::Escape
            | Message::Done(_, Kind::Asked)
    )
}

/// Takes a picture of the window. The answer comes in any case, and soon.
fn photograph(turn: usize) -> Task<Message> {
    let picture = window::oldest()
        .and_then(window::screenshot)
        .then(|shot| {
            let handle = Handle::from_rgba(shot.size.width, shot.size.height, shot.rgba);
            let of = handle.clone();
            image::allocate(handle).map(move |kept| Before::new(of.clone(), kept.ok()))
        })
        .collect()
        .map(move |all| Message::Before(turn, all.into_iter().next()));
    let (send, late) = oneshot::channel();
    std::thread::spawn(move || {
        std::thread::sleep(PICTURE);
        let _ = send.send(());
    });
    let late = Task::perform(late, move |_| Message::Before(turn, None));
    Task::batch([picture, late])
}

impl App {
    pub fn new(paths: Paths) -> Self {
        let now = Instant::now();
        let blue = style::palette(false, style::BLUE);
        App {
            paths,
            items: Vec::new(),
            status: None,
            chosen: None,
            page: Page::Home,
            pictures: BTreeMap::new(),
            round: 0,
            tab: Tab::default(),
            zoom: false,
            cards: CARDS,
            peeks: 0,
            arrived: None,
            pick: today(),
            picked: None,
            dealt: None,
            hover: Hover::default(),
            stalled: false,
            form: Form::default(),
            take: BTreeSet::new(),
            programs: None,
            busy: None,
            busy_since: None,
            notice: None,
            field: String::new(),
            choices: Vec::new(),
            begin: Begin::default(),
            draft: None,
            keep_choices: false,
            private_is_fine: false,
            copied: None,
            shelf: None,
            query: Query::default(),
            from_pantry: false,
            password: String::new(),
            pending: None,
            fresh: None,
            dark: false,
            mode_known: false,
            still: false,
            now,
            born: now,
            turned: None,
            opened: None,
            held: None,
            turns: 0,
            before: None,
            tint: (blue, blue, None),
            left: None,
            pantry_at: 0.0,
        }
    }

    pub fn start(paths: Paths) -> (Self, Task<Message>) {
        let app = App::new(paths);
        let load = app.perform(Effect::Run(Box::new(Job::Load), Kind::Quiet));
        let motion = app.perform(Effect::Run(Box::new(Job::Motion), Kind::Quiet));
        let news = app.perform(Effect::Run(Box::new(Job::LookForNews), Kind::Quiet));
        (
            app,
            Task::batch([load, news, motion, system::theme().map(Message::Mode)]),
        )
    }

    pub fn theme(&self) -> Theme {
        let (to, from, since) = self.tint;
        style::theme(style::between(&from, &to, self.changed(since)))
    }

    /// How far something that started then has appeared, from 0 to 1.
    pub fn shown(&self, since: Option<Instant>) -> f32 {
        1.0 - (1.0 - self.part(since, FADE)).powi(3)
    }

    /// The same for what turns into something else. It starts and ends gently.
    fn changed(&self, since: Option<Instant>) -> f32 {
        let part = self.part(since, CHANGE);
        part * part * (3.0 - 2.0 * part)
    }

    fn part(&self, since: Option<Instant>, of: Duration) -> f32 {
        since.filter(|_| !self.still).map_or(1.0, |since| {
            let gone = self.now.saturating_duration_since(since);
            (gone.as_secs_f32() / of.as_secs_f32()).min(1.0)
        })
    }

    /// The environment whose picture is still seen below the next one, and how far that covers it.
    pub fn leaving(&self) -> Option<(&Item, f32)> {
        let shown = self.changed(self.turned);
        let id = self.left.as_ref().filter(|_| shown < 1.0)?;
        let item = self.items.iter().find(|i| i.env.id() == id)?;
        Some((item, shown))
    }

    /// The page before, and how much of it is still seen.
    pub fn before(&self) -> Option<(&Handle, f32)> {
        let (before, gone) = self.before.as_ref()?;
        let part = gone.as_secs_f32() / CROSS.as_secs_f32();
        (part < 1.0).then_some((&before.handle, 1.0 - part * part * (3.0 - 2.0 * part)))
    }

    pub fn page_shown(&self) -> f32 {
        // It is all there already, below the page before.
        if self.before.is_some() {
            return 1.0;
        }
        self.shown(self.turned)
    }

    pub fn dialog_shown(&self) -> f32 {
        self.shown(self.opened)
    }

    /// Seconds, for what moves for as long as something takes.
    pub fn clock(&self) -> f32 {
        if self.still {
            return 0.0;
        }
        self.now.saturating_duration_since(self.born).as_secs_f32()
    }

    /// What is left of the time that a message stays, if it goes away by itself.
    pub fn stays(&self, notice: &Notice) -> Option<f32> {
        (notice.passes() && !self.still).then(|| {
            let gone = self.now.saturating_duration_since(notice.since);
            1.0 - (gone.as_secs_f32() / STAY.as_secs_f32()).min(1.0)
        })
    }

    pub fn notice_shown(&self, notice: &Notice) -> f32 {
        self.shown(Some(notice.since))
    }

    /// What is being done, once that takes long enough to be worth showing. Most things are over
    /// before, and the window should not blink for them.
    pub fn waiting(&self) -> Option<&'static str> {
        let new = |since| self.now.saturating_duration_since(since) < PATIENCE;
        self.busy
            .filter(|_| self.still || !self.busy_since.is_some_and(new))
    }

    /// Whether the window must be drawn again and again.
    fn moves(&self) -> bool {
        let new = |since: Option<Instant>| self.shown(since) < 1.0;
        !self.still
            && (self.busy.is_some()
                || self.peeking()
                || new(self.arrived)
                || new(self.hover.since)
                || self.changed(self.picked) < 1.0
                || self.dealt(usize::MAX) < 1.0
                || (!self.stalled && (self.status.is_none() || self.checking_programs()))
                || self
                    .notice
                    .as_ref()
                    .is_some_and(|n| n.passes() || self.notice_shown(n) < 1.0)
                || self.before.is_some()
                || new(self.turned)
                || new(self.opened)
                || self.changed(self.tint.2) < 1.0
                || self.leaving().is_some()
                || self.pictures.values().any(|p| match p {
                    Picture::Loading => true,
                    Picture::Broken => false,
                    Picture::Ready(_, since, _) => new(Some(*since)),
                }))
    }

    /// Whether it is not known yet which programs the chosen environment needs.
    pub fn checking_programs(&self) -> bool {
        self.item().is_some_and(|item| {
            self.programs
                .as_ref()
                .is_none_or(|(id, _)| id != item.env.id())
        })
    }

    /// The colour of what is looked at.
    fn accent(&self) -> Color {
        let own = match &self.page {
            Page::Pantry => self
                .picked()
                .and_then(|(card, _)| art::colour(&card.found.rice.palette, "accent")),
            Page::Peek(peek) => art::colour(&peek.card.found.rice.palette, "accent"),
            Page::New if self.begin.copying => self
                .copied_item()
                .and_then(|i| art::colour(&i.env.manifest.appearance.palette, "accent")),
            Page::New => art::colour(&self.begin.plan.palette(), "accent"),
            Page::Import | Page::Create => None,
            Page::Review(found) => art::colour(&found.manifest.appearance.palette, "accent"),
            _ => self
                .item()
                .and_then(|i| art::colour(&i.env.manifest.appearance.palette, "accent")),
        };
        own.unwrap_or(style::BLUE)
    }

    /// The rice that is picked out, and the one before while it still can be seen.
    pub fn picked(&self) -> Option<(&Card, Option<(&Card, f32)>)> {
        let cards = self.shelf.iter().flat_map(|s| &s.cards);
        let good: Vec<_> = cards
            .filter(|c| c.found.rice.picture.is_some() && !c.found.rice.unavailable)
            .collect();
        let at = |n: usize| good.get(n.checked_rem(good.len())?).copied();
        let shown = self.changed(self.picked);
        let before = at(self.pick.wrapping_sub(1)).filter(|_| shown < 1.0);
        Some((at(self.pick)?, before.map(|b| (b, shown))))
    }

    pub fn asked_another(&self) -> bool {
        self.picked.is_some()
    }

    /// How far a card has appeared, by its place.
    pub fn dealt(&self, place: usize) -> f32 {
        let place = u32::try_from(place).unwrap_or(LAST).min(LAST);
        self.shown(self.dealt.map(|since| since + STEP * place))
    }

    /// How far the mouse has drawn a card out.
    pub fn drawn_out(&self, address: &str) -> f32 {
        let is = |which: &Option<String>| which.as_deref() == Some(address);
        let shown = self.shown(self.hover.since);
        if is(&self.hover.now) {
            shown
        } else if is(&self.hover.before) {
            1.0 - shown
        } else {
            0.0
        }
    }

    /// How far what was in the files has appeared.
    pub fn arrived(&self) -> f32 {
        self.shown(self.arrived)
    }

    /// Whether the files of a rice are on their way.
    pub fn peeking(&self) -> bool {
        matches!(&self.page, Page::Peek(peek) if !peek.failed)
    }

    /// The page behind any dialog.
    fn place(&self) -> (std::mem::Discriminant<Page>, Option<String>) {
        let page = if self.page.is_dialog() {
            &Page::Home
        } else {
            &self.page
        };
        // The pages that are not about an environment stay when another is chosen.
        let about = !matches!(page, Page::Pantry | Page::Import | Page::Create | Page::New);
        (
            std::mem::discriminant(page),
            self.chosen.clone().filter(|_| about),
        )
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let frames = if self.moves() {
            window::frames().map(Message::Frame)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            frames,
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
        if let Message::Frame(now) = message {
            let beat = now.saturating_duration_since(self.now).min(BEAT);
            self.now = now;
            if let Some((_, gone)) = &mut self.before {
                *gone += beat;
            }
            if self.before().is_none() {
                self.before = None;
            }
            let over = |n: &Notice| self.stays(n).is_some_and(|left| left <= 0.0);
            if self.notice.as_ref().is_some_and(over) {
                self.notice = None;
            }
            return Task::none();
        }
        if let Message::Before(turn, before) = message {
            return self.go_on(turn, before);
        }
        if let Some(held) = &mut self.held {
            held.push(message);
            return Task::none();
        }
        if !self.still && may_turn(&message) {
            self.held = Some(vec![message]);
            self.turns += 1;
            return photograph(self.turns);
        }
        self.apply(message)
    }

    /// Does what waited for the picture of the page before.
    fn go_on(&mut self, turn: usize, before: Option<Before>) -> Task<Message> {
        if turn != self.turns {
            return Task::none();
        }
        let Some(held) = self.held.take() else {
            return Task::none();
        };
        let (place, dialog) = (self.place(), self.page.is_dialog());
        let tasks: Vec<_> = held.into_iter().map(|m| self.apply(m)).collect();
        // A dialog appears by itself, above the page that it is about.
        let closed = dialog && !self.page.is_dialog();
        if place != self.place() || closed {
            self.before = before.map(|b| (b, Duration::ZERO));
        }
        Task::batch(tasks)
    }

    fn apply(&mut self, message: Message) -> Task<Message> {
        let before = self.place();
        let known = self.mode_known;
        let (dialog, review) = (
            self.page.is_dialog(),
            matches!(self.page, Page::Review(_) | Page::Peek(_)),
        );
        let peek = matches!(self.page, Page::Peek(_));
        let effects = self.step(message);
        let tasks = Task::batch(effects.into_iter().map(|e| self.perform(e)));
        self.now = Instant::now();
        let to = style::palette(self.dark, self.accent());
        if to != self.tint.0 {
            let (old, from, since) = self.tint;
            // It may still be on its way to other colours.
            let current = style::between(&from, &old, self.changed(since));
            let since = (known || !self.mode_known).then_some(self.now);
            self.tint = (to, current, since);
        }
        let opened = self.page.is_dialog() && !dialog;
        if opened {
            self.opened = Some(self.now);
        }
        let home = std::mem::discriminant(&Page::Home);
        // The files of a rice only fill in what was missing on its page.
        let arrived = peek && matches!(self.page, Page::Review(_));
        if arrived {
            self.arrived = Some(self.now);
        }
        let turned = before != self.place() && !arrived;
        if turned {
            self.turned = Some(self.now);
            // From one environment to another, only the picture and the words change.
            let same = before.0 == self.place().0 && self.place().0 == home;
            self.left = before.1.filter(|_| same);
        }
        if !turned && !opened {
            return tasks;
        }
        // A new page is read from its top, and is ready to type in. The pantry is returned to
        // where it was left.
        let scroll = if !turned {
            Task::none()
        } else if review && matches!(self.page, Page::Pantry) {
            let y = Some(self.pantry_at);
            operation::scroll_to(PAGE, scrollable::AbsoluteOffset { x: None, y })
        } else {
            operation::snap_to(PAGE, scrollable::RelativeOffset::START)
        };
        let focus = match self.page {
            Page::Pantry
            | Page::Import
            | Page::Create
            | Page::New
            | Page::Update
            | Page::Password(_) => operation::focus(FIELD),
            _ => Task::none(),
        };
        Task::batch([tasks, scroll.chain(focus)])
    }

    fn perform(&self, effect: Effect) -> Task<Message> {
        match effect {
            Effect::Run(job, kind) => {
                let paths = self.paths.clone();
                // If the job is lost, that is told like any other failure.
                let lost = |_| Err(Error::new("something went wrong inside Donburi"));
                let answer = job.start(paths).unwrap_or_else(lost);
                Task::perform(answer, move |r| Message::Done(Box::new(r), kind))
            }
            Effect::Copy(text) => clipboard::write(text),
            // Before the window is open there is nothing to upload to, and no answer.
            Effect::Upload(key, handle) => {
                image::allocate(handle.clone()).collect().map(move |done| {
                    let kept = done.into_iter().flatten().next();
                    Message::Uploaded(key.clone(), handle.clone(), kept)
                })
            }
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

    /// The environment that a new rice starts from.
    pub fn copied_item(&self) -> Option<&Item> {
        let id = self.begin.from.as_ref()?;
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
        self.busy_since = Some(Instant::now());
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
        let fresh = self.fresh.take();
        let to_pantry = self.from_pantry && matches!(self.page, Page::Review(_) | Page::Peek(_));
        self.home();
        self.notice = None;
        if to_pantry {
            self.page = Page::Pantry;
        }
        if let Some((_, notes)) = fresh {
            self.tell("Your rice is made, but not on the login screen yet", notes);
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

    /// Reads a picture that came into view, unless that was done.
    fn want(&mut self, want: Want) -> Vec<Effect> {
        let (key, job) = match want {
            Want::Thumb(id) => {
                let Some(item) = self.items.iter().find(|i| i.env.id() == id) else {
                    return Vec::new();
                };
                ((id, THUMB.to_owned()), Job::Thumb(item.env.clone()))
            }
            Want::Cover(address) => {
                let cards = self.shelf.iter().flat_map(|s| &s.cards);
                let Some(card) = cards.into_iter().find(|c| c.found.address() == address) else {
                    return Vec::new();
                };
                (cover(&card.found), Job::Cover(card.found.clone()))
            }
        };
        self.load(key, job).into_iter().collect()
    }

    fn load(&mut self, key: (String, String), job: Job) -> Option<Effect> {
        if self.pictures.contains_key(&key) {
            return None;
        }
        self.pictures.insert(key, Picture::Loading);
        Some(Effect::Run(Box::new(job), Kind::Quiet))
    }

    /// Reads all pictures again, as the files may be other ones now.
    fn forget_pictures(&mut self) {
        self.pictures.clear();
        self.round += 1;
    }

    fn tell(&mut self, title: impl Into<String>, lines: Vec<String>) {
        self.notice = Some(Notice::new(false, title, lines));
    }

    /// Picks an environment, and looks up what is shown about it.
    fn choose(&mut self, id: Option<String>) -> Vec<Effect> {
        if self.chosen != id {
            self.zoom = false;
        }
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
            let job = Job::Picture(env.clone(), key.1.clone());
            out.extend(self.load(key, job));
        }
        out
    }

    /// Whether the details page has changes that were not saved. Says so if it does.
    fn unsaved(&mut self) -> bool {
        let changed = matches!(self.page, Page::Details)
            && self.env().is_some_and(|env| Form::of(&env) != self.form);
        if changed {
            self.notice = Some(Notice::new(
                true,
                "Your changes are not saved",
                vec!["Press Save, or Cancel to drop them.".into()],
            ));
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
            Message::Frame(_) | Message::Before(..) => {}
            Message::Want(want) => return self.want(want),
            Message::Uploaded(key, handle, kept) => {
                let picture = Picture::Ready(handle, Instant::now(), kept);
                self.pictures.insert(key, picture);
            }
            Message::MoreCards => self.cards += CARDS,
            Message::Scrolled(to) => {
                if matches!(self.page, Page::Pantry) {
                    self.pantry_at = to;
                }
            }
            Message::Tab(tab) => self.tab = tab,
            Message::Zoom(on) => self.zoom = on,
            Message::Retry => {
                self.stalled = false;
                self.notice = None;
                return vec![Effect::Run(Box::new(Job::Load), Kind::Quiet)];
            }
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
            Message::Escape if self.zoom => self.zoom = false,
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
                self.cards = CARDS;
            }
            Message::OnlyCompositor(id) => {
                self.query.compositor = id;
                self.cards = CARDS;
            }
            Message::OnlyScheme(scheme) => {
                self.query.scheme = scheme;
                self.cards = CARDS;
            }
            Message::Password(text) => self.password = text,
            Message::LookAgain => {
                let fetch = Some(Duration::ZERO);
                return self.ask("Looking in the pantry", Job::Shelf { fetch });
            }
            Message::Look(from) => {
                let mut cards = self.shelf.iter().flat_map(|s| &s.cards);
                let Some(card) = cards.find(|c| c.found.address() == from).cloned() else {
                    return Vec::new();
                };
                let cover = self.want(Want::Cover(from.clone()));
                self.home();
                self.notice = None;
                self.arrived = None;
                self.from_pantry = true;
                self.peeks += 1;
                let number = self.peeks;
                self.page = Page::Peek(Box::new(Peek {
                    card,
                    number,
                    failed: false,
                }));
                let job = Box::new(Job::Fetch {
                    from,
                    compositor: None,
                });
                let fetch = Effect::Run(job, Kind::Peek(number));
                return cover.into_iter().chain([fetch]).collect();
            }
            Message::Another => {
                self.pick = self.pick.wrapping_add(1);
                self.picked = Some(Instant::now());
            }
            Message::Hover(address, on) => {
                let here = self.hover.now.as_ref() == Some(&address);
                if on != here {
                    self.hover = Hover {
                        before: self.hover.now.take(),
                        now: on.then_some(address),
                        since: Some(Instant::now()),
                    };
                }
            }
            Message::Submit => return self.submit(),
            Message::Compositor(id) => return self.fetch(Some(id)),
            Message::Plan(plan) => {
                self.begin.plan = *plan;
                self.begin.touched = true;
            }
            Message::Copying(on) => {
                self.begin.copying = on;
                if on && self.copied_item().is_none() {
                    self.begin.from.clone_from(&self.chosen);
                }
                return self.copied_picture();
            }
            Message::CopyOf(id) => {
                self.begin.from = Some(id);
                return self.copied_picture();
            }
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
            Message::Browse(_) if self.busy.is_some() => {}
            Message::Browse(what) => return vec![Effect::Browse(what)],
            Message::Browsed(path) => {
                if let (Page::Details, Some(path), Some(env)) = (&self.page, &path, self.env()) {
                    let job = Job::AddPicture(env, path.clone());
                    return self.ask("Adding the picture", job);
                }
                if let (Page::New, Some(path)) = (&self.page, &path) {
                    self.begin.plan.picture = Some(path.clone());
                    self.begin.touched = true;
                    let load = self.load(wallpaper(path), Job::Wallpaper(path.clone()));
                    return load.into_iter().collect();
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
            Message::Mode(mode) => {
                self.dark = mode == Mode::Dark;
                self.mode_known = true;
            }
            Message::Done(result, kind) => {
                if let Kind::Peek(of) = kind {
                    match &mut self.page {
                        Page::Peek(peek) if peek.number == of => peek.failed = result.is_err(),
                        // It was left before the files came.
                        _ => return Vec::new(),
                    }
                }
                if kind == Kind::Asked {
                    self.busy = None;
                    self.busy_since = None;
                }
                return match *result {
                    Ok(done) => self.done(done),
                    Err(e) => {
                        self.stalled |= kind == Kind::Quiet;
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
                self.cards = CARDS;
                self.dealt = Some(Instant::now());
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
            (Go::New, _) => {
                self.begin.copying = false;
                return self.begin();
            }
            (Go::Remix, Some(env)) => {
                self.begin.copying = true;
                self.begin.from = Some(env.id().to_owned());
                return self.begin();
            }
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

    /// Reads the large picture of the environment that a new rice starts from.
    fn copied_picture(&mut self) -> Vec<Effect> {
        let env = self.copied_item().map(|i| i.env.clone());
        let first = env.and_then(|env| {
            let file = env.manifest.package.previews.first()?.file.clone();
            Some((env, file))
        });
        let load = first
            .filter(|_| self.begin.copying)
            .and_then(|(env, file)| {
                let key = (env.id().to_owned(), file.clone());
                self.load(key, Job::Picture(env, file))
            });
        load.into_iter().collect()
    }

    /// Opens the page for a new rice.
    fn begin(&mut self) -> Vec<Effect> {
        self.page = Page::New;
        let mut out = self.copied_picture();
        out.push(Effect::Run(Box::new(Job::Installed), Kind::Quiet));
        out
    }

    fn submit(&mut self) -> Vec<Effect> {
        match &self.page {
            Page::Import | Page::Create => self.fetch(None),
            Page::New => {
                let name = self.field.trim().to_owned();
                if name.is_empty() {
                    return Vec::new();
                }
                if !self.begin.copying {
                    let plan = Plan {
                        name,
                        ..self.begin.plan.clone()
                    };
                    return self.ask("Making your rice", Job::New(Box::new(plan)));
                }
                match self.copied_item().map(|i| i.env.clone()) {
                    Some(env) => self.ask("Making your rice", Job::Copy(env, name)),
                    None => Vec::new(),
                }
            }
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
            Page::Home | Page::Export | Page::Peek(_) => Vec::new(),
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

    /// What the chosen environment cannot start without, in a sentence.
    fn to_install(&self) -> Option<String> {
        let id = self.chosen.as_ref()?;
        let (_, found) = self.programs.as_ref().filter(|(of, _)| of == id)?;
        let missing = &found.as_ref()?.needs.missing;
        let names: Vec<_> = missing.iter().map(|n| n.name.as_str()).collect();
        (!names.is_empty()).then(|| {
            format!(
                "Install these first: {}. The command is under Programs.",
                names.join(", ")
            )
        })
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
        let mut text = error.to_string();
        if self.fresh.is_some() && !matches!(self.page, Page::New | Page::Password(_)) {
            self.fresh = None;
            text += "\nYour rice is made, but not on the login screen yet.";
        }
        let mut lines = text.lines().map(str::to_owned);
        let first = lines.next().unwrap_or_default();
        let mut letters = first.chars();
        let title: String = letters
            .next()
            .map(|c| c.to_uppercase().chain(letters).collect())
            .unwrap_or_default();
        self.notice = Some(Notice::new(true, title, lines.collect()));
    }

    fn done(&mut self, done: Done) -> Vec<Effect> {
        let reload = || vec![Effect::Run(Box::new(Job::Load), Kind::Quiet)];
        match done {
            Done::Loaded(items, status) => {
                self.stalled = false;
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
                let mut out = self.choose(id);
                // A new rice is worked on from inside, so it needs a way in.
                let fresh = self.fresh.as_ref().map(|(id, _)| id);
                if self.busy.is_none() && fresh.is_some() && fresh == self.chosen.as_ref() {
                    out.extend(self.privileged(Pending::AddLogin, None));
                }
                out
            }
            Done::Looked => reload(),
            Done::Shelf(shelf) => {
                if !shelf.problems.is_empty() {
                    self.notice = Some(Notice::new(
                        true,
                        "This list may be out of date",
                        shelf.problems.clone(),
                    ));
                }
                self.field.clear();
                if self.shelf.as_ref().is_none_or(|s| s.cards.is_empty()) {
                    self.dealt = Some(Instant::now());
                }
                self.shelf = Some(shelf);
                // There may be news about what the user has.
                reload()
            }
            Done::Motion(on) => {
                self.still = !on;
                Vec::new()
            }
            Done::Picture(id, file, handle) => {
                if let Some(handle) = handle {
                    return vec![Effect::Upload((id, file), handle)];
                }
                self.pictures.insert((id, file), Picture::Broken);
                Vec::new()
            }
            Done::Programs(id, programs) => {
                self.programs = Some((id, programs));
                Vec::new()
            }
            Done::Fetched(found) => {
                self.choices.clear();
                let key = found.preview().map(|(key, _)| key);
                let job = Job::Preview(found.clone());
                self.page = Page::Review(found);
                key.and_then(|key| {
                    // The last one of that name may have been another version.
                    self.pictures.remove(&key);
                    self.load(key, job)
                })
                .into_iter()
                .collect()
            }
            Done::Installed(here) => {
                if !self.begin.touched {
                    self.begin.plan = Plan::suited(&here);
                }
                self.begin.installed = Some(here);
                Vec::new()
            }
            Done::Added { id, notes } if matches!(self.page, Page::New) => {
                self.begin = Begin::default();
                self.home();
                self.chosen = Some(id.clone());
                self.fresh = Some((id, notes));
                reload()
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
            Done::Isolated => reload(),
            Done::Pictured => {
                // The first picture is also the small one.
                if let Some(env) = self.env() {
                    self.pictures.remove(&(env.id().to_owned(), THUMB.into()));
                    self.round += 1;
                }
                reload()
            }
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
                self.forget_pictures();
                self.tell("Updated", vec!["Restart the programs that are running to see it. You can go back under Update.".into()]);
                reload()
            }
            Done::WentBack => {
                self.home();
                self.forget_pictures();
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
                self.forget_pictures();
                self.chosen = None;
                self.tell("Removed", Vec::new());
                reload()
            }
            Done::Login(name, on, notes) => {
                self.home();
                if let Some((_, known)) = self.fresh.take().filter(|_| on) {
                    let mut lines = vec![
                        "Log out and choose it on the login screen to start working on it. Your current desktop stays as it is.".to_owned(),
                    ];
                    lines.extend(self.to_install());
                    lines.extend(notes.into_iter().chain(known));
                    self.tell(format!("{name} is made, and on the login screen"), lines);
                } else if on {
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
