#!/usr/bin/env python3
"""Fits the Sencium overlays to a streamed desktop: no lock screen, no login screen, no Steam
store, and every theme brings its own wallpaper. Fails when upstream changed, so that a new
commit never ships half adapted.

Usage: adapt-sencium.py <folder>"""
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])


def edit(name, *pairs):
    path = root / name
    text = path.read_text(encoding="utf-8")
    for pattern, new in pairs:
        text, hits = re.subn(pattern, lambda _m, n=new: n, text, flags=re.S)
        if not hits:
            sys.exit(f"{name}: nothing matches {pattern!r}")
    path.write_text(text, encoding="utf-8")


edit(
    "config/quickshell/theme/shell.qml",
    (r'\{ key: "lock",\s+label: "Lock" \},\n\s*', ""),
    (r'property string activeTab: "lock"', 'property string activeTab: "global"'),
    (r'Key_1: root\.setTab\("lock"\);', 'Key_1: root.setTab("global");'),
    (r'Key_2: root\.setTab\("global"\);', 'Key_2: root.setTab("cursors");'),
    (r'\n\s*case Qt\.Key_3: root\.setTab\("cursors"\);[^\n]*', ""),
)
edit(
    "config/quickshell/wallpaper/shell.qml",
    (r'\{ key: "desktop", label: "Desktop", detail: "Desktop" \},\n.*?detail: "Desktop & lock" \}', '{ key: "desktop", label: "Desktop", detail: "Desktop" }'),
    (r'property string target: "both"', 'property string target: "desktop"'),
    (r"\n\s*case Qt\.Key_B:\n.*?break", ""),
)
edit(
    "config/quickshell/wallpaper/designs/SlantedBanner.qml",
    (r'text: "Store"', 'text: "Store"\n            visible: false'),
    (r"text: view\.controller\.targetDetail\(view\.controller\.target\)", "text: \"\"\n            visible: false"),
)
edit("config/quickshell/music/shell.qml", (r'lyrics: "on"', 'lyrics: "off"'))

theme = root / "bin/sencium-theme"
text = theme.read_text(encoding="utf-8")
ids = re.findall(r'"id": "([a-z-]+)",\n\s+"name": "[^"]+",\n\s+"tagline": "[^"]+",\n\s+"kind": "sencium",\n\s+"colorScheme"', text)
if len(ids) != 8:
    sys.exit(f"expected 8 themes, found {ids}")
for one in ids:
    wall = f"wallpapers/Static/{'keto' if one == 'blackglass' else one}.{'png' if one == 'blackglass' else 'jpg'}"
    text = re.sub(
        rf'("id": "{one}",.*?"wallpaper": )"[^"]+"(,\s+"fallbackWallpaper": )"[^"]+"',
        rf'\g<1>"{wall}"\g<2>"{wall}"', text, count=1, flags=re.S,
    )
text = text.replace("apply_global_theme(val)", "apply_global_theme(val, with_wallpaper=True)")
theme.write_text(text, encoding="utf-8")
