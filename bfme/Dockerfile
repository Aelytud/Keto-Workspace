# The Battle for Middle-earth games as a Keto workspace: a start menu, Wine and DXVK on linuxserver's Wayland base.
# Holds no game files and no keys: the games come from a read-only share, saves and settings lie in the home.
FROM docker.io/library/archlinux:latest AS guard
RUN pacman -Sy --noconfirm mingw-w64-gcc cabextract
COPY d3d9.c d3d9.def /src/
RUN i686-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -shared -static -s -Wl,--kill-at -o /d3d9.dll /src/d3d9.c /src/d3d9.def
# One file out of the DirectX package of Microsoft, see DLLS in bfme.py
ARG DIRECTX_URL=https://download.microsoft.com/download/8/4/A/84A35BF1-DAFE-4AE8-82AF-AD2AE20B6B14/directx_Jun2010_redist.exe
ARG DIRECTX_SHA256=053f76dcbb28802e23341b6a787e3b0791c0fa5c8d4d011b1044172dbf89c73b
RUN curl -fsSL -o /tmp/directx.exe "$DIRECTX_URL" && echo "$DIRECTX_SHA256  /tmp/directx.exe" | sha256sum -c - \
 && cabextract -q -d /tmp -F Aug2005_d3dx9_27_x86.cab /tmp/directx.exe \
 && cabextract -q -d / -F d3dx9_27.dll /tmp/Aug2005_d3dx9_27_x86.cab && rm /tmp/directx.exe /tmp/*.cab

FROM ghcr.io/linuxserver/baseimage-selkies:arch

# Vulkan of an NVIDIA card comes from the container runtime; lavapipe (vulkan-swrast) renders on the CPU without a GPU
ENV PIXELFLUX_WAYLAND=true TITLE=BFME SELKIES_WM_DECORATIONS=false NVIDIA_DRIVER_CAPABILITIES=all GAMES_DIR=/games/bfme
# The NVIDIA container runtime puts its GBM backend below /usr/local, Mesa looks only in its own folder
ENV GBM_BACKENDS_PATH=/usr/lib/gbm:/usr/local/lib/gbm

ARG DXVK_VERSION=3.2.1
ARG DXVK_SHA256=18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c

# Arch builds Wine as pure WoW64: 32-bit games run without 32-bit libraries or drivers
RUN pacman -Syu --noconfirm --needed \
      wine gtk3 python-gobject python-cairo ttf-ibm-plex vulkan-icd-loader vulkan-swrast vulkan-radeon ttf-liberation \
 && pacman -Scc --noconfirm \
 && rm -rf /var/cache/pacman/pkg/* /var/lib/pacman/sync/* \
 && curl -fsSL -o /tmp/dxvk.tar.gz \
      "https://github.com/doitsujin/dxvk/releases/download/v${DXVK_VERSION}/dxvk-${DXVK_VERSION}.tar.gz" \
 && echo "${DXVK_SHA256}  /tmp/dxvk.tar.gz" | sha256sum -c - \
 && mkdir -p /opt/dxvk /opt/keto-bfme \
 && tar -xzf /tmp/dxvk.tar.gz -C /opt/dxvk --strip-components=1 --no-same-owner \
 && rm /tmp/dxvk.tar.gz

COPY --chmod=0755 autostart_wayland /defaults/
# The folder exists already: BuildKit would give it the mode of the files, and nobody but root could open it
COPY --chmod=0644 bfme.py menu.py metrics.py matches.py /opt/keto-bfme/
COPY --from=guard --chmod=0644 /d3d9.dll /d3dx9_27.dll /opt/keto-bfme/
