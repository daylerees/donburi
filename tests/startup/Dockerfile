# A computer with systemd and user logins, on top of the image from tests/sessions.
FROM donburi-sessions
RUN mkdir -p /var/lib/systemd/linger && touch /var/lib/systemd/linger/tester \
 && systemctl mask systemd-udevd.service systemd-udev-trigger.service getty.target console-getty.service \
    systemd-logind-varlink.socket systemd-networkd.service systemd-resolved.service 2>/dev/null; true
STOPSIGNAL SIGRTMIN+3
CMD ["/usr/lib/systemd/systemd"]
