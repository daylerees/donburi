# Donburi plan

Donburi switches, builds and shares complete Linux desktop environments ("rices"). One Rust
library sits under a CLI and an iced GUI.

## Decisions

- **Wide support.** Wayland and X11, any mainstream distribution, no reliance on systemd, btrfs
  or a particular login manager.
- **Programs are described by data.** Adapters are TOML files. Rust code is only for programs
  that need special handling.
- **Only what is listed runs.** Components can be turned on and off. The user's choices are kept
  apart from the package.
- **Environments are their own login sessions**, one folder each. Programs are pointed at the
  environment's config, so the user's normal desktop is left alone.
- **Links in `~/.config` are the fallback**, for programs that cannot be pointed elsewhere and
  rices that hard-code the path. They last until logout. Changing `XDG_CONFIG_HOME` for the
  session would hide the settings of browsers and other apps.
- **Every switch can be undone.** Files in the way are renamed beside themselves, never deleted,
  and each link is recorded before it is made. Tests interrupt a switch at every step.
- **Imported code is not trusted.** Show autostart commands and packages first. Never run bundled
  install scripts. Block paths that lead outside the package.
- **Computer-specific settings stay local** and are never exported. Export ends with a review.
- **Documentation comes from the code** that reads the files, so it stays correct for people and LLMs.
- **Ready for the pantry.** Permanent ids, versions, licences and credits from format 1.

## Order of work

1. **Formats and core**
   - [x] Package and adapter formats, checker, generated docs and schemas
   - [x] 58 adapters
   - [x] Storage, linking, backup, rollback, recovery after a crash
   - [x] Turning components on and off
2. **Sessions**
   - [x] `donburi session` on Hyprland, niri, Sway, Umbriel, Mango, labwc and i3, with components started and stopped
   - [x] Themes, fonts and cursors set for the session and returned after it
   - [x] Login entries, added and removed with the user's password, and recovery after a crash
   - [ ] Changing environment live during a session, or restarting into another compositor
   - [ ] Tests under systemd with a real login screen
   - [x] Stopping systemd and D-Bus from starting other desktop programs during a session
   - [x] Keeping an environment's programs off the user's normal desktop, when asked
   - [ ] Qt themes
3. **Import and export**
   - [x] `.rice` archives with checksums, folders, git, and Stow, yadm and chezmoi layouts
   - [x] Capturing the desktop in use
   - [x] Privacy search and review before export, review before import
   - [x] Install commands per distribution
   - [x] Updating an imported package while keeping the user's edits, with undo
   - [x] Saying by itself when there is a newer version in the pantry
   - [x] Containers that check package names on seven distributions
   - [ ] The same for Gentoo, Nix and the AUR
4. **More sessions**
   - [x] Umbriel, Mango and labwc
   - [x] i3, with an X server started where the login screen does not
   - [ ] Trying i3 on real screens, not only on a virtual one
   - [ ] Wayfire and River, which cannot include a file or be told to start one command
   - [ ] bspwm, Openbox, herbstluftwm, awesome, Qtile
5. **GUI** in iced
   - [x] List, details, parts on and off, programs needed, import, copy, export, login entry, use
   - [x] Starting a new rice from choices, or from one that is there, with a drawing of it
   - [x] Taking screenshots for a package, editing its name, summary and licence
   - [x] Pictures that load as they come into view, and the window in the environment's own colours
   - [ ] Changing a package's id, and crediting the one it was made from
   - [ ] Full keyboard use and screen readers, which iced does not offer yet
   - [x] Desktop entry and icon
   - [ ] Packages for distributions
6. **More adapters**, mainly compositors, then window managers built from source
7. **Full desktops** (Plasma, GNOME, COSMIC, Xfce), system-wide parts, Nix
8. **Pantry**: a list of rices that stay in their own repositories. See [how it works](docs/PANTRY.md)
   - [x] Entries, checks for reviewers, the published list, search, import by name
   - [x] Browsing in the window, news about newer versions and harmful rices
   - [x] `donburi publish`, and a pantry ready to be put online in `pantry/`
   - [x] Making it public
   - [x] First rices: Nori, Matcha, Yuzu, Sakura and Ume

## Known hard parts

- Switching compositor ends the session, so open apps close.
- Plasma and GNOME mix appearance with personal settings and need capture key by key.
- NixOS and Home Manager own their config files. Detect them and never overwrite.
- Programs can also start from compositor configs, systemd and D-Bus. Turning one off must cover
  all three.
- Hyprland 0.57 ignores `hyprland.conf` without an error. Warn when a rice needs an older version.
