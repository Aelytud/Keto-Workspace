# BFME workspace

Start menu for The Battle for Middle-earth 1, 2 and The Rise of the Witch-king with mods, on Wine and DXVK. The image
holds no game files and no keys.

## Share

Mounted read-only at `/games/bfme` (`GAMES_DIR`): `catalog.json` and one complete game folder per variant. Mods that
exclude each other, such as Edain and Age of the Ring, each get a folder of their own.

```json
{
  "variants": [
    { "id": "rotwk-edain", "name": "RotWK Edain", "game": "rotwk", "source": "mod-edain", "exe": "lotrbfme2ep1.exe" }
  ]
}
```

| Field | Meaning |
|---|---|
| `id` | lower case letters, digits, `.` and `-`; also the name of the folder in the home |
| `game` | `bfme1`, `bfme2` or `rotwk`: registry key and options |
| `source` | game folder on the share |
| `base` | folder of the BFME 2 that RotWK loads its files from; `base-bfme2-1.06` if not given |
| `exe`, `args` | program in the game folder and its arguments |
| `description` | optional second line in the menu |
| `image` | optional picture for the menu, a file on the share; without it `englishsplash.jpg` of the game |
| `copy` | `true` copies the files into the home instead of linking them |

`python3 bfme.py <folder>` checks the share and names what is missing.

## Building the folders

Once, on a computer with Wine or Windows, not in a workspace, where the share is read-only:

1. Install the games, for example with the All-in-One Launcher of bfmeladder.com.
2. Copy the clean BFME 2 1.06 to `base-bfme2-1.06` and the clean RotWK 2.01 to `base-rotwk-2.01`.
3. Copy the clean folder once per mod or patch (`mod-edain`, `mod-aotr`, `patch-2.02`, `bfme1-2.22`) and install into it.
4. Write `catalog.json`, run the check and copy everything to the share.

The patch switcher of that launcher is not for playing: a variant is changed by choosing another folder in the menu.

## Start

The version is picked on Keto's start page: list the variants in `spec.choices` of the template with the same `id`s,
the pick arrives as `KETO_CHOICE` and the game starts at once. After the game, or without a pick, the menu shows.

The menu groups the variants by game and marks the one played last (`active_variant` in the home). Arrow keys choose,
Enter starts. So Keto needs one template for all versions. The game runs in
`games/<id>` in the home, a folder of links to the share: a bind mount would need rights the pod does not have. At every
start the address of `net1`, without it of `eth0`, is written to `Options.ini` for LAN matches,
and the size of the browser window as the resolution: with any other one the game does not react to the mouse. After
resizing the window, start the game again. The name in the LAN lobby is the Keto user (`KETO_USER`)
until the player changes it in the game.

## Crashes

A crashed game leaves `DUMP-*.dmp` in its folder in the home. The launcher then closes the game and its error window
and goes back to the menu with a friendly line. `d3d9.c` prevents one known crash of the games, see its comment.

## Copy protection

The games from the discs decrypt `lotrbfme.dat` (BFME 1) or `game2.dat` (BFME 2, RotWK) with the serial in the registry
and the volume id of the drive; if that fails, every match ends after about three minutes. BFME 1 2.22 as the
All-in-One Launcher installs it has no such file and ran a match of six minutes without a serial (2026-12-26). BFME 2,
RotWK are not tested; a LAN match of two ran for five minutes. The menu does not ask for a licence, but uses one from `license/<game>/` in the
home:

- `license.reg`: export of the registry key of the game including its subkey `ergc`
- the `.dat` file of the same installation
