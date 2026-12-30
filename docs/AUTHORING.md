# Building a Donburi package

This guide is for people and language models. `donburi docs` prints it together with every
key's reference and the list of known programs, so one command gives a model all it needs.

> **Status:** this early version checks, imports and exports packages, and runs them as login
> sessions on Hyprland, niri, Sway, Umbriel, Mango, labwc and i3. It does not yet install programs
> by itself. The format may still change before 1.0.

## What a package is

A folder with a `donburi.toml` and the config files it refers to:

```text
quiet-forest/
  donburi.toml        describes everything
  README.md           longer description
  files/<program>/    config files, one folder per program
  previews/           screenshots
  adapters/<id>.toml  only for programs Donburi does not know
```

`examples/quiet-forest` in Donburi's repository is a complete package to copy from.

## The smallest package

```toml
format = 1

[package]
id = "yourname/first"
name = "First"
version = "0.1.0"
summary = "A plain Sway desktop."
authors = ["yourname"]

[environment]
compositor = "sway"
files = [{ source = "files/sway/config", target = "{config}/sway/config" }]
```

## Steps

1. Choose one compositor and the fewest components that do the jobs wanted. Run
   `donburi adapters` for the ids Donburi knows.
2. Run `donburi adapters <id>` for each. It gives the config path, language, include syntax and
   `notes` on common mistakes. Read the notes before writing the config.
3. Write each program's config under `files/<program>/` and map it with `files`.
4. Move anything that depends on the computer into `[local]`.
5. Run `donburi check <folder>` and fix everything it prints. `--publish` also checks what a
   public listing needs.
6. Run each program's own check on its config: `commands.check` in its adapter.

## Rules

- **Only what is listed runs.** Do not add a component the desktop does not use. If a Quickshell
  shell already draws the bar and notifications, do not add Waybar and mako.
- **One program per job.** Each component `provides` jobs. Two enabled components cannot both do
  `notifications`, `launcher`, `lock`, `idle`, `wallpaper`, `osd`, `clipboard`, `polkit-agent`,
  `night-light` or `colors`. Bars, docks, terminals and widgets may be repeated.
- **Donburi starts programs, not the compositor.** Leave `exec-once`, `spawn-at-startup` and
  `exec` out of compositor configs. A program started there cannot be turned off and may run twice.
- **Optional extras** are listed with `enabled = false`.
- **Match the display system.** Wayland-only programs do not work in an X11 session such as i3.
- **Map a shared folder once.** Hyprland, hyprlock, hypridle and hyprpaper all use `{config}/hypr`.
  Map the folder in one place, and list the others as components without `files`.
- **Claim narrow paths.** Map `{config}/niri/config.kdl`, never `{config}` itself. Two maps must
  not overlap.
- **Do not guess.** Leave out package names and keys you cannot confirm.

## Do not rely on ~/.config

A package runs as its own login session, straight from Donburi's folder, so that the user's own
config stays in place. Write configs that work from any folder:

- Include neighbouring files by relative path: `include "colors.kdl"`, `@import "colors.css"`.
- Avoid writing `~/.config/...` in configs and scripts. If a file does mention such a path,
  Donburi notices and links that folder into place until logout. This works, but touches more of
  the user's files.
- Use `link = true` in a file map only when something Donburi cannot see needs the usual path,
  such as a program with the path built in.

## Two kinds of placeholder

| Where | Form | Example |
|---|---|---|
| `target` in `donburi.toml` | `{config}`, `{data}`, `{home}` | `{config}/waybar` |
| Inside config files | `@DONBURI_CONFIG@`, `@DONBURI_DATA@`, `@DONBURI_HOME@`, `@DONBURI_LOCAL@` | `include "@DONBURI_LOCAL@/machine.kdl"` |

Files using the second kind need `template = true` in their file map. Adapter commands have four
of their own: `{config-file}`, `{config-dir}`, `{name}` and `{binary}` (the installed file that
`detect.binaries` found, for programs outside `PATH`).

A component's `command` may name the package's own files by target, such as
`command = ["swaybg", "-i", "{data}/backgrounds/hills.png"]`.

## Settings that belong to the computer

Monitors, keyboard layout, location and API keys go in a local file:

```toml
[local.machine]
file = "machine.kdl"
description = "Your monitors and keyboard layout."
default = "// output \"DP-1\" { scale 1.0; }\n"
```

Include it from the config as `@DONBURI_LOCAL@/machine.kdl`. The `default` must work on any
computer, so keep examples commented out.

## Quickshell

Quickshell's jobs depend on its QML, so always say what the shell does:

```toml
[components.quickshell]
config = "my-shell"
provides = ["bar", "notifications", "launcher", "osd"]
files = [{ source = "files/quickshell/my-shell", target = "{config}/quickshell/my-shell" }]
```

## Keeping private things out

Never include names, emails, `/home/<user>` paths, hostnames, coordinates, tokens, histories or
caches. `donburi export` searches for these and removes metadata from pictures, but it cannot
read what a screenshot shows.

## Starting without files

`donburi new <name>` writes a complete, working package from a few choices, such as
`--compositor niri --shell waybar --launcher fuzzel --colors nord`. `donburi new --help` lists them.
It is usually quicker and safer to change its files than to write them from nothing. They are in the
folder it names, under `live/`, and `donburi export <name> --folder <folder>` makes a package of them.

It also adds the new environment to the login screen, which asks for the user's password. Use
`--no-login-entry` when nobody is there to type it.

`donburi new <name> --from <environment>` begins with a copy of an environment instead. Keep the
first author's name and licence.

## Starting from existing files

- `donburi import <folder or git address>` turns plain dotfiles into a package.
- `donburi create <name>` makes one from the desktop in use.

Both guess, and list what to check. Afterwards, replace `start = "compositor"` and the config line
that starts the program with Donburi starting it, and list what each shell really `provides`.

## Programs Donburi does not know

Add `adapters/<id>.toml` to the package:

```toml
format = 1

[tool]
id = "mybar"
name = "MyBar"
summary = "A small bar."
homepage = "https://example.com/mybar"
kind = "component"
provides = ["bar"]
display = "wayland"      # leave out if it also runs on X11
default-start = "session"

[detect]
binaries = ["mybar"]

[[config]]
file = "{config}/mybar/config.toml"
language = "toml"

[commands]
start = ["mybar"]
```
