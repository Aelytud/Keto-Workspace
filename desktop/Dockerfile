# Keto desktop: the linuxserver webtop (Debian, XFCE, Selkies) with a calm dark look.
# The settings are defaults: a start script copies them into /config once per home, so a
# persistent desktop keeps what its user changes afterwards.
FROM lscr.io/linuxserver/webtop:debian-xfce

# Keep the same core applications in every desktop variant. Fail the build if one is missing.
RUN apt-get update && apt-get install -y --no-install-recommends \
      chromium firefox-esr mousepad geany git curl jq ripgrep zip unzip htop \
      libreoffice-writer libreoffice-calc libreoffice-impress fonts-liberation \
      atril ristretto inkscape galculator vlc file-roller thunar-archive-plugin \
      xfce4-taskmanager xfce4-screenshooter xfce4-terminal xfce4-clipman-plugin \
      arc-theme papirus-icon-theme fonts-inter fonts-jetbrains-mono \
 && rm -rf /var/lib/apt/lists/*

# Each package on its own so a missing one never breaks the image; the defaults then fall back.
RUN apt-get update \
 && for p in bibata-cursor-theme \
             xfce4-whiskermenu-plugin xfce4-docklike-plugin xfce4-pulseaudio-plugin; do \
      apt-get install -y --no-install-recommends "$p" || echo "keto-desktop: skipped $p"; \
    done \
 && rm -rf /var/lib/apt/lists/*

COPY keto-wallpaper.png /usr/share/backgrounds/keto/keto-wallpaper.png
COPY keto-logo.png /usr/share/icons/hicolor/64x64/apps/keto.png
COPY defaults-v2.sha256 /usr/share/keto-desktop/
COPY xfce/ /usr/share/keto-desktop/xfce/
COPY home/ /usr/share/keto-desktop/home/
COPY bin/keto-desktop-session /usr/local/bin/keto-desktop-session
COPY bin/keto-desktop.desktop /etc/xdg/autostart/keto-desktop.desktop
COPY bin/50-keto-desktop.sh /custom-cont-init.d/50-keto-desktop.sh
RUN chmod 0755 /usr/local/bin/keto-desktop-session /custom-cont-init.d/50-keto-desktop.sh \
 && gtk-update-icon-cache -f /usr/share/icons/hicolor 2>/dev/null || true
