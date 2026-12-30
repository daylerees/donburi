//! Work that reads or changes files. It runs away from the window, so the window never freezes.

use std::{
    collections::BTreeSet,
    fs::File,
    io::{BufRead, BufReader, Cursor, Seek},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, LazyLock, Mutex, mpsc},
    thread,
    time::Duration,
};

use donburi_core::{
    activation::{self, SelfStarter},
    adapter, check,
    common::{Role, Start},
    convert::{self, Options},
    details::{self, Details},
    export::{self, Draft},
    login::{self, Ask},
    manifest::Manifest,
    packages::{self, Needs},
    pantry::{self, News},
    photo,
    privacy::Identity,
    session,
    source::{self, Package, Review},
    starter::{self, Plan},
    store::{Env, Error, Paths, Store},
    switch::{self, Change, Desktop, Status, Switcher},
    update::{self, Update},
};
use iced::{futures::channel::oneshot, widget::image::Handle};

/// Pictures come from other people's packages, so their size is limited.
const MAX_SIDE: u32 = 16_384;
const MAX_MEMORY: u64 = 256 * 1024 * 1024;

/// One component, as shown in the list.
#[derive(Debug, Clone)]
pub struct Part {
    pub key: String,
    pub name: String,
    /// Its jobs and how it starts.
    pub about: String,
    pub roles: Vec<Role>,
    pub on: bool,
}

/// An imported environment.
#[derive(Debug, Clone)]
pub struct Item {
    pub env: Env,
    pub compositor: String,
    pub parts: Vec<Part>,
    /// What a public listing would still need.
    pub missing: Vec<String>,
    /// A newer version, or a warning, from a pantry.
    pub news: Option<News>,
    pub login: login::State,
}

/// A rice in a pantry.
#[derive(Debug, Clone)]
pub struct Card {
    pub found: pantry::Found,
    /// The compositor's name.
    pub compositor: String,
    /// The jobs its programs do, for the drawing.
    pub roles: Vec<Role>,
}

/// Every rice in the pantries.
#[derive(Debug)]
pub struct Shelf {
    /// How many pantries there are to look in.
    pub pantries: usize,
    pub cards: Vec<Card>,
    /// Compositors by id and name, to choose from.
    pub compositors: Vec<(String, String)>,
    /// Pantries that could not be fetched.
    pub problems: Vec<String>,
}

/// How often to look for newer versions of what the user has.
const DAILY: Duration = Duration::from_secs(24 * 60 * 60);

/// The name of a small picture: a new commit may have another one.
pub fn cover(found: &pantry::Found) -> (String, String) {
    (found.address(), found.rice.entry.commit.clone())
}

/// The file name under which an environment's small picture is kept.
pub const THUMB: &str = "";

/// The name of a chosen wallpaper among the pictures.
pub fn wallpaper(path: &Path) -> (String, String) {
    ("wallpaper:".into(), path.display().to_string())
}

/// The most room a picture is given, and a small one.
const LARGE: (u32, u32) = (1600, 1000);
const SMALL: (u32, u32) = (192, 120);

/// Something found in a folder, `.rice` file or repository, and not imported yet.
pub struct Found {
    pub package: Package,
    pub manifest: Manifest,
    pub review: Review,
    /// The compositor's name.
    pub compositor: String,
}

impl Found {
    /// The name of its first picture among those that are shown, and what it shows.
    pub fn preview(&self) -> Option<((String, String), &str)> {
        let first = self.manifest.package.previews.first()?;
        let whose = format!("found:{}", self.manifest.package.id);
        Some(((whose, first.file.clone()), &first.alt))
    }
}

/// What an environment needs installed.
#[derive(Debug)]
pub struct Programs {
    pub needs: Needs,
    pub commands: Vec<String>,
    /// Programs that can start by themselves on the normal desktop.
    pub self_starters: Vec<SelfStarter>,
}

