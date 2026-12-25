# BFME workspace

Start menu for The Battle for Middle-earth 1, 2 and The Rise of the Witch-king with mods, on Wine and DXVK. The image
holds no game files and no keys; every player needs a licence of their own for each game.

## Share

Mounted read-only at `/games` (`GAMES_DIR`): the game folders and `catalog.json`.

```json
{
  "variants": [
    {
      "id": "rotwk-2.02",
      "name": "RotWK 2.02",
      "description": "Version 9.8.8",
      "game": "rotwk",
      "layers": ["rotwk-2.02-9.8.8"],
      "base": ["bfme2-1.06"],
      "exe": "lotrbfme2ep1.exe"
    }
  ]
}
```

| Field | Meaning |
|---|---|
| `id` | lower case letters, digits, `.` and `-`; also the name of the folder in the home |
| `game` | `bfme1`, `bfme2` or `rotwk`: licence, registry key and options |
| `layers` | folders on the share, a later one replaces files of an earlier one, so a mod is a layer on its game |
| `base` | layers of the BFME 2 that RotWK needs |
| `exe`, `args` | program in the merged folder and its arguments |
| `copy` | `true` copies the files into the home instead of linking them |

## Licence

Install each game once with the player's key on Windows, then put two files into `license/<game>/` in the home:

- `license.reg`: export of the registry key of the game including its subkey `ergc`
- `lotrbfme.dat` for `bfme1`, `game2.dat` for `bfme2` and `rotwk`

Only the serial is taken from the export. Both files belong together, otherwise a match ends after 3:30 minutes.

## LAN

At every start the address of `net1`, without it of `eth0`, is written to `Options.ini`.
