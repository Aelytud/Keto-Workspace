#!/usr/bin/with-contenv bash
# Fills what cannot be a system-wide default. Runs at every start of the container: the overlays
# are updated with the image, everything a person chose stays.
as() { s6-setuidgid abc "$@"; }
src=/usr/share/sencium
own=/config/.local/share/sencium

# Building the image leaves a cache of root behind, in which the desktop could not keep its icons.
[ -d /config/.cache ] && chown -R abc:abc /config/.cache
as mkdir -p "$own/config" "$own/themes" "$own/wallpapers/Static" "$own/wallpapers/Dynamic" /config/.config
as cp -rT "$src/bin" "$own/bin"
as cp -rT "$src/config/quickshell" "$own/config/quickshell"
as cp -rT "$src/themes" "$own/themes"
# Themes write their colours into these two, so they are only filled once.
for app in alacritty micro; do
  [ -e "$own/config/$app" ] || as cp -r "$src/config/$app" "$own/config/$app"
  [ -e "/config/.config/$app" ] || as ln -s "$own/config/$app" "/config/.config/$app"
done
for wall in /usr/share/backgrounds/keto/*; do
  name=$(basename "$wall")
  [ "$name" = keto-wallpaper.png ] && name=keto.png
  as ln -sfn "$wall" "$own/wallpapers/Static/$name"
done