#[derive(Clone)]
pub enum Job {
    Load,
    /// Looks for news about what the user has, at most once a day. Says nothing if it fails.
    LookForNews,
    /// Reads the pantries, after fetching those that are older than this, if given.
    Shelf {
        fetch: Option<Duration>,
    },
    AddPantry(String),
    /// Whether the desktop wants things to move.
    Motion,
    /// Reads the picture of a rice in the pantry.
    Cover(pantry::Found),
    /// Reads the picture of something that is not imported yet.
    Preview(Arc<Found>),
    /// Reads the wallpaper that was chosen for a new rice.
    Wallpaper(PathBuf),
    /// Reads an environment's first picture, for the list.
    Thumb(Env),
    Picture(Env, String),
    Programs(Env),
    Fetch {
        from: String,
        compositor: Option<String>,
    },
    Import(Arc<Found>),
    Create {
        name: String,
        compositor: Option<String>,
    },
    /// Which programs a new rice could be made of are here already.
    Installed,
    /// Starts a new rice from choices, or from an environment and a name.
    New(Box<Plan>),
    Copy(Env, String),
    Draft {
        env: Env,
        keep_choices: bool,
    },
    Write {
        draft: Arc<Draft>,
        to: PathBuf,
    },
    Plan(Desktop),
    Switch(Desktop),
    Toggle {
        env: Env,
        part: String,
        on: bool,
    },
    /// Also takes it off the login screen, for which a password may have been typed.
    Remove(Env, Option<Secret>),
    /// Gets a newer version, to look over.
    Prepare {
        env: Env,
        from: String,
    },
    Update {
        update: Arc<Update>,
        take: BTreeSet<String>,
    },
    UndoUpdate(Env),
    Details {
        env: Env,
        to: Details,
        alts: Vec<(String, String)>,
    },
    AddPicture(Env, PathBuf),
    /// Takes a picture of the screen after a few seconds.
    Photograph(Env),
    RemovePicture(Env, String),
    /// Keep its programs from starting by themselves on the normal desktop, or let them again.
    Isolate {
        env: Env,
        on: bool,
    },
    /// Put it on the login screen, or take it off.
    Login {
        env: Env,
        on: bool,
        password: Option<Secret>,
    },
    Recover,
    Open(PathBuf),
}

