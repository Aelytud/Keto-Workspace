"""The matches somebody played, read from the recordings the games make of every one of them. The games themselves only
keep statistics of profiles that play against the computer to the end.
"""
import json
import re
import struct
import time

import bfme

KEEP = 200
COMPUTER = {"E": "Easy", "M": "Medium", "H": "Hard", "B": "Brutal"}
# Orders in a recording: what a player asks for, and what takes it back again
ORDERS = {"units": (1047, 1048), "upgrades": (1045, 1046), "buildings": (1050, None)}
ARGUMENTS = {0: 4, 1: 4, 2: 1, 3: 4, 4: 4, 5: 4, 6: 12, 7: 12, 8: 16, 9: 4, 10: 4}      # bytes per type
FIRST = 3                                        # number of the first player in the orders
HEADER = re.compile(rb"M=(?P<map>[^;]*);.*?;S=(?P<slots>[^\0]*?):?;?\0(?P<own>-?\d+)\0", re.S)


def armies(*folders):
    """The armies in the order the game numbers them; of files with the same name the first archive wins."""
    for path in [p for folder in folders for p in sorted(folder.glob("*.big"), key=lambda p: p.name.lower())]:
        try:
            with path.open("rb") as file:
                kind, _, count, size = struct.unpack(">4sIII", file.read(16))
                if not kind.startswith(b"BIG") or size > 32 << 20:
                    continue
                index = file.read(size)
                at = index.lower().find(b"data\\ini\\playertemplate.ini\0")
                if at < 8:
                    continue
                file.seek(struct.unpack_from(">I", index, at - 8)[0])
                text = file.read(struct.unpack_from(">I", index, at - 4)[0]).decode("latin-1")
        except (OSError, struct.error):
            continue
        return [name.removeprefix("Faction").replace("Wild", "Goblins") for name in re.findall(r"^\s*PlayerTemplate\s+(\S+)", text, re.M)]
    return []


def read(path):
    """What the head of a recording says; None while the match runs or for a file that is none."""
    with path.open("rb") as file:
        raw = file.read(16384)
    found = HEADER.search(raw)
    if raw[:4] != b"BFME" or not found:
        return None
    began, ended = struct.unpack_from("<II", raw, 8)
    if not began < ended < began + 86400:
        return None
    slots = [s.split(",") for s in found["slots"].decode("utf-8", "replace").split(":") if s[:1] in "HC"]
    own = int(found["own"])
    if not 0 <= own < len(slots) or slots[own][0][0] != "H":
        return None

    def number(slot):                            # behind name, address, port, state and colour; computers have no address
        return int(slot[5] if slot[0][0] == "H" else slot[2])

    others = [s[0][1:] if s[0][0] == "H" else COMPUTER.get(s[0][1:], "") + " computer"
              for i, s in enumerate(slots) if i != own]
    return {"began": began, "seconds": ended - began, "army": number(slots[own]), "against": ", ".join(sorted(others)),
            "map": re.sub(r"^.*/(map )?(mp |wor )?", "", found["map"].decode("latin-1")).title()}


def orders(raw, at):
    """Player and kind of every order from there to the end of the recording; None if it does not add up."""
    found, last = [], 0
    while at < len(raw):
        try:
            frame, kind, player, types = struct.unpack_from("<IIIB", raw, at)
            if frame < last or kind > 5000 or player > 40 or types > 20:
                return None
            at, last = at + 13 + 2 * types, frame
            at += sum(ARGUMENTS[raw[i]] * raw[i + 1] for i in range(at - 2 * types, at, 2))
        except (struct.error, IndexError, KeyError):
            return None
        found.append((player, kind))
    return found if at == len(raw) else None


def ordered(path):
    """What the player asked for in a finished match; empty if the recording cannot be read to its end."""
    raw = path.read_bytes()
    head = HEADER.search(raw)
    # The heroes of the players lie between the head and the first order, their length is not known
    every = head and next((o for at in range(head.end(), min(head.end() + 16384, len(raw))) if (o := orders(raw, at))), None)
    mine = [kind for player, kind in every or [] if player == FIRST + int(head["own"])]
    if not mine:
        return {}
    # Below 1041 a player only selects, 1098 is the check that all computers still agree, 1121 comes without a player's doing
    return {"orders": sum(kind > 1040 and kind not in (1098, 1121) for kind in mine)} | {
        name: max(0, mine.count(asked) - mine.count(back)) for name, (asked, back) in ORDERS.items()}


def played():
    try:
        return list(json.loads(bfme.MATCHES.read_text()))
    except (OSError, ValueError, TypeError):
        return []


def collect(variant, game):
    """Adds the last match to the list in the home once it is over: the next one takes the place of its recording."""
    folder = bfme.user_dir(game) / "Replays"
    newest = max(folder.glob("*Replay"), key=lambda p: p.stat().st_mtime, default=None)
    match = newest and read(newest)
    known = played()
    if not match:
        return known
    same = next((m for m in known if m["began"] == match["began"]), None)
    if same and "counts" in same:
        return known
    match["counts"] = ordered(newest)
    names = armies(bfme.RUN / f"{variant}_mod", bfme.RUN / variant)
    match["army"] = names[match["army"]] if 0 <= match["army"] < len(names) else "Random"
    known = [*(m for m in known if m is not same), match | {"variant": variant}][-KEEP:]
    part = bfme.MATCHES.with_suffix(".part")
    part.write_text(json.dumps(known))
    part.replace(bfme.MATCHES)
    return known


def recent(matches, days=30):
    return [m for m in matches if m["began"] > time.time() - days * 86400][-50:]
