# The Zed editor as a Keto workspace: one app on linuxserver's Wayland base, with the settings of the Sencium dotfiles.
FROM ghcr.io/linuxserver/baseimage-selkies:arch

# Zed draws with Vulkan; lavapipe (vulkan-swrast) renders on the CPU where the node has no usable GPU
ENV PIXELFLUX_WAYLAND=true TITLE=Zed ZED_ALLOW_EMULATED_GPU=1 SHELL=/usr/bin/fish

ARG SENCIUM_COMMIT=697a5b9d21ad6703e503c76438f7d9e2a56a7889

RUN pacman -Syu --noconfirm --needed \
      zed vulkan-swrast vulkan-intel vulkan-radeon fish git openssh jq ripgrep fd \
      ttf-liberation noto-fonts noto-fonts-emoji \
 && pacman -Scc --noconfirm \
 && rm -rf /var/cache/pacman/pkg/* /var/lib/pacman/sync/* \
 && curl -fsSL --create-dirs -o /usr/share/keto-zed/settings.json \
      "https://raw.githubusercontent.com/Aelytud/Sencium/${SENCIUM_COMMIT}/config/zed/settings.json" \
 && sed -i 's/"mode": "system"/"mode": "dark"/' /usr/share/keto-zed/settings.json \
 && chmod -R a+rX /usr/share/keto-zed

COPY --chmod=0755 autostart_wayland /defaults/
COPY --chmod=0755 50-keto-zed.sh /custom-cont-init.d/
