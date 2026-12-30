# A computer with sudo and polkit, where `tester` is an administrator with a password.
FROM donburi-startup
RUN pacman -Sy --noconfirm --needed sudo polkit >/dev/null && usermod -aG wheel tester \
 && echo 'tester:right one' | chpasswd && useradd -m guest && echo 'guest:guest' | chpasswd \
 && echo '%wheel ALL=(ALL:ALL) ALL' >/etc/sudoers.d/wheel
