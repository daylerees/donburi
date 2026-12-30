use std::{io::Write, path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand, ValueEnum};
use donburi_core::{
    adapter, check, docs, session,
    store::{Error, Paths, Store},
    switch::{self, Change, Desktop, Switcher},
};

/// Switch, build and share complete Linux desktop environments.
///
/// This early version links config files. It does not install, start or stop programs yet.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List imported environments
    List,
    /// Show what is in use, and any problems
    Status,
    /// Import a package folder. Links and runs nothing
    Import { dir: PathBuf },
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
    /// Make a login screen entry, for one environment or for the one used last
    LoginEntry { name: Option<String> },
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
    /// Delete an environment, with your changes to it
    Remove {
        name: String,
        /// Confirm that it should be deleted
        #[arg(long)]
        yes: bool,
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
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Manifest,
    Adapter,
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
        command => match manage(command) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("error: {e}");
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
            envs.iter()
                .map(|e| {
                    let mark = if current == Desktop::Environment(e.id().into()) {
                        "*"
                    } else {
                        " "
                    };
                    let p = &e.manifest.package;
                    format!("{mark} {} {}  {}\n", p.id, p.version, p.summary)
                })
                .collect()
        }
        Command::Status => status(&paths, &store)?,
        Command::Import { dir } => {
            let env = store.import(&dir)?;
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
                "Imported {}. Nothing is linked yet.\n{local}Use it with `donburi switch {0}`\n",
                env.id()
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
        Command::LoginEntry { name } => {
            let env = name.map(|n| store.find(&n)).transpose()?;
            let entry = session::login_entry(&paths, env.as_ref(), &this()?)?;
            format!(
                "Made {}\nTo add it to the login screen, run:\n  {}\n",
                entry.file.display(),
                entry.commands.join("\n  ")
            )
        }
        Command::Recover => match session::recover(&store)? {
            true => linked(&switch::status(&paths)?.current),
            false => "Nothing needs recovering\n".into(),
        },
        Command::Enable { component, env } => set_enabled(&paths, &store, &component, env, true)?,
        Command::Disable { component, env } => set_enabled(&paths, &store, &component, env, false)?,
        Command::Remove { name, yes } => {
            let env = store.find(&name)?;
            if !yes {
                return Err(remove_warning(env.id(), &env.dir));
            }
            open()?.remove(&env)?;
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
