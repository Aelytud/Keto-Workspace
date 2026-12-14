#!/usr/bin/with-contenv bash
# Copies the Keto desktop defaults into the user's home once (marker file), before XFCE starts.
set -eu
dir=/config/.config/xfce4/xfconf/xfce-perchannel-xml
marker=/config/.config/xfce4/.keto-desktop-v1
if [ ! -f "$marker" ]; then
  mkdir -p "$dir"
  cp -f /usr/share/keto-desktop/xfce/*.xml "$dir"/
  touch "$marker"
  chown -R "${PUID:-1000}:${PGID:-1000}" /config/.config/xfce4 2>/dev/null || chown -R abc:abc /config/.config/xfce4
  echo "keto-desktop: applied desktop defaults"
fi
