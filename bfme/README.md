# BFME workspace

Start menu for The Battle for Middle-earth 1, 2 and The Rise of the Witch-king with mods, on Wine and DXVK. The image
holds no game files and no keys.

## Share

Mounted read-only at `/games/bfme` (`GAMES_DIR`): `catalog.json`, one folder per clean game and one per patch or mod
with only its own files. The launcher lays them over each other, so nothing is stored twice. A complete game folder as
the only `source` works too. A `d3d9.dll` next to a game is replaced by the one of this image, see `d3d9.c`.

```json
{
  "variants": [
    { "id": "rotwk-edain", "name": "RotWK Edain", "game": "rotwk", "exe": "lotrbfme2ep1.exe",
      "source": ["mods/rotwk-edain", "base-rotwk-2.01"], "base": ["mods/bfme2-edain-assets", "base-bfme2-1.06"] }
  ]
}
```

| Field | Meaning |
|---|---|
| `id` | lower case letters, digits, `.` and `-`; also the name of the folder in the home |
| `game` | `bfme1`, `bfme2` or `rotwk`: registry key and options |
| `source` | game folder on the share, or a list of folders whose files lie over each other: the first one wins |
| `mod` | folder of a mod that is started with `-mod` instead of lying in the game folder |
| `base` | folder, or list of folders, of the BFME 2 that RotWK loads its files from; `base-bfme2-1.06` if not given |
| `exe`, `args` | program in the game folder and its arguments |
| `description` | optional second line in the menu |
| `image` | optional picture for the menu, a file on the share; without it `englishsplash.jpg` of the game |
| `copy` | `true` copies the files into the home instead of linking them |

`python3 bfme.py <folder>` checks the share and names what is missing.

## Building the folders

Once, on a computer with Wine or Windows, not in a workspace, where the share is read-only:

1. Install the games, for example with the All-in-One Launcher of bfmeladder.com.
2. Copy the clean games to `base-bfme1-1.03`, `base-bfme2-1.06` and `base-rotwk-2.01`.
3. Put the files of each patch or mod into a folder of its own below `mods`, with the same paths as in the game folder.
4. Write `catalog.json`, run the check and copy everything to the share.

The patch switcher of that launcher is not for playing: a variant is changed by choosing another folder in the menu.

## Start

The version is picked on Keto's start page: list the variants in `spec.choices` of the template with the same `id`s,
the pick arrives as `KETO_CHOICE` and the game starts at once. After the game, or without a pick, the menu shows.

The menu groups the variants by game and marks the one played last (`active_variant` in the home). Arrow keys choose,
Enter starts. So Keto needs one template for all versions. The game runs in
`games/<id>` in the home, a folder of links to the share: a bind mount would need rights the pod does not have. At every
start the address of `net1`, without it of `eth0`, is written to `Options.ini` for LAN matches,
and the size of the screen as the resolution: with any other one the game does not react to the mouse. The game never
changes it again, so a picked version starts once the browser is connected, and Keto keeps the screen of a template of
the category `Gaming` as large as the player's own, also in a window. The name in the LAN lobby is the Keto user (`KETO_USER`)
until the player changes it in the game.

## Crashes

A crashed game leaves `DUMP-*.dmp` in its folder in the home. The launcher then closes the game and its error window
and goes back to the menu with a friendly line. `d3d9.c` prevents one known crash of the games, see its comment.
It also replaces the mutexes of the game and of its sound library by locks inside the process: without ntsync in the
kernel every step of them goes through the Wine server, and busy moments stood still for one or two seconds.

## Picture and mouse

`d3dx9_27.dll` comes from Microsoft's DirectX package, fetched while the image is built. With the copy Wine brings,
troops and heroes of BFME 2 and RotWK are invisible. DXVK holds the games at 60 pictures a second.

Keto locks the mouse to the picture for templates of the category `Gaming` with the first click. While the player aims
an ability the games hide the pointer; Wine would then hold the real one in place and let it jump back at the edge of the
picture, so the camera ran the wrong way. `d3d9.c` gives them a pointer nobody can see instead, and aiming and scrolling
work with a locked and with a free mouse.

## Statistics

`metrics.py` serves Prometheus numbers on port 9109 of `SELKIES_ADDR`: whether a game runs, its load, the pictures per
second counted by `d3d9.c`, starts, crashes and time per variant (`keto-record.json` in the home), and what BFME 2 and
RotWK write into `<profile>RealTimeStats.ini` at the end of a match. BFME 1 keeps no such file, and the others count only
a skirmish against the computer. `matches.py` therefore reads the head of the recording the game makes of every match
(map, armies, length), counts the orders of the player in it (all, units, buildings, upgrades) and keeps the last 200 in
`keto-matches.json`. Who won, and what was killed or lost, is not in a recording. An NVIDIA card is asked through
`nvidia-smi`: the numbers are those of the whole card, also when several players share it.

## Copy protection

The games from the discs decrypt `lotrbfme.dat` (BFME 1) or `game2.dat` (BFME 2, RotWK) with the serial in the registry
and the volume id of the drive; if that fails, every match ends after about three minutes. BFME 1 2.22 as the
All-in-One Launcher installs it has no such file and ran a match of six minutes without a serial (2026-12-26). BFME 2,
RotWK are not tested; a LAN match of two ran for five minutes. The menu does not ask for a licence, but uses one from `license/<game>/` in the
home:

- `license.reg`: export of the registry key of the game including its subkey `ergc`
- the `.dat` file of the same installation
