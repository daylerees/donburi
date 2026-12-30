# The programs that adapters describe, on top of the image from tests/sessions.
FROM donburi-sessions
RUN pacman -Syu --noconfirm --needed rofi wofi dunst swaync fnott hyprlock swaylock gtklock hypridle swayidle \
    hyprpaper swaybg awww wpaperd ironbar gammastep hyprsunset swayosd cliphist copyq hyprpolkitagent \
    polkit-gnome lxqt-policykit alacritty foot ghostty wezterm cava btop yazi noctalia quickshell \
    umbriel mangowm labwc wlr-randr i3-wm polybar picom feh maim xorg-server-xvfb xorg-xinit xorg-xsetroot \
 && pacman -Scc --noconfirm
