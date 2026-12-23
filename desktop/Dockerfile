# Keto desktop: KDE Plasma on Arch (linuxserver webtop) with the look of the Sencium dotfiles.
# The dotfiles are the source: the build takes theme, colours, cursor and shell from the commit
# below. Everything lands in the system-wide defaults (/etc/xdg, /usr/share), never in the home
# folder, so a new image shows at once and whatever a user changes still wins.
FROM lscr.io/linuxserver/webtop:arch-kde

ARG SENCIUM_COMMIT=697a5b9d21ad6703e503c76438f7d9e2a56a7889
ARG TELA_VERSION=2026-07-07
ARG GEIST_VERSION=1.10.0

# Plasma on Arch only runs on Wayland.
ENV PIXELFLUX_WAYLAND=true TITLE="Keto desktop"

RUN pacman -Syu --noconfirm --needed \
      fish eza bat fastfetch micro alacritty ttf-meslo-nerd noto-fonts noto-fonts-emoji ttf-liberation \
      git jq ripgrep fd btop wl-clipboard unzip zip \
      firefox thunderbird libreoffice-fresh code obsidian \
      okular gwenview ark kcalc spectacle vlc vlc-plugins-all filezilla \
 && pacman -Scc --noconfirm \
 && find /usr/share/fonts -iname 'Meslo*' ! -name 'MesloLGSNerdFont-*' -delete \
 && rm -rf /var/cache/pacman/pkg/* /var/lib/pacman/sync/*

RUN set -eu; tmp=$(mktemp -d); cd "$tmp"; \
    curl -fsSL "https://github.com/Aelytud/Sencium/archive/${SENCIUM_COMMIT}.tar.gz" | tar xz --strip-components=1 --one-top-level=sencium; \
    curl -fsSL "https://github.com/vinceliuice/Tela-icon-theme/archive/refs/tags/${TELA_VERSION}.tar.gz" | tar xz --strip-components=1 --one-top-level=tela; \
    curl -fsSL "https://registry.npmjs.org/geist/-/geist-${GEIST_VERSION}.tgz" | tar xz; \
    install -Dm644 -t /usr/share/fonts/geist package/dist/fonts/geist-sans/Geist-Variable.ttf; fc-cache -f; \
    ./tela/install.sh -d /usr/share/icons black >/dev/null; \
    cd sencium; \
    cp -r themes/cursors/volantes_light_cursors /usr/share/icons/; \
    install -Dm644 -t /usr/share/color-schemes themes/color-schemes/*.colors; \
    cp -r themes/plasma/SenciumGlass /usr/share/plasma/desktoptheme/; \
    cp -r themes/look-and-feel/sencium.noir.desktop /usr/share/plasma/look-and-feel/; \
    install -Dm644 -t /usr/share/konsole themes/konsole/Sencium.profile; \
    printf 'Command=/usr/bin/fish\n' >> /usr/share/konsole/Sencium.profile; \
    sed -i 's/^\[Appearance\]/&\nColorScheme=BlackGlass/' /usr/share/konsole/Sencium.profile; \
    install -Dm644 -t /etc/xdg config/kde/kdeglobals config/kde/breezerc config/kde/plasmarc config/kde/konsolerc config/kde/dolphinrc config/kde/krunnerrc; \
    install -Dm644 -t /etc/xdg/fastfetch config/fastfetch/*; \
    install -Dm644 config/fish/config.fish /etc/fish/config.fish; \
    sed -i 's#~/.config/fastfetch#/etc/xdg/fastfetch#g' /etc/fish/config.fish /etc/xdg/fastfetch/*.jsonc; \
    install -Dm644 config/alacritty/alacritty.toml /etc/alacritty/alacritty.toml; \
    sed -i 's#Alacritty@CachyOS#Alacritty#' /etc/alacritty/alacritty.toml; \
    install -Dm644 config/gtk/gtk-3.0/settings.ini /etc/gtk-3.0/settings.ini; \
    install -Dm644 config/gtk/gtk-4.0/settings.ini /etc/gtk-4.0/settings.ini; \
    mkdir -p /usr/share/keto-desktop; cp -r config/micro /usr/share/keto-desktop/micro; \
    rm -rf "$tmp"

# The container is the sandbox: Electron cannot build its own inside it.
RUN sed -i -E 's#^Exec=(/usr/bin/)?(code|obsidian)#Exec=\2 --no-sandbox#' \
      /usr/share/applications/code*.desktop /usr/share/applications/obsidian.desktop

COPY keto-wallpaper.png /usr/share/backgrounds/keto/keto-wallpaper.png
COPY keto-logo.svg /usr/share/icons/hicolor/scalable/apps/keto.svg
COPY xdg/ /etc/xdg/
COPY BlackGlass.colorscheme /usr/share/konsole/
COPY layouts/ /usr/share/plasma/look-and-feel/sencium.noir.desktop/contents/layouts/
COPY 50-keto-desktop.sh /custom-cont-init.d/50-keto-desktop.sh
RUN chmod 0755 /custom-cont-init.d/50-keto-desktop.sh