/// What a job found or did.
#[derive(Clone)]
pub enum Done {
    Loaded(Vec<Item>, Status),
    Looked,
    Shelf(Arc<Shelf>),
    Motion(bool),
    /// Environment, file, and the picture if it can be shown.
    Picture(String, String, Option<Handle>),
    /// Nothing if this distribution is not known.
    Programs(String, Option<Arc<Programs>>),
    Fetched(Arc<Found>),
    Added {
        id: String,
        notes: Vec<String>,
    },
    Installed(BTreeSet<&'static str>),
    Drafted(Arc<Draft>),
    Wrote(PathBuf),
    Planned(Desktop, Vec<Change>),
    Switched(Desktop),
    Toggled,
    Isolated,
    Prepared(Arc<Update>),
    Updated,
    WentBack,
    Detailed,
    /// A picture was added or removed.
    Pictured,
    Removed,
    /// The environment's name, whether it is on the login screen now, and things to know.
    Login(String, bool, Vec<String>),
    Recovered,
    Opened,
}

type Work = Box<dyn FnOnce() + Send>;

/// Pictures are read by a few threads, however many come into view at once.
static READERS: LazyLock<mpsc::Sender<Work>> = LazyLock::new(|| {
    let (send, receive) = mpsc::channel::<Work>();
    let receive = Arc::new(Mutex::new(receive));
    for _ in 0..3 {
        let receive = receive.clone();
        thread::spawn(move || {
            loop {
                let next = receive.lock().ok().and_then(|r| r.recv().ok());
                let Some(work) = next else { return };
                // A picture that cannot be read must not end the thread.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            }
        });
    }
    send
});

impl Job {
    /// Runs it on another thread. `iced` begins tasks on the window's own thread, where a job
    /// would keep the window from being drawn.
    pub fn start(self, paths: Paths) -> oneshot::Receiver<Result<Done, Error>> {
        let (send, receive) = oneshot::channel();
        let picture = matches!(
            self,
            Job::Cover(_) | Job::Preview(_) | Job::Thumb(_) | Job::Picture(..)
        );
        let work = Box::new(move || {
            let _ = send.send(self.run(&paths));
        });
        if picture {
            let _ = READERS.send(work);
        } else {
            thread::spawn(work);
        }
        receive
    }

    pub fn run(self, paths: &Paths) -> Result<Done, Error> {
        let store = Store::new(paths.clone());
        Ok(match self {
            Job::Load => {
                let envs = store.list()?;
                // A damaged pantry must not hide what the user has.
                let mut news = pantry::news(paths, &envs).unwrap_or_default();
                let cli = cli().ok();
                let items = envs.into_iter().map(|env| {
                    let news = news.remove(env.id());
                    item(paths, env, news, cli.as_deref())
                });
                Done::Loaded(items.collect(), switch::status(paths)?)
            }
            Job::LookForNews => {
                if store.list()?.iter().any(|env| env.commit.is_some()) {
                    let _ = pantry::refresh(paths, DAILY);
                }
                Done::Looked
            }
            Job::Shelf { fetch } => Done::Shelf(Arc::new(shelf(paths, fetch)?)),
            Job::AddPantry(address) => {
                pantry::add(paths, "main", &address)?;
                Done::Shelf(Arc::new(shelf(paths, None)?))
            }
            Job::Motion => Done::Motion(motion()),
            Job::Cover(found) => {
                let data = found.pantry.picture(paths, &found.rice);
                let shown = data.and_then(|d| fit(Cursor::new(d), LARGE));
                let (id, commit) = cover(&found);
                Done::Picture(id, commit, shown)
            }
            Job::Preview(found) => {
                let Some(((whose, file), _)) = found.preview() else {
                    return Ok(Done::Opened);
                };
                let shown = picture_in(&found.package.dir, &file, LARGE);
                Done::Picture(whose, file, shown)
            }
            Job::Thumb(env) => {
                let first = env.manifest.package.previews.first();
                let shown = first.and_then(|p| picture(&env, &p.file, SMALL));
                Done::Picture(env.id().into(), THUMB.into(), shown)
            }
            Job::Picture(env, file) => {
                let shown = picture(&env, &file, LARGE);
                Done::Picture(env.id().into(), file, shown)
            }
            Job::Details { env, to, alts } => {
                details::save(&store, &env, &to, &alts)?;
                Done::Detailed
            }
            Job::AddPicture(env, file) => {
                details::add_picture(&store, &env, &file, "")?;
                Done::Pictured
            }
            Job::Photograph(env) => {
                thread::sleep(std::time::Duration::from_secs(5));
                photo::add(&store, &env, "")?;
                Done::Pictured
            }
            Job::RemovePicture(env, file) => {
                details::remove_picture(&store, &env, &file)?;
                Done::Pictured
            }
            Job::Programs(env) => {
                let programs = match packages::distro() {
                    Some(distro) => {
                        let needs = packages::needs(&env, distro)?;
                        let commands = needs.commands(distro);
                        Some(Arc::new(Programs {
                            needs,
                            commands,
                            self_starters: activation::self_starters(&env, paths),
                        }))
                    }
                    None => None,
                };
                Done::Programs(env.id().into(), programs)
            }
            Job::Fetch { from, compositor } => {
                let options = Options {
                    compositor,
                    ..Options::default()
                };
                let package = source::open(paths, &from, options)?;
                let (manifest, review) = source::review(&package.dir)?;
                let id = &manifest.environment.compositor;
                let compositor = check::adapters(&package.dir)
                    .get(id)
                    .map_or_else(|| id.clone(), |a| a.tool.name.clone());
                Done::Fetched(Arc::new(Found {
                    compositor,
                    package,
                    manifest,
                    review,
                }))
            }
            Job::Import(found) => Done::Added {
                id: found.package.import(&store)?.id().into(),
                notes: Vec::new(),
            },
            Job::Create { name, compositor } => {
                let id = if name.contains('/') {
                    name
                } else {
                    format!("local/{name}")
                };
                let options = Options {
                    id: Some(id),
                    compositor,
                    origin: None,
                };
                let made = convert::capture(paths, &options)?;
                Done::Added {
                    id: store.import(made.folder.path())?.id().into(),
                    notes: made.notes,
                }
            }
            Job::Wallpaper(path) => {
                let (whose, file) = wallpaper(&path);
                let found = File::open(&path).ok();
                let handle = found.and_then(|f| fit(BufReader::new(f), LARGE));
                Done::Picture(whose, file, handle)
            }
            Job::Installed => Done::Installed(starter::installed()),
            Job::New(plan) => {
                let made = starter::create(&store, &plan)?;
                Done::Added {
                    id: made.env.id().into(),
                    notes: made.notes,
                }
            }
            Job::Copy(env, name) => {
                let made = starter::copy(&store, &env, &name)?;
                Done::Added {
                    id: made.env.id().into(),
                    notes: made.notes,
                }
            }
            Job::Draft { env, keep_choices } => Done::Drafted(Arc::new(export::draft(
                &store,
                &env,
                Identity::current(),
                keep_choices,
            )?)),
            Job::Write { draft, to } => {
                if to.exists() {
                    return Err(Error::new(format!(
                        "{} already exists. Choose another name",
                        to.display()
                    )));
                }
                draft.write(&to)?;
                Done::Wrote(to)
            }
            Job::Plan(to) => {
                let changes = Switcher::open(store)?.plan(&to)?;
                Done::Planned(to, changes)
            }
            Job::Switch(to) => {
                Switcher::open(store)?.switch(&to)?;
                Done::Switched(to)
            }
            Job::Toggle { env, part, on } => {
                Switcher::open(store)?.set_enabled(&env, &part, on)?;
                Done::Toggled
            }
            Job::Remove(env, password) => {
                let mut switcher = Switcher::open(store)?;
                switcher.may_remove(&env)?;
                if let Ok(cli) = cli() {
                    login::remove(paths, Some(&env), &cli, ask(password.as_ref()))?;
                }
                switcher.remove(&env)?;
                Done::Removed
            }
            Job::Prepare { env, from } => {
                Done::Prepared(Arc::new(update::prepare(&store, &env, Some(&from))?))
            }
            Job::Update { update, take } => {
                update::apply(&store, &update, &take)?;
                Done::Updated
            }
            Job::UndoUpdate(env) => {
                update::undo(&store, &env)?;
                Done::WentBack
            }
            Job::Isolate { env, on } => {
                if on {
                    activation::isolate(&store, &env)?;
                } else {
                    activation::allow(&store, &env)?;
                }
                Done::Isolated
            }
            Job::Login { env, on, password } => {
                let (cli, ask) = (cli()?, ask(password.as_ref()));
                let mut notes = Vec::new();
                if on {
                    notes = login::add(paths, Some(&env), &cli, ask)?;
                } else {
                    login::remove(paths, Some(&env), &cli, ask)?;
                }
                Done::Login(env.manifest.package.name.clone(), on, notes)
            }
            Job::Recover => {
                session::recover(&store)?;
                Done::Recovered
            }
            Job::Open(path) => {
                let mut child = Command::new("xdg-open").arg(&path).spawn().map_err(|e| {
                    Error::new(format!("cannot open {} with xdg-open: {e}", path.display()))
                })?;
                thread::spawn(move || child.wait());
                Done::Opened
            }
        })
    }
}

/// What the user typed as their password. It cannot be printed by accident.
#[derive(Clone)]
pub struct Secret(pub String);

fn ask(password: Option<&Secret>) -> Ask<'_> {
    password.map_or(Ask::Window, |p| Ask::Password(&p.0))
}

/// The commands that do the same as a job for the login screen, for a terminal.
pub fn by_hand(paths: &Paths, env: &Env, on: bool) -> Vec<String> {
    let Ok(cli) = cli() else {
        return Vec::new();
    };
    if on {
        login::commands(paths, Some(env), &cli).unwrap_or_default()
    } else {
        login::removal(paths, Some(env), &cli).into_iter().collect()
    }
}

/// The command line program, which runs the sessions. It is installed next to this one.
fn cli() -> Result<PathBuf, Error> {
    if cfg!(test) {
        return Ok("/usr/bin/donburi".into());
    }
    let beside = std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("donburi"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside
        .into_iter()
        .chain(std::env::split_paths(&path).map(|d| d.join("donburi")))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            Error::new("the `donburi` command is not installed, and login sessions need it")
        })
}

