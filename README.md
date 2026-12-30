# Donburi

Switch, build and share complete Linux desktop environments.

**Early development.** Donburi runs environments as their own login sessions on Hyprland, niri,
Sway, Umbriel, Mango, labwc and i3, and imports and exports them. It does not yet install programs
by itself, or change environment without logging out.
See [PLAN.md](PLAN.md).

```sh
cargo run -p donburi -- check examples/quiet-forest   # check a package
cargo run -p donburi -- docs                          # everything needed to write one, also for LLMs
cargo run -p donburi-gui                              # the window
cargo run -p donburi -- adapters niri                 # what Donburi knows about a program
cargo run -p donburi -- schema manifest               # JSON Schema for editors
```

`cargo run -p donburi -- launcher` adds the window to your app launcher.

## Making your own

```sh
donburi new "Quiet Forest"                         # sensible choices, with programs you have
donburi new "Loud Forest" --compositor sway --shell quickshell --colors nord --corners 0
donburi new "sam/My Nori" --from donburi-nori      # your own version of a rice you have
```

Each new rice gets its own entry on the login screen, which needs your password. Log out, choose
it, and work on it from inside: niri, Hyprland and Umbriel show changes as you save, the others
after Super+Shift+C, and Waybar's style as you save. `--no-login-entry` leaves the login screen alone.

Or press New rice in the window, which draws the desktop while you choose. You pick the window
manager (niri, Hyprland, Sway, Umbriel, Mango, labwc or i3), shell (Waybar, Quickshell, Noctalia,
Ironbar or Polybar), launcher, notifications, terminal, colours, corners, gaps, font and wallpaper, and
get a complete desktop with every file yours to change. `donburi new --help` lists the choices.
`--from` takes your changes along and leaves the first one as it is.

## Sharing

```sh
donburi details quiet-forest --title "Loud Forest" --license MIT   # what people see
donburi screenshot quiet-forest        # a picture of it, while it is in use
donburi update quiet-forest            # a newer version, keeping your own changes; --undo goes back
donburi export quiet-forest            # a .rice file, after a search for private things
```

## The pantry

A pantry is a public git repository that lists rices. The rices stay in their authors' own
repositories. Donburi looks in [donburi-pantry](https://github.com/daylerees/donburi-pantry), and
`donburi pantry add` gives it more.

```sh
donburi search green dark              # or Pantry in the window
donburi import sam/quiet-forest
donburi update                         # which ones have a newer version
donburi publish                        # check your own rice, and get its entry ready
```

See [how it works](docs/PANTRY.md). `pantry/` holds everything needed to start one.

## Sessions

Each environment is its own desktop on the login screen. Your normal desktop is left alone.
Adding or removing one needs your password, which your desktop or `sudo` asks for. Donburi never
keeps it.

```sh
donburi import examples/quiet-forest   # copy it into Donburi; links and runs nothing
donburi login-entry quiet-forest       # add it to the login screen; --remove takes it off
donburi session quiet-forest           # or start it from a console
donburi disable waybar                 # turn one component off
donburi isolate quiet-forest           # keep its programs from starting on your normal desktop
donburi recover                        # put everything right after a crash
```

Some programs, such as mako, dunst and SwayNotificationCenter, tell the system that they can show
notifications. Once installed, they may start by themselves on every desktop, and get in the way of
the one you normally use. Donburi tells you when an environment has one, and `isolate` stops it.
Programs that you seem to use yourself are left alone. `isolate --undo` and `remove` undo it.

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

## Sharing

```sh
donburi import forest.rice                         # a package someone made
donburi import https://example.com/them/dotfiles   # or plain dotfiles, from git or a folder
donburi packages forest                            # what it needs, and how to install that here
donburi create mine                                # copy the desktop you use now
donburi export mine                                # make a .rice file to share
```

**Importing** shows what a package would run before you accept it, and runs none of it. Rices
are programs: once you start one, it can do anything you can. Only use ones you trust.

Plain dotfiles are turned into a package. Donburi understands ordinary, Stow, yadm and chezmoi
layouts, and lists what it had to guess or leave out.

**Exporting** shows every file it will contain. It leaves out backups, caches and settings for
this computer, turns paths in your home folder into placeholders, and removes metadata from
pictures. If it finds names, addresses, keys or places, it stops. It cannot catch everything, so
read the list, and look at your pictures.

## Tests

```sh
cargo test           # includes crashes at every step, and hostile archives and repositories
tests/sessions/run   # real Sway, niri and Hyprland in Docker; needs a GPU render node
tests/starters/run   # makes new rices, and runs them with their programs open
tests/startup/run    # real systemd and D-Bus: programs start only where they should
tests/login/run      # real sudo and polkit: only the right password changes the login screen
tests/programs/run   # starts known programs the way their adapters say, in the same way
tests/packages/run   # asks seven distributions whether the package names exist
```

The window's tests press its real buttons. If it looks broken on your graphics driver, start it with
`ICED_BACKEND=tiny-skia` to draw without the graphics card.

- [Building a package](docs/AUTHORING.md)
- [`donburi.toml` reference](docs/reference/manifest.md)
- [Adapter reference](docs/reference/adapter.md)
- [Pantry reference](docs/reference/pantry.md)

The references and `schema/` are generated. After changing a format, run
`UPDATE_DOCS=1 cargo test`.

## Licence

[MIT](LICENSE)
