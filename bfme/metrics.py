"""Numbers for Prometheus on port 9109 of the address Keto uses: what is played, how well it runs, the matches, and the
statistics the games keep themselves.
"""
import math
import os
import re
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

import bfme
import matches

PORT = 9109
PROC = Path("/proc")
# <army><name> in <profile>RealTimeStats.ini, all without BFME 1, which keeps none
STAT = re.compile(r"(?P<army>\w*?)(?P<stat>AverageGameTime|BestWinStreak|HeroesBuiltRTS|HeroesLostRTS|LongestGameTime"
                  r"|ResourcesGatheredRTS|ResourcesSpentRTS|ShortestGameTime|StructuresCreatedRTS|StructuresKilledRTS"
                  r"|StructuresLostRTS|TimePlayed|UnitsCreatedRTS|UnitsKilledRTS|UnitsLostRTS|WorstLossStreak"
                  r"|(?:Wins|Losses)\w*)")


def line(name, value, **labels):
    text = ",".join('{}="{}"'.format(k, str(v).replace("\\", r"\\").replace('"', r'\"').replace("\n", " "))
                    for k, v in labels.items())
    return f"{name}{{{text}}} {value}"


def snake(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name.removesuffix("RTS")).lower()


def profiles():
    """What the games wrote: one line per game, profile, army and statistic."""
    for game, known in bfme.GAMES_KNOWN.items():
        for path in sorted(bfme.user_dir(known).glob("*RealTimeStats.ini")):
            for row in path.read_text(encoding="latin-1").splitlines():
                key, _, value = (part.strip() for part in row.partition("="))
                found = STAT.fullmatch(key)
                try:
                    number = float(value)
                except ValueError:
                    continue                     # "1.#INF" of the games, and texts
                if found and math.isfinite(number):
                    yield line("bfme_profile", number, player=player(), game=game, army=found["army"] or "all",
                               profile=path.name.removesuffix("RealTimeStats.ini"), stat=snake(found["stat"]))


def player():
    return os.environ.get("KETO_USER", "")


def processes():
    """The games that run, found by their program below the folder the launcher made."""
    for folder in PROC.glob("[0-9]*"):
        try:
            command = (folder / "cmdline").read_bytes().split(b"\0")[0].decode("latin-1").lower()
            if command.endswith(".exe") and r"\games" + "\\" in command:
                yield folder
        except OSError:
            continue


def load(folder):
    """CPU seconds, memory in bytes, threads and nanoseconds on the graphics card of a process."""
    fields = (folder / "stat").read_text().rsplit(")", 1)[1].split()
    ticks = os.sysconf("SC_CLK_TCK")
    clients = {}
    for path in (folder / "fdinfo").iterdir():
        try:
            info = dict(row.split(":", 1) for row in path.read_text().splitlines() if ":" in row)
        except OSError:
            continue
        if "drm-client-id" in info:              # the same client behind several files counts once
            clients[info.get("drm-pdev"), info["drm-client-id"]] = sum(
                int(v.split()[0]) for k, v in info.items() if re.fullmatch("drm-engine-(render|gfx)", k))
    return (int(fields[11]) + int(fields[12])) / ticks, int(fields[21]) * os.sysconf("SC_PAGE_SIZE"), \
        int(fields[17]), sum(clients.values())


class Pictures:
    """The guard names the longest picture of every second. This keeps the longest one until Prometheus asks."""
    def __init__(self):
        self.longest = 0
        self.lock = threading.Lock()

    def look(self):
        """All pictures, and how many took over 50, 100 and 250 ms; nothing while no game draws."""
        if time.time() - bfme.FRAMES.stat().st_mtime > 10:
            return None
        frames, longest, *slow = bfme.FRAMES.read_text().split()
        with self.lock:
            self.longest = max(self.longest, float(longest))
        return int(frames), [int(n) for n in slow]

    def take(self):
        with self.lock:
            longest, self.longest = self.longest, 0
        return longest

    def watch(self):
        while True:
            try:
                self.look()
            except (OSError, ValueError):
                pass
            time.sleep(0.5)


