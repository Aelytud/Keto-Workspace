#!/usr/bin/with-contenv bash
# Copies the Keto desktop defaults into the user's home once per version (marker file), before
# XFCE starts. A home from an older version gets the new look once; later changes stay.
set -eu
dir=/config/.config/xfce4/xfconf/xfce-perchannel-xml
marker=/config/.config/xfce4/.keto-desktop-v3
if [ -f /config/.config/xfce4/.keto-desktop-v2 ] && [ ! -f "$marker" ]; then
  # Migrate only untouched v2 files. Run the entire update as the desktop user.
  s6-setuidgid abc bash -eu <<'UPDATE'
base=/usr/share/keto-desktop
while read -r hash path; do
  case "$path" in
    xfce/*) dest="/config/.config/xfce4/xfconf/xfce-perchannel-xml/${path#xfce/}" ;;
    home/*) dest="/config/${path#home/}" ;;
    *) continue ;;
  esac
  if [ -f "$dest" ] && [ ! -L "$dest" ] && printf '%s  %s\n' "$hash" "$dest" | sha256sum --check --status; then
    cp "$base/$path" "$dest"
  fi
done < "$base/defaults-v2.sha256"
touch /config/.config/xfce4/.keto-desktop-v3
UPDATE
fi
if [ ! -f "$marker" ]; then
  mkdir -p "$dir"
  cp -f /usr/share/keto-desktop/xfce/*.xml "$dir"/
  cp -rf /usr/share/keto-desktop/home/.config/. /config/.config/
  rm -f /config/.config/xfce4/.keto-desktop-v1
  touch "$marker"
  for d in xfce4 gtk-3.0; do
    chown -R "${PUID:-1000}:${PGID:-1000}" "/config/.config/$d" 2>/dev/null || chown -R abc:abc "/config/.config/$d"
  done
  echo "keto-desktop: applied desktop defaults v3"
fi