fn shelf(paths: &Paths, fetch: Option<Duration>) -> Result<Shelf, Error> {
    let problems = match fetch {
        Some(than) => pantry::refresh(paths, than)?,
        None => Vec::new(),
    };
    let known = adapter::built_in();
    let name = |id: &String| {
        known
            .get(id)
            .map_or_else(|| id.clone(), |a| a.tool.name.clone())
    };
    let all = pantry::all(paths)?;
    let compositors = pantry::compositors(&all);
    let cards = all.into_iter().map(|found| Card {
        compositor: name(&found.rice.compositor),
        roles: found
            .rice
            .programs
            .iter()
            .filter_map(|p| known.get(p))
            .flat_map(|a| a.tool.provides.clone())
            .collect(),
        found,
    });
    Ok(Shelf {
        pantries: pantry::pantries(paths)?.len(),
        cards: cards.collect(),
        compositors: compositors
            .into_iter()
            .map(|id| (id.clone(), name(&id)))
            .collect(),
        problems,
    })
}

fn item(paths: &Paths, env: Env, news: Option<News>, cli: Option<&Path>) -> Item {
    let adapters = check::adapters(&env.dir.join("package"));
    let parts = env
        .manifest
        .components
        .iter()
        .map(|(key, c)| {
            let tool = adapters
                .get(c.adapter.as_ref().unwrap_or(key))
                .map(|a| &a.tool);
            let roles = c
                .provides
                .clone()
                .or_else(|| tool.map(|t| t.provides.clone()))
                .unwrap_or_default();
            let starts = match c.start.or(tool.and_then(|t| t.default_start)) {
                Some(Start::Session) => "starts with the session",
                Some(Start::Compositor) => "started by the compositor's config",
                Some(Start::OnDemand) | None => "opens when used",
            };
            let jobs: Vec<_> = roles
                .iter()
                .map(|r| r.to_string().replace('-', " "))
                .collect();
            let about = if jobs.is_empty() {
                starts.to_owned()
            } else {
                format!("{}, {starts}", jobs.join(", "))
            };
            Part {
                key: key.clone(),
                name: tool.map_or_else(|| key.clone(), |t| t.name.clone()),
                about,
                roles,
                on: env.is_enabled(key),
            }
        })
        .collect();
    let id = &env.manifest.environment.compositor;
    let compositor = adapters
        .get(id)
        .map_or_else(|| id.clone(), |a| a.tool.name.clone());
    Item {
        missing: details::missing(&env),
        login: cli
            .and_then(|cli| login::state(paths, Some(&env), cli).ok())
            .unwrap_or(login::State::Absent),
        news,
        env,
        compositor,
        parts,
    }
}

/// The setting that GNOME has for this, and that others read too. It is on unless turned off.
fn motion() -> bool {
    let asked = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output();
    !asked.is_ok_and(|out| out.stdout.starts_with(b"false"))
}

/// One of the package's screenshots, made small enough to draw quickly.
fn picture(env: &Env, file: &str, room: (u32, u32)) -> Option<Handle> {
    picture_in(&env.dir.join("package"), file, room)
}

fn picture_in(package: &Path, file: &str, room: (u32, u32)) -> Option<Handle> {
    let package = package.canonicalize().ok()?;
    let file = package.join(file).canonicalize().ok()?;
    if !file.starts_with(&package) {
        return None;
    }
    fit(BufReader::new(File::open(file).ok()?), room)
}

fn fit(data: impl BufRead + Seek, (width, height): (u32, u32)) -> Option<Handle> {
    let mut reader = image::ImageReader::new(data).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let small = if picture.width() > width || picture.height() > height {
        picture.thumbnail(width, height)
    } else {
        picture
    }
    .into_rgba8();
    Some(Handle::from_rgba(
        small.width(),
        small.height(),
        small.into_raw(),
    ))
}