PICTURES = Pictures()


def running():
    variant = bfme.ACTIVE.read_text(encoding="utf-8").strip() if bfme.ACTIVE.is_file() else ""
    total = [0, 0, 0, 0]
    alive = False
    for folder in processes():
        try:
            total = [a + b for a, b in zip(total, load(folder))]
            alive = True
        except (OSError, ValueError, IndexError):
            continue
    yield line("bfme_game_running", int(alive), player=player(), variant=variant)
    yield line("bfme_watched", int(bfme.watched()), player=player())
    if not alive:
        return
    labels = {"player": player(), "variant": variant}
    yield line("bfme_game_cpu_seconds_total", total[0], **labels)
    yield line("bfme_game_memory_bytes", total[1], **labels)
    yield line("bfme_game_threads", total[2], **labels)
    if total[3]:                                 # only some drivers tell
        yield line("bfme_game_gpu_seconds_total", total[3] / 1e9, **labels)
    try:
        if drawn := PICTURES.look():
            yield line("bfme_game_frames_total", drawn[0], **labels)
            yield line("bfme_game_longest_frame_seconds", PICTURES.take() / 1000, **labels)
            for limit, number in zip((0.05, 0.1, 0.25), drawn[1]):
                yield line("bfme_game_slow_frames_total", number, over=limit, **labels)
    except (OSError, ValueError):
        pass


def card():
    """The NVIDIA card with everything that runs on it; the driver tells nothing about a single game."""
    try:
        told = subprocess.run(["nvidia-smi", "--query-gpu=name,utilization.gpu,utilization.encoder,temperature.gpu",
                               "--format=csv,noheader,nounits"], capture_output=True, text=True, timeout=5, check=True).stdout
    except (OSError, subprocess.SubprocessError):
        return                                   # another card, or none
    for row in told.splitlines():
        name, *numbers = (part.strip() for part in row.split(","))
        for metric, number, scale in zip(("busy_ratio", "encoder_ratio", "temperature_celsius"), numbers, (100, 100, 1)):
            if number.isdigit():
                yield line(f"bfme_card_{metric}", int(number) / scale, player=player(), card=name)


def history():
    """Counted by the launcher over all sessions, they lie in the home."""
    for variant, counts in bfme.record().items():
        for name, value in counts.items():
            yield line(f"bfme_{name}_total", value, player=player(), variant=variant)


def fought():
    """One line per match with its length; the time of its start keeps two of them apart."""
    variant = next((v for v in bfme.catalog() if v.id == bfme.active()), None)
    known = matches.collect(variant.id, bfme.GAMES_KNOWN[variant.game]) if variant else matches.played()
    for m in matches.recent(known):
        labels = {"player": player(), "variant": m["variant"], "map": m["map"], "army": m["army"], "against": m["against"],
                  "began": time.strftime("%Y-%m-%d %H:%M", time.localtime(m["began"]))}
        yield line("bfme_match_seconds", m["seconds"], **labels)
        for kind, number in m.get("counts", {}).items():
            yield line("bfme_match_ordered", number, kind=kind, **labels)


def page():
    out = []
    for part in (running, card, history, fought, profiles):
        try:
            out += part()
        except (OSError, ValueError, KeyError, bfme.Problem) as error:   # one unreadable file must not take the rest along
            print(f"metrics: {error}", file=sys.stderr, flush=True)
    return "\n".join([*out, ""])


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        body = page().encode() if self.path == "/metrics" else b""
        self.send_response(200 if body else 404)
        self.send_header("Content-Type", "text/plain; version=0.0.4; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    threading.Thread(target=PICTURES.watch, daemon=True).start()
    HTTPServer((os.environ.get("SELKIES_ADDR") or "0.0.0.0", PORT), Handler).serve_forever()
