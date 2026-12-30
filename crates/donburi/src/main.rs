use std::{
    io::{IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};

use clap::{
    Parser, Subcommand, ValueEnum,
    builder::{PossibleValue, PossibleValuesParser},
};
use donburi_core::{
    activation::{self, State},
    adapter, check,
    convert::{self, Options},
    details::{self, Details},
    docs,
    export::{self, Draft},
    login::{self, Ask},
    manifest::{ColorScheme, Manifest},
    packages,
    pantry::{self, News, Query},
    photo,
    privacy::Identity,
    session, shelve,
    source::{self, Review},
    starter::{self, Plan},
    store::{Env, Error, Paths, Store},
    switch::{self, Change, Desktop, Switcher},
    update::{self, Update},
};

/// Switch, build and share complete Linux desktop environments.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// What a new rice is made of. Programs that are installed are preferred.
#[derive(clap::Args)]
struct Choices {
    /// Window manager
    #[arg(long, value_parser = ids(starter::COMPOSITORS))]
    compositor: Option<String>,
    #[arg(long, value_parser = ids(starter::SHELLS))]
    shell: Option<String>,
    /// Shape of the bar, for Waybar
    #[arg(long, value_parser = ids(starter::BARS))]
    bar: Option<String>,
    #[arg(long, value_parser = ids(starter::LAUNCHERS))]
    launcher: Option<String>,
    #[arg(long, value_parser = ids(starter::NOTIFICATIONS))]
    notifications: Option<String>,
    #[arg(long, value_parser = ids(starter::TERMINALS))]
    terminal: Option<String>,
    #[arg(long, value_parser = PossibleValuesParser::new(starter::COLORS.iter().map(|c| c.id)))]
    colors: Option<String>,
    /// Another accent, as #rrggbb
    #[arg(long)]
    accent: Option<String>,
    #[arg(long, value_parser = ids(starter::FONTS))]
    font: Option<String>,
    /// How round corners are, in pixels
    #[arg(long)]
    corners: Option<u8>,
    /// Space between windows, in pixels
    #[arg(long)]
    gaps: Option<u8>,
    /// hills, rings, plain, or a picture of your own
    #[arg(long)]
    wallpaper: Option<String>,
}

fn ids(all: &'static [starter::Choice]) -> PossibleValuesParser {
    PossibleValuesParser::new(all.iter().map(|c| PossibleValue::new(c.id).help(c.about)))
}

impl Choices {
    fn plan(self, name: String) -> Plan {
        let here = starter::installed();
        let usual = match &self.compositor {
            Some(id) => Plan::suited_to(id, &here),
            None => Plan::suited(&here),
        };
        let wallpaper = self.wallpaper.unwrap_or(usual.wallpaper);
        let drawn = starter::WALLPAPERS.iter().any(|w| w.id == wallpaper);
        Plan {
            name,
            compositor: self.compositor.unwrap_or(usual.compositor),
            shell: self.shell.unwrap_or(usual.shell),
            bar: self.bar.unwrap_or(usual.bar),
            launcher: self.launcher.unwrap_or(usual.launcher),
            notifications: self.notifications.unwrap_or(usual.notifications),
            terminal: self.terminal.unwrap_or(usual.terminal),
            colors: self.colors.unwrap_or(usual.colors),
            accent: self.accent,
            font: self.font.unwrap_or(usual.font),
            corners: self.corners.unwrap_or(usual.corners),
            gaps: self.gaps.unwrap_or(usual.gaps),
            picture: (!drawn).then(|| (&wallpaper).into()),
            wallpaper: if drawn { wallpaper } else { "plain".into() },
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// List imported environments
    List,
    /// Show what is in use, and any problems
    Status,
    /// Find rices in the pantry
    Search {
        /// Words from the name, summary, tags or programs. Leave them out to see everything
        words: Vec<String>,
        /// Only for this compositor, such as `niri`
        #[arg(long)]
        compositor: Option<String>,
        /// Only light or dark ones
        #[arg(long, value_enum)]
        scheme: Option<Scheme>,
        /// Only those with this tag
        #[arg(long)]
        tag: Option<String>,
        /// Look for new ones first, even if that was done lately
        #[arg(long)]
        refresh: bool,
    },
    /// Import a rice from the pantry, a package or someone's dotfiles
    Import {
        /// Such as `sam/quiet-forest`, `forest.rice`, a folder, or
        /// `https://example.com/them/dotfiles#branch`
        from: String,
        #[command(flatten)]
        guess: Guess,
        /// Do not ask before importing
        #[arg(long)]
        yes: bool,
    },
    /// Start a new rice, from a few choices or from one you have
    New {
        /// Such as "Quiet Forest", or "sam/Quiet Forest" to share it
        name: String,
        /// Copy this environment, with your changes to it, instead of starting from choices
        #[arg(long, conflicts_with = "Choices")]
        from: Option<String>,
        /// Do not add it to the login screen, which needs your password
        #[arg(long)]
        no_login_entry: bool,
        #[command(flatten)]
        choices: Choices,
    },
    /// Make an environment from the desktop you use now. Only reads your files
    Create {
        /// Name for it, as `author/package` or just `package`
        name: String,
        /// Compositor to take, if not the one running
        #[arg(long)]
        compositor: Option<String>,
    },
    /// Make a .rice file to share, after showing what it will contain
    Export {
        name: String,
        /// File to write. Named after the package if left out
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Write a folder for a git repository instead of a .rice file
        #[arg(long, conflicts_with = "output")]
        folder: Option<PathBuf>,
        /// Do not ask before writing
        #[arg(long)]
        yes: bool,
        /// Write it even though something looks private
        #[arg(long)]
        allow_private: bool,
        /// Make the components you turned on or off the package's defaults
        #[arg(long)]
        keep_choices: bool,
    },
    /// Get an entry for the pantry ready, for a package in a public git repository. Sends nothing
    Publish {
        /// Folder holding donburi.toml, in your copy of the repository
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Go ahead even though something looks private
        #[arg(long)]
        allow_private: bool,
        /// Accept a repository on this computer, for trying it out
        #[arg(long, hide = true)]
        local: bool,
    },
    /// Choose which pantries to look in, or look after one
    Pantry {
        #[command(subcommand)]
        command: PantryCommand,
    },
    /// Show which programs an environment needs, and how to install them here
    Packages { name: String },
    /// Switch to an environment
    Switch {
        name: String,
        /// Show what would change, and stop
        #[arg(long)]
        dry_run: bool,
    },
    /// Run an environment as its own session, from a login screen or a console
    Session {
        /// Environment to run, if not the one used last
        name: Option<String>,
    },
    /// Start the session's components. Run by the compositor
    #[command(hide = true)]
    SessionStarted,
    /// Add an environment to the login screen. Asks for your password
    LoginEntry {
        /// Leave it out for an entry that starts the one used last
        name: Option<String>,
        /// Take it off the login screen again
        #[arg(long)]
        remove: bool,
        /// Only show the commands, to run them yourself
        #[arg(long)]
        print: bool,
    },
    /// Go back to your own files, without any environment
    Off,
    /// Go back to what was in use before the last switch
    Rollback,
    /// Put things right after an interrupted switch or session
    Recover,
    /// Turn a component on
    Enable {
        component: String,
        /// Environment to change, if not the one in use
        #[arg(long)]
        env: Option<String>,
    },
    /// Turn a component off
    Disable {
        component: String,
        /// Environment to change, if not the one in use
        #[arg(long)]
        env: Option<String>,
    },
    /// Get a newer version of an environment, and keep your own changes to it
    Update {
        /// Leave it out to see which ones have a newer version in the pantry
        #[arg(required_if_eq("undo", "true"))]
        name: Option<String>,
        /// Where the new version is, if not where the environment came from
        #[arg(long)]
        from: Option<String>,
        /// Take the new version of a file that you both changed, or `all` of them. Yours is
        /// kept otherwise
        #[arg(long, value_name = "FILE")]
        take: Vec<String>,
        /// Do not ask before updating
        #[arg(long)]
        yes: bool,
        /// Go back to the version before the last update
        #[arg(long, conflicts_with_all = ["from", "take"])]
        undo: bool,
    },
    /// Show or change an environment's name, summary, licence and other listing details
    Details {
        name: String,
        #[command(flatten)]
        change: NewDetails,
    },
    /// Take a picture of the screen for an environment that is in use, or add one you have
    Screenshot {
        name: String,
        /// Use this picture instead of taking one
        #[arg(long)]
        file: Option<PathBuf>,
        /// What the picture shows, for people who cannot see it
        #[arg(long, default_value = "")]
        alt: String,
        /// Seconds to wait before taking it
        #[arg(long, default_value_t = 5)]
        delay: u64,
        /// Take this picture off the list, such as `previews/1.png`
        #[arg(long, conflicts_with_all = ["file", "alt"])]
        remove: Option<String>,
    },
    /// Add Donburi's window to your app launcher
    Launcher {
        /// Take it out again
        #[arg(long)]
        remove: bool,
    },
    /// Stop an environment's programs from starting by themselves on your normal desktop
    Isolate {
        name: String,
        /// Let them start by themselves again
        #[arg(long)]
        undo: bool,
    },
    /// Delete an environment, with your changes to it
    Remove {
        name: String,
        /// Confirm that it should be deleted
        #[arg(long)]
        yes: bool,
        /// Leave it on the login screen, where it will no longer work
        #[arg(long)]
        keep_login_entry: bool,
    },
    /// Check a package folder for mistakes
    Check {
        /// Folder holding donburi.toml
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Also require what a public listing needs
        #[arg(long)]
        publish: bool,
    },
    /// Print documentation, for people and language models
    Docs {
        #[arg(value_enum, default_value_t = Page::All)]
        page: Page,
    },
    /// Print a JSON Schema, for editors and tools
    Schema {
        #[arg(value_enum)]
        format: Format,
    },
    /// List the programs Donburi knows, or print one adapter
    Adapters {
        /// Adapter id, for example `niri`
        id: Option<String>,
    },
}

/// Leave an option out to keep it as it is. Give an empty text to remove an optional one
#[derive(clap::Args)]
struct NewDetails {
    /// Name shown to people
    #[arg(long)]
    title: Option<String>,
    /// Version, such as 1.2.0. Raise it for every release
    #[arg(long)]
    release: Option<String>,
    /// One sentence about the desktop
    #[arg(long)]
    summary: Option<String>,
    /// Public names of the authors, with commas between
    #[arg(long)]
    authors: Option<String>,
    /// SPDX licence, such as MIT
    #[arg(long)]
    license: Option<String>,
    /// Words for searching, with commas between
    #[arg(long)]
    tags: Option<String>,
    /// Web page about it
    #[arg(long)]
    homepage: Option<String>,
    /// Address of its source files
    #[arg(long)]
    repository: Option<String>,
}

/// For files that have no donburi.toml
#[derive(clap::Args)]
struct Guess {
    /// Name for dotfiles without a donburi.toml, as `author/package`
    #[arg(long)]
    id: Option<String>,
    /// Compositor to take, if dotfiles have several
    #[arg(long)]
    compositor: Option<String>,
}

#[derive(Subcommand)]
enum PantryCommand {
    /// List the pantries that Donburi looks in
    List,
    /// Look in another pantry too
    Add {
        /// Short name for it
        name: String,
        /// Its git address, or a folder
        address: String,
    },
    /// Stop looking in a pantry. Environments from it stay
    Remove { name: String },
    /// Get the newest list from every pantry
    Refresh,
    /// For those who look after a pantry: check the entries, and describe what changed
    Check {
        /// Folder with the pantry
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Describe every rice that is new or changed after this commit
        #[arg(long)]
        since: Option<String>,
        /// The GitHub account that offers the change
        #[arg(long)]
        by: Option<String>,
        /// Accept repositories on this computer
        #[arg(long)]
        local: bool,
    },
    /// For those who look after a pantry: make the list that Donburi reads
    Build {
        /// Folder with the pantry
        dir: PathBuf,
        /// Folder to make. Its contents go on the `published` branch
        out: PathBuf,
        /// What was made last time, to do only what has changed
        #[arg(long)]
        previous: Option<PathBuf>,
        /// Look at every rice again, to notice those that are gone
        #[arg(long)]
        all: bool,
        /// Accept repositories on this computer
        #[arg(long)]
        local: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Scheme {
    Dark,
    Light,
}

#[derive(Clone, Copy, ValueEnum)]
enum Page {
    /// Guide, both references and the adapter list
    All,
    /// How to build a package
    Guide,
    /// Every key in donburi.toml
    Manifest,
    /// Every key in an adapter file
    Adapter,
    /// Every key in the files of a pantry
    Pantry,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Manifest,
    Adapter,
    Pantry,
}

fn main() -> ExitCode {
    let output = match Cli::parse().command {
        Command::Check { dir, publish } => {
            let report = check::check(&dir, publish);
            for problem in &report.problems {
                eprintln!("{problem}");
            }
            if report.has_errors() {
                return ExitCode::FAILURE;
            }
            match &report.manifest {
                Some(m) => format!("{} {} is valid\n", m.package.id, m.package.version),
                None => return ExitCode::FAILURE,
            }
        }
        Command::Docs { page } => match page {
            Page::Guide => docs::GUIDE.to_owned(),
            Page::Manifest => docs::manifest_reference(),
            Page::Adapter => docs::adapter_reference(),
            Page::Pantry => docs::pantry_reference(),
            Page::All => format!(
                "{}\n{}\n{}\n# Known programs\n\n{}",
                docs::GUIDE,
                docs::manifest_reference(),
                docs::adapter_reference(),
                adapter_list()
            ),
        },
        Command::Schema { format } => docs::to_json(&match format {
            Format::Manifest => docs::manifest_schema(),
            Format::Adapter => docs::adapter_schema(),
            Format::Pantry => docs::entry_schema(),
        }),
        Command::Adapters { id: None } => adapter_list(),
        Command::Adapters { id: Some(id) } => match adapter::built_in_source(&id) {
            Some(text) => text.to_owned(),
            None => {
                eprintln!(
                    "error: there is no adapter called `{id}`. Run `donburi adapters` to list them"
                );
                return ExitCode::FAILURE;
            }
        },
        Command::Pantry {
            command:
                PantryCommand::Check {
                    dir,
                    since,
                    by,
                    local,
                },
        } => match shelve::check(&dir, since.as_deref(), by.as_deref(), local) {
            Ok(offer) => {
                print!("{}", plain(&offer.report));
                if !offer.passes {
                    return ExitCode::FAILURE;
                }
                String::new()
            }
            Err(e) => {
                eprintln!("error: {}", plain(&e.to_string()));
                return ExitCode::FAILURE;
            }
        },
        command => match manage(command) {
            Ok(text) => plain(&text),
            Err(e) => {
                eprintln!("error: {}", plain(&e.to_string()));
                return ExitCode::FAILURE;
            }
        },
    };
    // A closed pipe (`donburi docs | head`) is not a failure.
    let _ = std::io::stdout().write_all(output.as_bytes());
    ExitCode::SUCCESS
}

fn adapter_list() -> String {
    adapter::built_in()
        .values()
        .map(|a| format!("- `{}`: {}\n", a.tool.id, a.tool.summary))
        .collect()
}

/// Commands that use the store.
fn manage(command: Command) -> Result<String, Error> {
    let paths = Paths::from_env()?;
    let store = Store::new(paths.clone());
    let open = || Switcher::open(store.clone());
    Ok(match command {
        Command::List => {
            let current = switch::status(&paths)?.current;
            let envs = store.list()?;
            if envs.is_empty() {
                return Ok("No environments yet. Add one with `donburi import <folder>`\n".into());
            }
            // What was fetched before is enough here, and damage to it must not hide the list.
            let news = pantry::news(&paths, &envs).unwrap_or_default();
            envs.iter()
                .map(|e| {
                    let mark = if current == Desktop::Environment(e.id().into()) {
                        "*"
                    } else {
                        " "
                    };
                    let p = &e.manifest.package;
                    let new = news
                        .get(&p.id)
                        .map(|n| format!("    {}\n", n.sentence()))
                        .unwrap_or_default();
                    format!("{mark} {} {}  {}\n{new}", p.id, p.version, p.summary)
                })
                .collect()
        }
        Command::Status => status(&paths, &store)?,
        Command::Import { from, guess, yes } => {
            let options = Options {
                id: guess.id,
                compositor: guess.compositor,
                origin: None,
            };
            let package = source::open(&paths, &from, options)?;
            let (manifest, review) = source::review(&package.dir)?;
            print!(
                "{}",
                plain(&describe_package(&manifest, &review, &package.notes))
            );
            if !yes {
                confirm("Import it? Nothing runs until you start a session.")?;
            }
            let env = package.import(&store)?;
            let local: String = env
                .manifest
                .local
                .values()
                .map(|l| {
                    format!(
                        "  {}  {}\n",
                        env.dir.join("local").join(&l.file).display(),
                        l.description
                    )
                })
                .collect();
            let local = if local.is_empty() {
                local
            } else {
                format!("Fill in for this computer:\n{local}")
            };
            format!(
                "Imported {}. Nothing is linked yet.\n{local}Start it with `donburi session {0}`, or see what it needs with `donburi packages {0}`\n",
                env.id()
            )
        }
        Command::Search {
            words,
            compositor,
            scheme,
            tag,
            refresh,
        } => {
            if pantry::pantries(&paths)?.is_empty() {
                return Err(Error::new(NO_PANTRY));
            }
            for problem in pantry::refresh(
                &paths,
                if refresh {
                    Duration::ZERO
                } else {
                    pantry::FRESH
                },
            )? {
                eprintln!("{}", plain(&problem));
            }
            let query = Query {
                words: words.join(" "),
                compositor,
                scheme: scheme.map(|s| match s {
                    Scheme::Dark => ColorScheme::Dark,
                    Scheme::Light => ColorScheme::Light,
                }),
                tag,
            };
            let all = pantry::all(&paths)?;
            let mine: Vec<_> = store.list()?.iter().map(|e| e.id().to_owned()).collect();
            let found = query.pick(&all);
            if found.is_empty() {
                return Ok("Nothing matches\n".into());
            }
            let several = pantry::pantries(&paths)?.len() > 1;
            found
                .iter()
                .map(|f| {
                    let r = &f.rice;
                    let mut facts = vec![r.compositor.clone(), r.license.clone()];
                    if mine.contains(&r.id) {
                        facts.push("you have it".into());
                    }
                    if r.unavailable {
                        facts.push("cannot be reached now".into());
                    }
                    let id = if several { f.address() } else { r.id.clone() };
                    let facts = facts.join(", ");
                    format!(
                        "{id} {}  ({facts})\n    {}: {}\n",
                        r.version, r.name, r.summary
                    )
                })
                .collect()
        }
        Command::Pantry { command } => look_after(&paths, command)?,
        Command::Publish {
            dir,
            allow_private,
            local,
        } => {
            let ready = shelve::ready(&paths, &dir, Identity::current(), local)?;
            let findings: Vec<_> = ready.findings.iter().map(ToString::to_string).collect();
            if !findings.is_empty() {
                print!(
                    "{}",
                    plain(&list("Looks private, and is public now", &findings))
                );
                if !allow_private {
                    return Err(Error::new(
                        "change these first, or add --allow-private if they are fine to share. What was pushed stays in the repository's history",
                    ));
                }
            }
            let to = pantry::pantries(&paths)?;
            let to: Vec<_> = to.iter().map(|p| p.address.clone()).collect();
            format!(
                "{0} is ready. Nothing was sent.\n{1}\nPut this in {2}:\n\n{3}\nThen open a pull request for it. Do the same with each new version, after pushing it.\n{4}",
                ready.id,
                list("Not text, so look at these yourself", &ready.unread),
                ready.file,
                ready.text,
                list("The pantry is at", &to),
            )
        }
        Command::New {
            name,
            from,
            no_login_entry,
            choices,
        } => {
            let made = match from {
                Some(from) => starter::copy(&store, &store.find(&from)?, &name)?,
                None => starter::create(&store, &choices.plan(name))?,
            };
            let id = made.env.id();
            print!(
                "Made {id}. Change its files here:\n  {}\n{}See what it needs with `donburi packages {id}`\n",
                made.env.dir.join("live").display(),
                list("To know", &made.notes)
            );
            if no_login_entry {
                format!("To work on it, start it with `donburi session {id}`\n")
            } else {
                println!("Adding it to the login screen");
                let notes = login::add(&paths, Some(&made.env), &this()?, Ask::Terminal)
                    .map_err(|e| {
                        Error::new(format!(
                            "{e}\n{id} is made, but not on the login screen yet. `donburi login-entry {id}` tries again"
                        ))
                    })?;
                format!(
                    "Log out, and choose {} on the login screen to work on it\n{}{}",
                    made.env.manifest.package.name,
                    list("To know", &notes),
                    self_starting(&made.env, &paths)
                )
            }
        }
        Command::Create { name, compositor } => {
            let id = if name.contains('/') {
                name
            } else {
                format!("local/{name}")
            };
            let made = convert::capture(
                &paths,
                &Options {
                    id: Some(id),
                    compositor,
                    origin: None,
                },
            )?;
            let env = store.import(made.folder.path())?;
            let live = env.dir.join("live");
            format!(
                "Made {0} from a copy of your files:\n  {1}\n{2}Try it with `donburi session {0}`, or share it with `donburi export {0}`\n",
                env.id(),
                live.display(),
                list("To know", &made.notes)
            )
        }
        Command::Export {
            name,
            output,
            folder,
            yes,
            allow_private,
            keep_choices,
        } => {
            let env = store.find(&name)?;
            let draft = export::draft(&store, &env, Identity::current(), keep_choices)?;
            print!("{}", plain(&describe_draft(&draft)));
            if env.manifest.package.license.is_none() {
                println!(
                    "No licence is set, so others may not reuse it. If it is not all yours, ask its author first"
                );
            }
            if !draft.search.findings.is_empty() && !allow_private {
                return Err(Error::new(format!(
                    "nothing was written, because of what looks private above. Change it in {}, or add --allow-private if it is fine to share",
                    env.dir.join("live").display()
                )));
            }
            if let Some(folder) = folder {
                if !yes {
                    confirm("Write it? Once it is public, anyone can read all of this.")?;
                }
                let extra = draft.write_folder(&folder)?;
                return Ok(format!(
                    "Wrote {0}\n{1}When it is committed and pushed: donburi publish {0}\n",
                    folder.display(),
                    list(
                        "Not from the environment, so remove these if they are old",
                        &extra
                    )
                ));
            }
            let package = &env.manifest.package;
            let output = output.unwrap_or_else(|| {
                format!("{}-{}.rice", package.id.replace('/', "-"), package.version).into()
            });
            if output.exists() {
                return Err(Error::new(format!("{} already exists", output.display())));
            }
            if !yes {
                confirm("Write it? Anyone you give it to can read all of this.")?;
            }
            draft.write(&output)?;
            format!("Wrote {}\n", output.display())
        }
        Command::Packages { name } => {
            let env = store.find(&name)?;
            let distro = packages::distro()
                .ok_or_else(|| Error::new("Donburi does not know this distribution's packages"))?;
            let needs = packages::needs(&env, distro)?;
            let lines = |needs: &[packages::Need]| -> Vec<String> {
                let known = |n: &packages::Need| {
                    if n.packages.is_some() {
                        ""
                    } else {
                        " (no package known here)"
                    }
                };
                needs
                    .iter()
                    .map(|n| format!("{}{}: {}", n.name, known(n), n.reason))
                    .collect()
            };
            let commands = needs.commands(distro);
            let missing = list("Not installed", &lines(&needs.missing));
            let missing = if missing.is_empty() {
                "Every program Donburi knows is installed\n".into()
            } else {
                missing
            };
            format!(
                "{missing}{}{}{}{}{}",
                list("Also needed", &lines(&needs.unknown)),
                list("To install, run", &commands),
                if distro == donburi_core::common::Distro::Alpine && !commands.is_empty() {
                    "If apk cannot find one, it may be only in Alpine's edge/testing repository\n"
                } else {
                    ""
                },
                list(
                    "Donburi does not know what these need, so check them yourself",
                    &needs.others
                ),
                self_starting(&env, &paths)
            )
        }
        Command::Switch { name, dry_run } => {
            let env = store.find(&name)?;
            let to = Desktop::Environment(env.id().into());
            let mut switcher = open()?;
            if dry_run {
                let changes = switcher.plan(&to)?;
                if changes.is_empty() {
                    return Ok("Nothing would change\n".into());
                }
                return Ok(changes.iter().map(describe).collect());
            }
            switcher.switch(&to)?;
            linked(&to)
        }
        Command::Off => {
            open()?.switch(&Desktop::Original)?;
            linked(&Desktop::Original)
        }
        Command::Rollback => linked(&open()?.rollback()?),
        Command::Session { name } => {
            let name = name.or_else(|| session::last(&paths)).ok_or_else(|| {
                Error::new("say which environment to run: `donburi session <name>`")
            })?;
            session::run(&store, &store.find(&name)?, &this()?)?;
            String::new()
        }
        Command::SessionStarted => {
            let id = std::env::var(session::VARIABLE)
                .map_err(|_| Error::new("this is only for use inside a Donburi session"))?;
            session::started(&store, &id)?;
            String::new()
        }
        Command::LoginEntry {
            name,
            remove,
            print,
        } => {
            let env = name.map(|n| store.find(&n)).transpose()?;
            let (env, donburi) = (env.as_ref(), this()?);
            let title = env.map_or("Donburi", |e| &e.manifest.package.name);
            let care = || env.map(|e| self_starting(e, &paths)).unwrap_or_default();
            if remove && print {
                format!("{}\n", login::removal(&paths, env, &donburi)?)
            } else if remove {
                if login::remove(&paths, env, &donburi, Ask::Terminal)? {
                    format!("{title} is no longer on the login screen\n")
                } else {
                    format!("{title} was not on the login screen\n")
                }
            } else if print {
                let commands = login::commands(&paths, env, &donburi)?;
                format!("{}\n{}", commands.join("\n"), care())
            } else {
                let notes = login::add(&paths, env, &donburi, Ask::Terminal)?;
                format!(
                    "{title} is on the login screen. Log out, and choose it from the sessions\n{}{}",
                    list("To know", &notes),
                    care()
                )
            }
        }
        Command::Recover => match session::recover(&store)? {
            true => linked(&switch::status(&paths)?.current),
            false => "Nothing needs recovering\n".into(),
        },
        Command::Enable { component, env } => set_enabled(&paths, &store, &component, env, true)?,
        Command::Disable { component, env } => set_enabled(&paths, &store, &component, env, false)?,
        Command::Update { name: None, .. } => {
            let envs = store.list()?;
            for problem in pantry::refresh(&paths, Duration::ZERO)? {
                eprintln!("{}", plain(&problem));
            }
            let news = pantry::news(&paths, &envs)?;
            let lines: Vec<_> = news
                .iter()
                .map(|(id, n)| format!("{id}: {}", n.sentence()))
                .collect();
            if lines.is_empty() {
                "Nothing is newer. This only looks at environments that came from a pantry\n".into()
            } else if news.values().any(|n| matches!(n, News::Newer(_))) {
                format!(
                    "{}To get one: donburi update <name>\n",
                    list("News", &lines)
                )
            } else {
                list("News", &lines)
            }
        }
        Command::Update {
            name: Some(name),
            undo: true,
            ..
        } => {
            let env = update::undo(&store, &store.find(&name)?)?;
            format!(
                "Went back to the earlier version of {}. Repeat this to return to the other one\n",
                env.id()
            )
        }
        Command::Update {
            name: Some(name),
            from,
            take,
            yes,
            ..
        } => {
            let env = store.find(&name)?;
            let new = update::prepare(&store, &env, from.as_deref())?;
            if new.same {
                return Ok(format!("{} is up to date\n", env.id()));
            }
            print!("{}", plain(&describe_update(&new)));
            let all = take.iter().any(|t| t == "all");
            if let Some(wrong) = take
                .iter()
                .find(|t| *t != "all" && !new.conflicts.contains(t))
            {
                return Err(Error::new(format!(
                    "`{wrong}` is not one of the files that you both changed"
                )));
            }
            if !yes {
                confirm("Update it?")?;
            }
            let take = if all { new.conflicts.clone() } else { take };
            let env = update::apply(&store, &new, &take.into_iter().collect())?;
            let folder = env.dir.join("conflicts");
            let left = if folder.is_dir() {
                format!(
                    "The new versions of files where yours was kept are in {}\n",
                    folder.display()
                )
            } else {
                String::new()
            };
            format!(
                "Updated {0}\n{left}To go back: donburi update {0} --undo\n",
                env.id()
            )
        }
        Command::Details { name, change } => {
            let env = store.find(&name)?;
            let old = Details::of(&env);
            let words = |new: Option<String>, old: &Vec<String>| {
                new.map_or_else(|| old.clone(), |t| details::split(&t))
            };
            let new = Details {
                name: change.title.unwrap_or(old.name.clone()),
                version: change.release.unwrap_or(old.version.clone()),
                summary: change.summary.unwrap_or(old.summary.clone()),
                authors: words(change.authors, &old.authors),
                license: change.license.unwrap_or(old.license.clone()),
                tags: words(change.tags, &old.tags),
                homepage: change.homepage.unwrap_or(old.homepage.clone()),
                repository: change.repository.unwrap_or(old.repository.clone()),
            };
            if new == old {
                describe_details(&env)
            } else {
                describe_details(&details::save(&store, &env, &new, &[])?)
            }
        }
        Command::Screenshot {
            name,
            remove: Some(file),
            ..
        } => describe_details(&details::remove_picture(
            &store,
            &store.find(&name)?,
            &file,
        )?),
        Command::Screenshot {
            name,
            file: Some(file),
            alt,
            ..
        } => describe_details(&details::add_picture(
            &store,
            &store.find(&name)?,
            &file,
            &alt,
        )?),
        Command::Screenshot {
            name, alt, delay, ..
        } => {
            let env = store.find(&name)?;
            let current = switch::status(&paths)?.current;
            let used = matches!(&current, Desktop::Environment(id) | Desktop::Session(id) if id == env.id());
            if !used {
                return Err(Error::new(format!(
                    "`{}` is not in use, so the picture would show another desktop. Start it first, or add a picture you have with --file",
                    env.id()
                )));
            }
            println!("Taking the picture in {delay} seconds. Hide anything private");
            std::thread::sleep(std::time::Duration::from_secs(delay));
            describe_details(&photo::add(&store, &env, &alt)?)
        }
        Command::Launcher { remove: true } => if details::remove_launcher(&paths)? {
            "Donburi is no longer in your app launcher\n"
        } else {
            "Donburi was not in your app launcher\n"
        }
        .into(),
        Command::Launcher { remove: false } => {
            let window = this()?.with_file_name("donburi-gui");
            if !window.is_file() {
                return Err(Error::new(format!("{} is not there", window.display())));
            }
            let entry = details::add_launcher(&paths, &window)?;
            format!(
                "Made {}\nIt opens {}. Run this again if you move it\n",
                entry.display(),
                window.display()
            )
        }
        Command::Isolate { name, undo: false } => {
            let env = store.find(&name)?;
            let stopped = activation::isolate(&store, &env)?;
            let lines: Vec<_> = activation::self_starters(&env, &paths)
                .iter()
                .map(activation::SelfStarter::sentence)
                .collect();
            if stopped.is_empty() && lines.is_empty() {
                "None of its programs start by themselves\n".into()
            } else {
                let undo = format!("To undo this: donburi isolate {} --undo\n", env.id());
                let undo = if stopped.is_empty() { "" } else { &undo };
                format!("{}{undo}", list("On your normal desktop", &lines))
            }
        }
        Command::Isolate { name, undo: true } => {
            if activation::allow(&store, &store.find(&name)?)? {
                "Its programs can start by themselves again\n".into()
            } else {
                "Donburi had not stopped any of its programs\n".into()
            }
        }
        Command::Remove {
            name,
            yes,
            keep_login_entry,
        } => {
            let env = store.find(&name)?;
            if !yes {
                return Err(remove_warning(env.id(), &env.dir));
            }
            let mut switcher = open()?;
            switcher.may_remove(&env)?;
            if !keep_login_entry {
                login::remove(&paths, Some(&env), &this()?, Ask::Terminal)?;
            }
            switcher.remove(&env)?;
            format!("Removed {}\n", env.id())
        }
        Command::Check { .. }
        | Command::Docs { .. }
        | Command::Schema { .. }
        | Command::Adapters { .. } => {
            unreachable!("handled by main")
        }
    })
}

const NO_PANTRY: &str =
    "there is no pantry to look in yet. Add one with `donburi pantry add <name> <address>`";

fn look_after(paths: &Paths, command: PantryCommand) -> Result<String, Error> {
    let rices = |n: usize| format!("{n} {}", if n == 1 { "rice" } else { "rices" });
    let count = |p: &pantry::Pantry| -> Result<String, Error> {
        Ok(rices(p.catalog(paths)?.map_or(0, |c| c.rices.len())))
    };
    Ok(match command {
        PantryCommand::List => {
            let all = pantry::pantries(paths)?;
            if all.is_empty() {
                return Err(Error::new(NO_PANTRY));
            }
            let mut out = String::new();
            for p in &all {
                out += &format!("{}  {}  {}\n", p.name, count(p)?, p.address);
            }
            out
        }
        PantryCommand::Add { name, address } => {
            let new = pantry::add(paths, &name, &address)?;
            format!("Added {}, with {}\n", new.name, count(&new)?)
        }
        PantryCommand::Remove { name } => {
            pantry::remove(paths, &name)?;
            format!("Donburi no longer looks in {name}\n")
        }
        PantryCommand::Refresh => {
            let problems = pantry::refresh(paths, Duration::ZERO)?;
            if !problems.is_empty() {
                return Err(Error::new(problems.join("\n")));
            }
            "Every pantry is up to date\n".into()
        }
        PantryCommand::Build {
            dir,
            out,
            previous,
            all,
            local,
        } => {
            let options = shelve::Options {
                previous,
                all,
                local,
            };
            let built = shelve::build(&dir, &out, &options)?;
            format!(
                "Made {} with {}\n{}",
                out.display(),
                rices(built.rices),
                list("Need a look", &built.trouble)
            )
        }
        PantryCommand::Check { .. } => unreachable!("handled by main"),
    })
}

/// Package text can come from anyone, so it must not be able to control the terminal.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

fn confirm(question: &str) -> Result<(), Error> {
    if !std::io::stdin().is_terminal() {
        return Err(Error::new(
            "this needs an answer. Add --yes to go ahead without being asked",
        ));
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    if ["y", "yes"].contains(&answer.trim().to_lowercase().as_str()) {
        return Ok(());
    }
    Err(Error::new("stopped. Nothing was changed"))
}

/// A heading with indented lines, or nothing if there are none.
fn list(title: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    format!(
        "{title}:\n{}",
        lines.iter().map(|l| format!("  {l}\n")).collect::<String>()
    )
}

fn describe_package(m: &Manifest, r: &Review, notes: &[String]) -> String {
    let p = &m.package;
    let parts: Vec<_> = r
        .components
        .iter()
        .map(|(name, how)| format!("{name}: {how}"))
        .collect();
    format!(
        "{} {} by {}\n{}\nCompositor: {}\n{}{}{}{}{}",
        p.name,
        p.version,
        p.authors.join(", "),
        p.summary,
        m.environment.compositor,
        list("Programs", &parts),
        list(
            "Seems to be started by the compositor's config",
            &r.autostart
        ),
        list("Scripts it contains", &r.scripts),
        list("Warnings", &r.warnings),
        list("To know", notes),
    )
}

fn describe_details(env: &Env) -> String {
    let p = &env.manifest.package;
    let none = || "(none)".to_owned();
    let words = |w: &Vec<String>| if w.is_empty() { none() } else { w.join(", ") };
    let pictures: Vec<_> = p
        .previews
        .iter()
        .map(|p| format!("{}: {}", p.file, p.alt))
        .collect();
    format!(
        "Name: {}\nVersion: {}\nSummary: {}\nAuthors: {}\nLicence: {}\nTags: {}\nHomepage: {}\nSource: {}\n{}{}",
        p.name,
        p.version,
        p.summary,
        words(&p.authors),
        p.license.clone().unwrap_or_else(none),
        words(&p.tags),
        p.homepage.clone().unwrap_or_else(none),
        p.repository.clone().unwrap_or_else(none),
        list("Pictures", &pictures),
        list("Needed to publish", &details::missing(env)),
    )
}

fn describe_update(u: &Update) -> String {
    format!(
        "{}\n{}{}{}{}{}{}{}{}",
        u.title(),
        list("New or changed things that run", &u.runs),
        list("New files", &u.added),
        list("Changed files", &u.changed),
        list("Removed files", &u.removed),
        list("Your changes and theirs are put together in", &u.merged),
        list(
            "You both changed these. Yours stay, unless you use --take",
            &u.conflicts
        ),
        list("Yours, and left alone", &u.kept),
        list("To know", &u.notes),
    )
}

fn describe_draft(d: &Draft) -> String {
    let files: Vec<_> = d
        .files
        .iter()
        .map(|(name, size)| format!("{name} ({size} bytes)"))
        .collect();
    let findings: Vec<_> = d.search.findings.iter().map(ToString::to_string).collect();
    format!(
        "{}{}{}{}{}",
        list("It will contain", &files),
        list("Left out", &d.left_out),
        list("Metadata removed from", &d.cleaned),
        list("Not text, so look at these yourself", &d.search.unread),
        list("Looks private", &findings),
    )
}

/// Programs that could take a job on the user's normal desktop, and what to do about it.
fn self_starting(env: &Env, paths: &Paths) -> String {
    let found = activation::self_starters(env, paths);
    let lines: Vec<_> = found
        .iter()
        .filter(|s| !matches!(s.state, State::Stopped { .. }))
        .map(activation::SelfStarter::sentence)
        .collect();
    let now = found.iter().any(|s| matches!(s.state, State::Free(_)));
    let later = found.iter().any(|s| s.state == State::NotInstalled);
    let when = match (now, later) {
        (true, _) => "To stop that, run",
        (false, true) => "To stop that, run this after installing",
        (false, false) => return list("Take care", &lines),
    };
    format!(
        "{}{when}:\n  donburi isolate {}\n",
        list("Take care", &lines),
        env.id()
    )
}

fn this() -> Result<PathBuf, Error> {
    std::env::current_exe().map_err(|e| Error::new(format!("cannot find Donburi itself: {e}")))
}

fn remove_warning(id: &str, dir: &std::path::Path) -> Error {
    Error::new(format!(
        "this deletes {id} from {}, with any changes you made to it. Add --yes to confirm",
        dir.display()
    ))
}

fn set_enabled(
    paths: &Paths,
    store: &Store,
    component: &str,
    env: Option<String>,
    on: bool,
) -> Result<String, Error> {
    let env = match (env, switch::status(paths)?.current) {
        (Some(name), _) => store.find(&name)?,
        (None, Desktop::Environment(id) | Desktop::Session(id)) => store.find(&id)?,
        (None, Desktop::Original) => {
            return Err(Error::new(
                "no environment is in use. Say which one with --env <name>",
            ));
        }
    };
    Switcher::open(store.clone())?.set_enabled(&env, component, on)?;
    let word = if on { "on" } else { "off" };
    Ok(format!("{component} is {word} in {}\n", env.id()))
}

fn status(paths: &Paths, store: &Store) -> Result<String, Error> {
    let status = switch::status(paths)?;
    let mut out = format!("In use: {}\n", name(&status.current));
    if let Some(previous) = &status.previous {
        out += &format!("Before that: {}\n", name(previous));
    }
    if let Desktop::Environment(id) | Desktop::Session(id) = &status.current {
        let env = store.find(id)?;
        for component in env.manifest.components.keys() {
            out += &format!(
                "  {component}: {}\n",
                if env.is_enabled(component) {
                    "on"
                } else {
                    "off"
                }
            );
        }
    }
    for path in &status.replaced {
        out += &format!("Changed by another program: {}\n", path.display());
    }
    if status.interrupted {
        out += "The last switch or session was interrupted. Run `donburi recover`\n";
    }
    Ok(out)
}

fn name(desktop: &Desktop) -> &str {
    match desktop {
        Desktop::Original => "your own files",
        Desktop::Environment(id) | Desktop::Session(id) => id,
    }
}

fn linked(desktop: &Desktop) -> String {
    format!(
        "Now using {}. Programs that are running may need a restart, or log out and in\n",
        name(desktop)
    )
}

fn describe(change: &Change) -> String {
    match change {
        Change::Restore(path) => format!("unlink   {}\n", path.display()),
        Change::Repoint(path) => format!("repoint  {}\n", path.display()),
        Change::Link {
            target,
            moves_original: false,
        } => format!("link     {}\n", target.display()),
        Change::Link {
            target,
            moves_original: true,
        } => {
            format!(
                "link     {} (yours is kept, and returns later)\n",
                target.display()
            )
        }
    }
}
