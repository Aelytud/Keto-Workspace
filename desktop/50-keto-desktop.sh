#!/usr/bin/with-contenv bash
# Micro reads no system-wide settings: copy them into homes that have none.
if [ ! -e /config/.config/micro ]; then
  s6-setuidgid abc mkdir -p /config/.config
  s6-setuidgid abc cp -r /usr/share/keto-desktop/micro /config/.config/micro
fi
