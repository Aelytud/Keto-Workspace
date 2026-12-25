"""Prepares and starts one variant of the Battle for Middle-earth games under Wine.

The share ($GAMES_DIR, read-only) holds the game folders and catalog.json, see README.md. Everything that is written
lies in the home: the Wine prefix with saves and options, the licence and a folder of links per variant.
"""
import array
import fcntl
import json
import os
import re
import shutil
import socket
import struct
import subprocess
from dataclasses import dataclass, field
from pathlib import Path

HOME = Path(os.environ.get("HOME", "/config"))
GAMES = Path(os.environ.get("GAMES_DIR", "/games"))
DXVK = Path("/opt/dxvk/x32/d3d9.dll")
PREFIX = HOME / "wine"
LICENSES = HOME / "license"
RUN = HOME / "games"
EA = r"HKEY_LOCAL_MACHINE\Software\Electronic Arts"


class Problem(Exception):
    """Something the player or the admin has to fix; the menu shows the text."""


@dataclass(frozen=True)
class Game:
    title: str
    key: str                 # registry key of the installer, with the serial in its subkey ergc
    user_dir: str            # folder below %APPDATA% with Options.ini, saves and replays
    license_file: str        # belongs to the serial; a mismatch ends every match after 3:30 minutes


GAMES_KNOWN = {
    "bfme1": Game("The Battle for Middle-earth", EA + r"\EA Games\The Battle for Middle-earth",
                  "My Battle for Middle-earth Files", "lotrbfme.dat"),
    "bfme2": Game("The Battle for Middle-earth II", EA + r"\Electronic Arts\The Battle for Middle-earth II",
                  "My Battle for Middle-earth(tm) II Files", "game2.dat"),
    "rotwk": Game("The Rise of the Witch-king",
                  EA + r"\Electronic Arts\The Lord of the Rings, The Rise of the Witch-king",
                  "My The Lord of the Rings, The Rise of the Witch-king Files", "game2.dat"),
}

DEFAULT_OPTIONS = {
    "AudioLOD": "High", "HasSeenLogoMovies": "yes", "IdealStaticGameLOD": "High", "Resolution": "1920 1080",
    "StaticGameLOD": "High", "TimesInGame": "1",
}


@dataclass(frozen=True)
class Variant:
    id: str
    name: str
    game: str
    layers: list             # folders on the share, a later one replaces files of an earlier one
    exe: str
    args: list = field(default_factory=list)
    base: list = field(default_factory=list)     # layers of BFME 2 for RotWK
    copy: bool = False       # real files instead of links
    description: str = ""


def share_path(relative):
    path = (GAMES / relative).resolve()
    if not path.is_relative_to(GAMES.resolve()):
        raise Problem(f"catalog.json: {relative} is outside the share")
    return path


def catalog():
    path = GAMES / "catalog.json"
    try:
        entries = json.loads(path.read_text(encoding="utf-8"))["variants"]
        variants = [Variant(**e) for e in entries]
    except FileNotFoundError:
        raise Problem("The game files are not available: catalog.json is missing on the share.") from None
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise Problem(f"catalog.json cannot be read: {error}") from None
    seen = set()
    for v in variants:
        if v.game not in GAMES_KNOWN or not re.fullmatch(r"[a-z0-9][a-z0-9.-]*", v.id) or v.id in seen or not v.layers:
            raise Problem(f"catalog.json: entry {v.id} is not valid")
        seen.add(v.id)
    return variants


def read_serial(game):
    """The serial from the registry export of the installation (value of the subkey ergc)."""
    path = LICENSES / game / "license.reg"
    raw = path.read_bytes()
    text = raw.decode("utf-16") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode("utf-8-sig", "replace")
    inside = False
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("["):
            inside = line.lower().endswith(r"\ergc]")
        elif inside and (m := re.fullmatch(r'@="([A-Za-z0-9-]+)"', line)):
            return m[1]
    raise Problem(f"license/{game}/license.reg holds no serial: export the key of the game including ergc.")


def license_missing(game):
    """Files of the licence the player still has to add."""
    folder = LICENSES / game
    return [n for n in ("license.reg", GAMES_KNOWN[game].license_file) if not (folder / n).is_file()]


def merge(target, layers, copy=False):
    """Folder of links to the files of all layers. Names are compared like on Windows, ignoring case."""
    files = {}
    names = {}
    for layer in layers:
        root = share_path(layer)
        if not root.is_dir():
            raise Problem(f"The folder {layer} is missing on the share.")
        for folder, _, entries in os.walk(root):
            for name in entries:
                source = Path(folder, name)
                parts = source.relative_to(root).parts
                spelled = []
                for i, part in enumerate(parts):
                    spelled.append(names.setdefault(tuple(p.lower() for p in parts[:i + 1]), part))
                files["/".join(spelled)] = source
    state = target / ".layers.json"
    wanted = {"copy": copy, "files": {k: [str(v), v.stat().st_size, v.stat().st_mtime_ns] for k, v in files.items()}}
    if state.is_file() and json.loads(state.read_text()) == wanted:
        return
    shutil.rmtree(target, ignore_errors=True)
    for name, source in files.items():
        path = target / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if copy:
            shutil.copyfile(source, path)
        else:
            path.symlink_to(source)
    state.write_text(json.dumps(wanted))


