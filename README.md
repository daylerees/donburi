# Donburi

Switch, build and share complete Linux desktop environments.

**Early development.** Donburi runs environments as their own login sessions on Hyprland, niri
and Sway. It does not yet install programs, change environment without logging out, or export.
See [PLAN.md](PLAN.md).

```sh
cargo run -- check examples/quiet-forest   # check a package
cargo run -- docs                          # everything needed to write one, also for LLMs
cargo run -- adapters niri                 # what Donburi knows about a program
cargo run -- schema manifest               # JSON Schema for editors
```

## Sessions

Each environment is its own desktop on the login screen. Your normal desktop is left alone.

```sh
donburi import examples/quiet-forest   # copy it into Donburi; links and runs nothing
donburi login-entry quiet-forest       # make a login screen entry, and say how to install it
donburi session quiet-forest           # or start it from a console
donburi disable waybar                 # turn one component off
donburi recover                        # put everything right after a crash
```

The compositor and its components are pointed at the environment's own config. Files are linked
into your home folder only when a program cannot be pointed elsewhere, or when the environment
refers to them by their usual path, and only until you log out. The look of apps (light or dark,
themes, fonts, cursor) is set for the session and then returned.

`donburi switch` instead links every file until you run `donburi off` or `donburi rollback`, for
use with a compositor you start yourself.

Your own files are never deleted. While a link has a file's place, the file waits beside it as
`.<name>.donburi-original`. Your edits to an environment are kept in
`~/.local/share/donburi/envs/<id>/live`, settings for this computer in `local` next to it, and
component logs in `~/.local/state/donburi/logs`.

## Tests

```sh
cargo test           # includes a crash at every step of a switch and of a session
tests/sessions/run   # real Sway, niri and Hyprland in Docker; needs a GPU render node
```

- [Building a package](docs/AUTHORING.md)
- [`donburi.toml` reference](docs/reference/manifest.md)
- [Adapter reference](docs/reference/adapter.md)

The references and `schema/` are generated. After changing a format, run
`UPDATE_DOCS=1 cargo test`.
