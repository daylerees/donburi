# Real compositors for tests/sessions/run. Nothing here touches the desktop of whoever runs it.
FROM archlinux:latest
RUN sed -i 's/^#\?DisableSandbox.*//; s/^\[options\]/[options]\nDisableSandbox/' /etc/pacman.conf \
 && pacman -Syu --noconfirm --needed sway niri hyprland waybar mako fuzzel kitty dconf dbus grim \
    libnotify mesa procps-ng ttf-jetbrains-mono jq \
 && pacman -Scc --noconfirm && useradd -m tester
