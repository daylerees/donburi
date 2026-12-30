use std::{io::Write, path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand, ValueEnum};
use donburi_core::{adapter, check, docs};

/// Switch, build and share complete Linux desktop environments.
///
/// This early version checks packages and documents their format. It cannot switch yet.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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
