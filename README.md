# Donburi

Switch, build and share complete Linux desktop environments.

**Early development.** Donburi can check, import and switch packages by linking their config
files. It does not yet install, start or stop programs, or apply themes. See [PLAN.md](PLAN.md).

```sh
cargo run -- check examples/quiet-forest   # check a package
cargo run -- docs                          # everything needed to write one, also for LLMs
cargo run -- adapters niri                 # what Donburi knows about a program
cargo run -- schema manifest               # JSON Schema for editors
```

Switching:

```sh
donburi import examples/quiet-forest   # copy it into Donburi; links and runs nothing
donburi switch quiet-forest --dry-run  # see which files would be linked
donburi switch quiet-forest
donburi disable kitty                  # turn one component off
donburi rollback                       # back to what was in use before
donburi off                            # back to your own files
```

Your own files are never deleted. While a link has a file's place, the file waits beside it as
`.<name>.donburi-original`. If a switch is cut short, `donburi recover` puts everything back.
Your edits to an environment are kept in `~/.local/share/donburi/envs/<id>/live`, and settings
for this computer in `local` next to it.

- [Building a package](docs/AUTHORING.md)
- [`donburi.toml` reference](docs/reference/manifest.md)
- [Adapter reference](docs/reference/adapter.md)

The references and `schema/` are generated. After changing a format, run
`UPDATE_DOCS=1 cargo test`.
