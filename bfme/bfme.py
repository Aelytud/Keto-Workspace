"""Prepares and starts one variant of the Battle for Middle-earth games under Wine.

The share ($GAMES_DIR, read-only) holds one complete game folder per variant and catalog.json, see README.md. Everything
that is written lies in the home: the Wine prefix with saves and options, the chosen variant and a folder of links per
variant. `python3 bfme.py <folder>` checks a share before it is used.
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
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path

HOME = Path(os.environ.get("HOME", "/config"))
GAMES = Path(os.environ.get("GAMES_DIR", "/games/bfme"))
# DXVK, and in front of it the guard of d3d9.c against a crash of the games. d3dx9_27 is the one of Microsoft: with
# the copy of Wine everything that moves with a skeleton is invisible, so all troops and heroes of BFME 2 and RotWK
DLLS = {"d3dx9_27.dll": Path("/opt/keto-bfme/d3dx9_27.dll"),
        "dxvk_d3d9.dll": Path("/opt/dxvk/x32/d3d9.dll"), "d3d9.dll": Path("/opt/keto-bfme/d3d9.dll")}
PREFIX = HOME / "wine"
LICENSES = HOME / "license"
RUN = HOME / "games"
ACTIVE = HOME / "active_variant"
RECORD = HOME / "keto-record.json"            # starts, crashes and seconds per variant, for metrics.py
MATCHES = HOME / "keto-matches.json"          # see matches.py
FRAMES = Path("/dev/shm/keto-frames")         # written by d3d9.c
APP_PATHS = r"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\App Paths"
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
    source: str | list       # game folder on the share, or several: files of the first ones win
    exe: str
    args: list = field(default_factory=list)
    base: str | list = "base-bfme2-1.06"         # the same for the BFME 2 that RotWK loads its files from
    mod: str = ""            # folder of a mod that stays outside the game and is started with -mod
    copy: bool = False       # real files instead of links
    description: str = ""
    image: str = ""          # picture for the menu, a file on the share; without it the splash screen of the game


def layers(source):
    return [source] if isinstance(source, str) else list(source)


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
        if v.game not in GAMES_KNOWN or not re.fullmatch(r"[a-z0-9][a-z0-9.-]*", v.id) or v.id in seen or not v.source:
            raise Problem(f"catalog.json: entry {v.id} is not valid")
        for folder in [*layers(v.source), *layers(v.base), v.mod]:
            share_path(folder)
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


def has_license(game):
    """Whether the player added a licence of their own; both files belong together."""
    return all((LICENSES / game / n).is_file() for n in ("license.reg", GAMES_KNOWN[game].license_file))


def find(folder, name):
    """A file of the folder like Windows finds it, ignoring case."""
    return next((p for p in folder.iterdir() if p.name.lower() == name.lower()), None) if folder.is_dir() else None


def find_layered(source, name):
    return next((p for folder in layers(source) if (p := find(share_path(folder), name))), None)


def unavailable(variant):
    """Why the variant cannot be played with the files on the share, or an empty text."""
    for folder in [*layers(variant.source), *([variant.mod] if variant.mod else [])]:
        if not share_path(folder).is_dir():
            return f"The folder {folder} is missing on the share."
    if not find_layered(variant.source, variant.exe):
        return f"{variant.exe} is missing in {variant.source}."
    if variant.game == "rotwk" and not find_layered(variant.base, "lotrbfme2.exe"):
        return f"RotWK needs BFME 2: lotrbfme2.exe is missing in {variant.base}."
    return ""


def active():
    """Id of the variant played last."""
    return ACTIVE.read_text(encoding="utf-8").strip() if ACTIVE.is_file() else ""


def picture(variant):
    """Picture of the variant for the menu, or None."""
    if variant.image:
        path = share_path(variant.image)
        return path if path.is_file() else None
    return find_layered(variant.source, "englishsplash.jpg")


def link(target, source, copy=False):
    """Folder of links to the files of a game folder: the game can write next to them, the share stays as it is."""
    files, seen = {}, set()
    for root in map(share_path, layers(source)):
        found = {p.relative_to(root).as_posix(): p for folder, _, names in os.walk(root) for p in
                 (Path(folder, n) for n in names)}
        files |= {name: p for name, p in found.items() if name.lower() not in seen}
        seen |= {name.lower() for name in found}
    # some patches bring their own DXVK next to the game, which would be loaded instead of the one with the guard
    files = {name: DLLS.get(name.lower(), p) for name, p in files.items()}
    state = target / ".source.json"
    wanted = {"copy": copy, "files": {k: [str(v), v.stat().st_size, v.stat().st_mtime_ns] for k, v in files.items()}}
    if state.is_file() and json.loads(state.read_text()) == wanted:
        return
    shutil.rmtree(target, ignore_errors=True)
    for name, file in files.items():
        path = target / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if copy:
            shutil.copyfile(file, path)
        else:
            path.symlink_to(file)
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


def watched(tables=("/proc/net/tcp", "/proc/net/tcp6"), port=3000):
    """Whether somebody is connected to the picture."""
    for table in tables:
        try:
            lines = Path(table).read_text(encoding="ascii").splitlines()[1:]
        except OSError:
            continue
        for line in lines:
            _, local, _, state = line.split()[:4]
            if state == "01" and int(local.rsplit(":", 1)[1], 16) == port:
                return True
    return False


class Settled:
    """Whether the screen has the size of the player's browser. The game keeps the size it starts with, and the
    container is up long before the browser is connected.
    """
    QUIET, SAME = 4, 12     # seconds without a change; seconds of watching when the size was right all along

    def __init__(self, clock=time.monotonic):
        self.clock, self.size, self.since, self.changed = clock, None, None, None

    def look(self, size, is_watched):
        now, before, self.size = self.clock(), self.size, size
        if not is_watched:
            self.since = self.changed = None
            return False
        if self.since is None:
            self.since = now
        if before is not None and size != before:
            self.changed = now
        return now >= (self.since + self.SAME if self.changed is None else self.changed + self.QUIET)


def write_options(path, address, screen=None):
    """Keeps the player's settings; a missing file gets defaults, without it the game does not start.

    The resolution always follows the screen: with any other one the game does not react to the mouse.
    """
    options = dict(DEFAULT_OPTIONS)
    if path.is_file():
        lines = path.read_text(encoding="latin-1").splitlines()
        options = dict((p.strip() for p in line.split("=", 1)) for line in lines if "=" in line)
    if screen:
        options["Resolution"] = f"{screen[0]} {screen[1]}"
    if address:
        options["IPAddress"] = options["GameSpyIPAddress"] = address
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(f"{k} = {v}\r\n" for k, v in options.items()), encoding="latin-1", newline="")


def write_nickname(path, name):
    """Name in the LAN lobby, only until the player has one; without it the game shows the name of the container."""
    if not name or path.exists():
        return
    # UTF-16 as the game writes it: letters and digits as they are, any other byte as _XX
    coded = "".join(chr(b) if chr(b).isalnum() and b < 128 else f"_{b:02X}" for b in name[:12].encode("utf-16-le"))
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(f"UserName = {coded}\r\n", encoding="ascii", newline="")


def wine_env():
    # hnetcfg off: Wine reports a firewall that blocks the game, which then refuses to open the multiplayer menu
    # Without DISPLAY Wine draws on Wayland directly: the X server of the session has no DRI3, DXVK cannot show there
    env = {k: v for k, v in os.environ.items() if k != "DISPLAY"}
    return {**env, "WINEPREFIX": str(PREFIX), "WINEDEBUG": env.get("WINEDEBUG", "-all"),
            # The stream shows 60 pictures a second; more would only take the graphics card from the other players
            "DXVK_CONFIG": "d3d9.maxFrameRate = 60",
            "WINEDLLOVERRIDES": "hnetcfg,mscoree,mshtml=;winemenubuilder.exe=;d3d9,dxvk_d3d9,d3dx9_27=n,b"}


def wine(*args, **kwargs):
    """Runs a tool of Wine without a screen: its windows ("configuration is being updated") are not for players."""
    env = {k: v for k, v in wine_env().items() if k not in ("WAYLAND_DISPLAY", "XDG_RUNTIME_DIR")}
    return subprocess.run(["wine", *args], env=env, check=True, **kwargs)


def prepare_prefix():
    if not (PREFIX / "system.reg").is_file():
        PREFIX.mkdir(parents=True, exist_ok=True)
        wine("wineboot", "--init")
        subprocess.run(["wineserver", "--wait"], env=wine_env(), check=True)
    for name, file in DLLS.items():
        shutil.copyfile(file, PREFIX / "drive_c/windows/syswow64" / name)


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
        if has_license(name):
            entries[game.key + r"\ergc"] = {"": read_serial(name)}
    if bfme2 := folders.get("bfme2"):         # RotWK looks for BFME 2 here, and so do BFME 2 patches with its engine
        entries[APP_PATHS + r"\lotrbfme2.exe"] = {"": windows_path(bfme2 / "lotrbfme2.exe"),
                                                  "Path": windows_path(bfme2)}
    return registry_text(entries)


def user_dir(game):
    """Where a game keeps options, saves and statistics."""
    return PREFIX / "drive_c/users" / os.environ.get("USER", "abc") / "AppData/Roaming" / game.user_dir


def drawing(since):
    """Whether a game has shown a picture after that time."""
    try:
        return FRAMES.stat().st_mtime > since
    except OSError:
        return False


def record():
    try:
        return json.loads(RECORD.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def count(variant, **more):
    """Adds to the record of a variant; statistics must never stop a game."""
    counts = record()
    mine = counts.setdefault(variant.id, {"starts": 0, "crashes": 0, "played_seconds": 0})
    for name, value in more.items():
        mine[name] = mine.get(name, 0) + value
    try:
        new = RECORD.with_suffix(".new")
        new.write_text(json.dumps(counts), encoding="utf-8")
        new.replace(RECORD)
    except OSError as error:
        print(f"record: {error}", file=sys.stderr, flush=True)


def prepare(variant, screen=None):
    """Everything before the start, screen is its width and height; returns the game folder."""
    if problem := unavailable(variant):
        raise Problem(problem)
    folder, base_folder = RUN / variant.id, None
    link(folder, variant.source, variant.copy)
    if has_license(variant.game):
        put_license(variant.game, folder)
    if variant.game == "rotwk":
        base_folder = RUN / f"{variant.id}_base"          # ids have no underscore, so no clash with a variant
        link(base_folder, variant.base, variant.copy)
        if has_license("bfme2"):
            put_license("bfme2", base_folder)
    if variant.mod:
        link(RUN / f"{variant.id}_mod", variant.mod, variant.copy)
    prepare_prefix()
    file = PREFIX / "drive_c/keto.reg"
    file.write_text(registry(variant, folder, base_folder), encoding="utf-16")
    wine(r"C:\windows\syswow64\regedit.exe", "/S", r"C:\keto.reg")      # the 32-bit view the games read
    file.unlink()
    files = user_dir(GAMES_KNOWN[variant.game])
    write_options(files / "Options.ini", lan_address(), screen)
    write_nickname(files / "Network.ini", os.environ.get("KETO_USER"))
    ACTIVE.write_text(variant.id + "\n", encoding="utf-8")
    return folder


def launch(variant, folder):
    """Runs the game until the last of its processes ends: the launcher hands over to a second one.

    Returns whether it ended by itself. A crashed game writes DUMP-*.dmp and then waits in a window full of
    registers for a click; nobody needs to see that, so it is closed here.
    """
    for old in folder.glob("DUMP*.dmp"):
        old.unlink()
    mod = ["-mod", windows_path(RUN / f"{variant.id}_mod")] if variant.mod else []
    game = subprocess.Popen(["wine", variant.exe, *mod, *variant.args], cwd=folder, env=wine_env())
    rest = None
    count(variant, starts=1)
    counted = time.monotonic()
    while True:
        if time.monotonic() - counted >= 15:
            count(variant, played_seconds=15)
            counted += 15
        if any(folder.glob("DUMP*.dmp")):
            print(f"{variant.id}: the game crashed, see {folder}/DUMP*.dmp", file=sys.stderr, flush=True)
            subprocess.run(["wineserver", "--kill"], env=wine_env(), check=False)
            game.wait()
            count(variant, crashes=1)
            return False
        if rest is None and game.poll() is not None:
            rest = subprocess.Popen(["wineserver", "--wait"], env=wine_env())
        if rest is not None and rest.poll() is not None:
            return True
        time.sleep(0.5)


def check(folder):
    """Reports for every variant whether its files are complete; returns the exit code."""
    global GAMES
    GAMES = Path(folder)
    try:
        results = {v.id: unavailable(v) for v in catalog()}
    except Problem as error:
        results = {"catalog.json": str(error)}
    for name, problem in results.items():
        print(f"{name}: {problem or 'ok'}")
    return int(any(results.values()))


if __name__ == "__main__":
    sys.exit(check(sys.argv[1] if len(sys.argv) > 1 else GAMES))
