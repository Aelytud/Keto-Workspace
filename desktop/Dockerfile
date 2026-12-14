# Keto desktop: the linuxserver webtop (Debian, XFCE, Selkies) with a calm dark look.
# The settings are defaults: a start script copies them into /config once per home, so a
# persistent desktop keeps what its user changes afterwards.
FROM lscr.io/linuxserver/webtop:debian-xfce

# Each package on its own so a missing one never breaks the image; the defaults then fall back.
RUN apt-get update \
 && for p in arc-theme papirus-icon-theme fonts-inter fonts-jetbrains-mono xfce4-whiskermenu-plugin; do \
      apt-get install -y --no-install-recommends "$p" || echo "keto-desktop: skipped $p"; \
    done \
 && rm -rf /var/lib/apt/lists/*

COPY keto-wallpaper.png /usr/share/backgrounds/keto/keto-wallpaper.png
COPY xfce/ /usr/share/keto-desktop/xfce/
COPY bin/keto-desktop-session /usr/local/bin/keto-desktop-session
COPY bin/keto-desktop.desktop /etc/xdg/autostart/keto-desktop.desktop
COPY bin/50-keto-desktop.sh /custom-cont-init.d/50-keto-desktop.sh
RUN chmod 0755 /usr/local/bin/keto-desktop-session /custom-cont-init.d/50-keto-desktop.sh
