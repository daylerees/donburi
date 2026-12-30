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
- **Environments are kept apart**, one folder each, and switched in with links in `~/.config`.
  Many rices hard-code that path, so changing `XDG_CONFIG_HOME` would break them.
- **Every switch can be undone.** Files in the way are renamed beside themselves, never deleted,
  and each link is recorded before it is made. Tests interrupt a switch at every step.
- **Imported code is not trusted.** Show autostart commands and packages first. Never run bundled
  install scripts. Block paths that lead outside the package.
- **Computer-specific settings stay local** and are never exported. Export ends with a review.
- **Documentation comes from the code** that reads the files, so it stays correct for people and LLMs.
- **Ready for a marketplace.** Permanent ids, versions, licences and credits from format 1.

## Order of work

1. **Formats and core**
   - [x] Package and adapter formats, checker, generated docs and schemas
   - [x] First twelve adapters
   - [x] Storage, linking, backup, rollback, recovery after a crash
   - [x] Turning components on and off (links only; starting and stopping comes with step 2)
2. **Switching** within one compositor: Hyprland, niri and Sway, with Quickshell and Waybar
3. **Import and export**: `.rice` archives with checksums, plain folders, git, Stow, chezmoi and
   yadm layouts, privacy scan and review, installing packages, containers per distribution
4. **Login entry** and switching between compositors, adding Umbriel and i3
5. **GUI** in iced
6. **More adapters**, then window managers built from source
7. **Full desktops** (Plasma, GNOME, COSMIC, Xfce), system-wide parts, Nix
8. **Marketplace**: public index, publishing, signatures, reports and takedowns

## Known hard parts

- Switching compositor ends the session, so open apps close.
- Plasma and GNOME mix appearance with personal settings and need capture key by key.
- NixOS and Home Manager own their config files. Detect them and never overwrite.
- Programs can also start from compositor configs, systemd and D-Bus. Turning one off must cover
  all three.
- Hyprland 0.57 ignores `hyprland.conf` without an error. Warn when a rice needs an older version.