def put_license(game, target):
    """The licence file as a real file in the game folder, whatever spelling the share uses."""
    name = GAMES_KNOWN[game].license_file
    for path in target.iterdir():
        if path.name.lower() == name:
            path.unlink()
    shutil.copyfile(LICENSES / game / name, target / name)


def lan_address():
    """Address of the game network (net1 from Multus), else of the interface with the default route."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        for name in ("net1", "eth0"):
            request = array.array("B", struct.pack("256s", name.encode()))
            try:
                fcntl.ioctl(s, 0x8915, request)          # SIOCGIFADDR
            except OSError:
                continue
            return socket.inet_ntoa(request.tobytes()[20:24])
        try:
            s.connect(("192.0.2.1", 9))                  # sends nothing, only picks the interface
        except OSError:
            return None
        return s.getsockname()[0]


def write_options(path, address):
    """Keeps the player's settings; a missing file gets defaults, without it the game does not start."""
    options = dict(DEFAULT_OPTIONS)
    if path.is_file():
        lines = path.read_text(encoding="latin-1").splitlines()
        options = dict((p.strip() for p in line.split("=", 1)) for line in lines if "=" in line)
    if address:
        options["IPAddress"] = options["GameSpyIPAddress"] = address
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(f"{k} = {v}\r\n" for k, v in options.items()), encoding="latin-1", newline="")


def wine_env():
    # Without DISPLAY Wine draws on Wayland directly: the X server of the session has no DRI3, DXVK cannot show there
    env = {k: v for k, v in os.environ.items() if k != "DISPLAY"}
    return {**env, "WINEPREFIX": str(PREFIX), "WINEDEBUG": env.get("WINEDEBUG", "-all"),
            "WINEDLLOVERRIDES": "mscoree,mshtml=;winemenubuilder.exe=;d3d9=n,b"}


def wine(*args, **kwargs):
    return subprocess.run(["wine", *args], env=wine_env(), check=True, **kwargs)


def prepare_prefix():
    if not (PREFIX / "system.reg").is_file():
        PREFIX.mkdir(parents=True, exist_ok=True)
        wine("wineboot", "--init")
        subprocess.run(["wineserver", "--wait"], env=wine_env(), check=True)
    shutil.copyfile(DXVK, PREFIX / "drive_c/windows/syswow64/d3d9.dll")


def windows_path(path):
    return "Z:" + str(path).replace("/", "\\")


def registry_text(entries):
    """entries: {key: {name: value}}, the name "" is the default value; int becomes a dword."""
    out = ["Windows Registry Editor Version 5.00", ""]
    for key, values in entries.items():
        out.append(f"[{key}]")
        for name, value in values.items():
            label = f'"{name}"' if name else "@"
            if isinstance(value, int):
                out.append(f"{label}=dword:{value:08x}")
            else:
                escaped = value.replace("\\", "\\\\").replace('"', '\\"')
                out.append(f'{label}="{escaped}"')
        out.append("")
    return "\r\n".join(out)


def registry(variant, folder, base_folder):
    folders = {variant.game: folder}
    if base_folder:
        folders["bfme2"] = base_folder
    entries = {r"HKEY_CURRENT_USER\Software\Wine\Drivers": {"Graphics": "wayland"}}
    for name, path in folders.items():
        game = GAMES_KNOWN[name]
        entries[game.key] = {"InstallPath": windows_path(path) + "\\", "Language": "english",
                             "UserDataLeafName": game.user_dir, "Version": 0x10000}
        if name == variant.game or not license_missing(name):
            entries[game.key + r"\ergc"] = {"": read_serial(name)}
    return registry_text(entries)


def prepare(variant):
    """Everything before the start; returns the game folder."""
    if missing := license_missing(variant.game):
        raise Problem(f"No licence for {GAMES_KNOWN[variant.game].title} yet. "
                      f"Missing in license/{variant.game}: {' and '.join(missing)}.")
    read_serial(variant.game)
    folder = RUN / variant.id
    merge(folder, variant.layers, variant.copy)
    put_license(variant.game, folder)
    if not (folder / variant.exe).exists():
        raise Problem(f"{variant.exe} is missing in the files of {variant.name}.")
    base_folder = None
    if variant.base:
        base_folder = RUN / f"{variant.id}_base"          # ids have no underscore, so no clash with a variant
        merge(base_folder, variant.base, variant.copy)
        if not license_missing("bfme2"):
            put_license("bfme2", base_folder)
    prepare_prefix()
    file = PREFIX / "drive_c/keto.reg"
    file.write_text(registry(variant, folder, base_folder), encoding="utf-16")
    wine(r"C:\windows\syswow64\regedit.exe", "/S", r"C:\keto.reg")      # the 32-bit view the games read
    file.unlink()
    appdata = PREFIX / "drive_c/users" / os.environ.get("USER", "abc") / "AppData/Roaming"
    write_options(appdata / GAMES_KNOWN[variant.game].user_dir / "Options.ini", lan_address())
    return folder


def launch(variant, folder):
    """Runs the game until the last of its processes ends: the launcher hands over to a second one."""
    code = subprocess.run(["wine", variant.exe, *variant.args], cwd=folder, env=wine_env(), check=False).returncode
    subprocess.run(["wineserver", "--wait"], env=wine_env(), check=False)
    return code
