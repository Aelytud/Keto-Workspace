#!/bin/sh
# Development only: apply the Keto desktop files to a running session (run as root in the pod).
set -e
D=/tmp/kd/desktop
install -Dm644 $D/keto-wallpaper.png /usr/share/backgrounds/keto/keto-wallpaper.png
install -Dm644 $D/keto-logo.png /usr/share/icons/hicolor/64x64/apps/keto.png
gtk-update-icon-cache -q /usr/share/icons/hicolor 2>/dev/null || true
pid=$(pgrep -u abc -x xfce4-panel | head -1)
ENVS=$(tr '\0' '\n' < /proc/$pid/environ | grep -E '^(DISPLAY|XAUTHORITY|DBUS_SESSION_BUS_ADDRESS|HOME|XDG_RUNTIME_DIR)=' | tr '\n' ' ')
pkill -u abc -x xfconfd || true
mkdir -p /config/.config/xfce4/xfconf/xfce-perchannel-xml
cp -f $D/xfce/*.xml /config/.config/xfce4/xfconf/xfce-perchannel-xml/
cp -rf $D/home/.config/. /config/.config/
chown -R abc:abc /config/.config
run() { s6-setuidgid abc env $ENVS DISPLAY=:1 XAUTHORITY=/config/.XDG/Xauthority "$@"; }
run sh -c 'xfsettingsd --replace >/dev/null 2>&1 &'
run sh -c 'xfwm4 --replace >/dev/null 2>&1 &'
sleep 1
run xfce4-panel -r
run sh -c 'xfdesktop --reload >/dev/null 2>&1 || true'
sleep 4
run sh -c 'for p in $(xfconf-query -c xfce4-desktop -l | grep last-image\$); do xfconf-query -c xfce4-desktop -p $p -s /usr/share/backgrounds/keto/keto-wallpaper.png; done'
echo applied
