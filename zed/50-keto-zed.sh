#!/usr/bin/with-contenv bash
# Zed reads no system-wide settings: copy them into homes that have none.
if [ ! -e /config/.config/zed/settings.json ]; then
  s6-setuidgid abc install -Dm644 /usr/share/keto-zed/settings.json /config/.config/zed/settings.json
fi
