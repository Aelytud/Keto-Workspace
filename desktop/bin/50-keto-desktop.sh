#!/usr/bin/with-contenv bash
# Copies the Keto desktop defaults into the user's home once per version (marker file), before
# XFCE starts. A home from an older version gets the new look once; later changes stay.
set -eu
dir=/config/.config/xfce4/xfconf/xfce-perchannel-xml
marker=/config/.config/xfce4/.keto-desktop-v2
if [ ! -f "$marker" ]; then
  mkdir -p "$dir"
  cp -f /usr/share/keto-desktop/xfce/*.xml "$dir"/
  cp -rf /usr/share/keto-desktop/home/.config/. /config/.config/
  rm -f /config/.config/xfce4/.keto-desktop-v1
  touch "$marker"
  for d in xfce4 gtk-3.0; do
    chown -R "${PUID:-1000}:${PGID:-1000}" "/config/.config/$d" 2>/dev/null || chown -R abc:abc "/config/.config/$d"
  done
  echo "keto-desktop: applied desktop defaults v2"
fi
