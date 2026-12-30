"""python3 -m unittest discover bfme"""
import os
import json
import struct
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest import mock

import bfme
import matches
import metrics


class Launcher(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        bfme.GAMES, bfme.LICENSES, bfme.RUN = root / "share", root / "license", root / "run"
        bfme.PREFIX, bfme.ACTIVE, bfme.RECORD = root / "wine", root / "active_variant", root / "record.json"
        for name, text in {"base/Game.exe": "old", "base/Data/a.big": "a", "mod/lotrbfme2ep1.exe": "ep1",
                           "base/GAME2.DAT": "foreign", "base-bfme2-1.06/LotrBfme2.exe": "bfme2"}.items():
            path = bfme.GAMES / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)

    def test_links_leave_the_share_untouched(self):
        target = bfme.RUN / "x"
        for copy in (False, True):
            bfme.link(target, "base", copy)
            self.assertEqual({p.relative_to(target).as_posix(): p.read_text() for p in target.rglob("*.*")
                              if p.is_file() and p.name != ".source.json"},
                             {"Game.exe": "old", "Data/a.big": "a", "GAME2.DAT": "foreign"})
            self.assertEqual((target / "Game.exe").is_symlink(), not copy)

    def test_the_record_adds_up_and_survives_a_broken_file(self):
        variant = bfme.Variant(id="v", name="V", game="bfme2", source="base", exe="game.exe")
        bfme.RECORD.write_text("{broken")
        bfme.count(variant, starts=1)
        bfme.count(variant, played_seconds=15)
        bfme.count(variant, played_seconds=15, crashes=1)
        self.assertEqual(bfme.record(), {"v": {"starts": 1, "crashes": 1, "played_seconds": 30}})

    def test_drawing_ignores_the_last_game(self):
        frames = bfme.PREFIX.parent / "frames"
        with mock.patch.object(bfme, "FRAMES", frames):
            self.assertFalse(bfme.drawing(0))
            frames.write_text("1 16.0")
            os.utime(frames, (100, 100))
            self.assertTrue(bfme.drawing(99))
            self.assertFalse(bfme.drawing(101))

    def test_statistics_of_the_games_become_numbers(self):
        folder = bfme.user_dir(bfme.GAMES_KNOWN["rotwk"])
        folder.mkdir(parents=True)
        (folder / "teRealTimeStats.ini").write_text(
            "ElvesAverageGameTime = 1.#INF\r\nElvesUnitsKilledRTS = 12\r\nElvesTimePlayed = 280\r\n"
            "MenWinsVsAI = 3\r\nFavoriteSide = Elves\r\nUseMapListTooltips = 1\r\n")
        with mock.patch.dict("os.environ", {"KETO_USER": 'a"b'}):
            rows = list(metrics.profiles())
        self.assertEqual(rows[0], 'bfme_profile{player="a\\"b",game="rotwk",army="Elves",profile="te",stat="units_killed"} 12.0')
        self.assertEqual([r.split("stat=")[1] for r in rows],
                         ['"units_killed"} 12.0', '"time_played"} 280.0', '"wins_vs_ai"} 3.0'])

    def test_a_recording_becomes_a_match(self):
        bfme.MATCHES = bfme.PREFIX.parent / "matches.json"
        game = bfme.GAMES_KNOWN["rotwk"]
        folder = bfme.user_dir(game) / "Replays"
        folder.mkdir(parents=True)
        file = folder / "Last Replay.BfME2Replay"
        head = (b"\0L\0a\0s\0t\0\0;M=387maps/map mp carnen mire;MC=E6CB7479;MS=786408;SI=-1;GR=1 0 1 100 ;"
                b"S=Hme,A630004,8094,TT,5,1,-1,-1,0,1,22:CE,-1,-1,-1,-1,0,1:Hyou,A630005,8094,TT,5,0,-1:X:X:X;\x000\0\x1a")
        file.write_bytes(b"BFME2RPL" + struct.pack("<II", 1000, 0) + head)
        self.assertEqual(matches.collect("v", game), [])          # still running
        text = b"PlayerTemplate FactionMen\nEnd\nPlayerTemplate FactionWild\nEnd\n"
        name = b"data\\ini\\playertemplate.ini\0"
        size = 16 + 8 + len(name)
        (bfme.RUN / "v").mkdir(parents=True)
        (bfme.RUN / "v/_a.big").write_bytes(b"BIGF" + struct.pack(">III", 0, 1, size) + struct.pack(">II", size, len(text))
                                            + name + text)
        file.write_bytes(b"BFME2RPL" + struct.pack("<II", 1000, 1928) + head)
        for _ in range(2):                                        # counted once, however often somebody asks
            self.assertEqual(matches.collect("v", game), [
                {"began": 1000, "seconds": 928, "army": "Goblins", "against": "Easy computer, you", "map": "Carnen Mire",
                 "counts": {}, "variant": "v"}])
        file.write_bytes(b"something else")
        self.assertEqual(len(matches.collect("v", game)), 1)

    def test_orders_of_the_player_are_counted_once_the_match_is_over(self):
        def order(frame, kind, player, *arguments):
            return struct.pack("<IIIB", frame, kind, player, len(arguments)) + b"".join(
                bytes([a, 1]) for a in arguments) + b"".join(b"\1" * matches.ARGUMENTS[a] for a in arguments)

        bfme.MATCHES = bfme.PREFIX.parent / "matches.json"
        game = bfme.GAMES_KNOWN["rotwk"]
        folder = bfme.user_dir(game) / "Replays"
        folder.mkdir(parents=True)
        body = b"".join([order(1, 1001, 4, 2, 3), order(5, 1047, 4, 2, 0, 0), order(5, 1047, 4, 2, 0, 0), order(6, 1048, 4, 2, 0),
                         order(7, 1050, 4, 0, 6, 1), order(7, 1050, 3, 0, 6, 1), order(8, 1098, 4, 0), order(9, 1060, 4, 8)])
        raw = (b"BFME2RPL" + struct.pack("<II", 1000, 1928) + b"\0;M=1maps/map mp x;MC=1;S=Hyou,A,1,TT,5,0:Hme,B,1,TT,5,1:X;\x001\0"
               + b"heroes of any length" + body)
        file = folder / "Last Replay.BfME2Replay"
        file.write_bytes(raw)
        # A match an older version kept without counts gets them while its recording is still there
        bfme.MATCHES.write_text('[{"began": 1000, "seconds": 928, "variant": "v"}]')
        known = matches.collect("v", game)
        self.assertEqual([m["counts"] for m in known], [{"orders": 5, "units": 1, "upgrades": 0, "buildings": 1}])
        file.write_bytes(raw[:-3])
        self.assertEqual(matches.ordered(file), {})

    def test_an_nvidia_card_is_told_apart_from_none(self):
        told = mock.Mock(stdout="NVIDIA GeForce GTX 1080, 42, [N/A], 61\n")
        with mock.patch.object(metrics.subprocess, "run", return_value=told):
            self.assertEqual([row.split("{")[0] + row.split("}")[1] for row in metrics.card()],
                             ["bfme_card_busy_ratio 0.42", "bfme_card_temperature_celsius 61.0"])
        with mock.patch.object(metrics.subprocess, "run", side_effect=FileNotFoundError):
            self.assertEqual(list(metrics.card()), [])

    def test_the_longest_picture_stays_until_somebody_asks(self):
        bfme.FRAMES = bfme.PREFIX.parent / "frames"
        pictures = metrics.Pictures()
        for text in ("100 812.5 3 2 1", "160 17.0 3 2 1"):
            bfme.FRAMES.write_text(text)
            pictures.look()
        self.assertEqual(pictures.look(), (160, [3, 2, 1]))
        self.assertEqual([pictures.take(), pictures.take()], [812.5, 0])

    def test_the_page_stands_without_a_game(self):
        with mock.patch.object(metrics, "PROC", bfme.PREFIX):
            text = metrics.page()
        self.assertIn('bfme_game_running{player="",variant=""} 0', text)

    def test_the_start_waits_for_the_size_of_the_browser(self):
        now = [0]
        settled = bfme.Settled(lambda: now[0])
        small, large = (1920, 1080), (1920, 1200)
        steps = [(0, small, False, False), (90, large, False, False), (91, small, True, False), (92, large, True, False),
                 (95, large, True, False), (96, large, True, True)]
        for at, size, watched, ready in steps:
            now[0] = at
            self.assertEqual(settled.look(size, watched), ready, at)
        settled = bfme.Settled(lambda: now[0])
        for at, watched, ready in [(0, True, False), (11, True, False), (12, True, True), (13, False, False), (14, True, False)]:
            now[0] = at
            self.assertEqual(settled.look(small, watched), ready, at)

    def test_only_a_standing_connection_counts_as_watching(self):
        table = bfme.PREFIX.parent / "tcp"
        for state, port, expected in [("0A", "0BB8", False), ("01", "0BB9", False), ("01", "0BB8", True)]:
            table.write_text(f"  sl  local rem st\n   0: 0100007F:{port} 0100007F:D431 {state} 00000000:0\n")
            self.assertEqual(bfme.watched([table, "/missing"]), expected)

    def test_link_keeps_an_unchanged_folder_and_rebuilds_a_changed_one(self):
        target = bfme.RUN / "x"
        bfme.link(target, "base")
        (target / "written.txt").write_text("by the game")
        bfme.link(target, "base")
        self.assertTrue((target / "written.txt").exists())
        bfme.link(target, "mod")
        self.assertFalse((target / "Game.exe").exists())

    def test_layers_the_first_one_wins(self):
        target = bfme.RUN / "x"
        (bfme.GAMES / "patch").mkdir()
        (bfme.GAMES / "patch/game.EXE").write_text("new")
        bfme.link(target, ["patch", "base"])
        self.assertEqual({p.name: p.read_text() for p in target.iterdir() if p.is_symlink()},
                         {"game.EXE": "new", "GAME2.DAT": "foreign"})
        self.assertEqual((target / "Data/a.big").read_text(), "a")
        layered = bfme.Variant(id="r", name="R", game="bfme1", source=["patch", "base"], exe="game.exe", mod="none")
        self.assertIn("none is missing", bfme.unavailable(layered))
        self.assertEqual(bfme.unavailable(replace(layered, mod="mod")), "")

    def test_files_that_are_missing_are_named(self):
        rotwk = bfme.Variant(id="r", name="R", game="rotwk", source="mod", exe="LOTRBFME2EP1.EXE")
        self.assertEqual(bfme.unavailable(rotwk), "")
        for change, text in (({"source": "none"}, "none is missing"), ({"exe": "x.exe"}, "x.exe is missing"),
                             ({"base": "base"}, "needs BFME 2")):
            self.assertIn(text, bfme.unavailable(replace(rotwk, **change)))

    def test_prepare_without_a_licence_registers_both_games_and_remembers_the_choice(self):
        written = []
        rotwk = bfme.Variant(id="r", name="R", game="rotwk", source="mod", exe="lotrbfme2ep1.exe")
        (bfme.PREFIX / "drive_c").mkdir(parents=True)
        self.assertEqual(bfme.active(), "")
        with mock.patch.object(bfme, "prepare_prefix"), mock.patch.object(bfme, "wine", lambda *a: written.append(
                (bfme.PREFIX / "drive_c/keto.reg").read_text(encoding="utf-16"))):
            self.assertEqual(bfme.prepare(rotwk), bfme.RUN / "r")
        self.assertIn("App Paths\\lotrbfme2.exe]", written[0])
        self.assertIn("Rise of the Witch-king]", written[0])
        self.assertIn("Battle for Middle-earth II]", written[0])
        self.assertNotIn("ergc", written[0])
        self.assertEqual(bfme.active(), "r")

    def test_bfme2_patches_with_the_engine_of_rotwk_find_bfme2(self):
        patch = bfme.Variant(id="p", name="P", game="bfme2", source="base", exe="lotrbfme2.exe")
        text = bfme.registry(patch, bfme.RUN / "p", None)
        self.assertIn("App Paths\\lotrbfme2.exe]", text)
        self.assertNotIn("Witch-king", text)
        bfme1 = replace(patch, game="bfme1")
        self.assertNotIn("App Paths", bfme.registry(bfme1, bfme.RUN / "p", None))

    def test_own_dxvk_of_a_patch_is_replaced(self):
        (bfme.GAMES / "patch").mkdir()
        (bfme.GAMES / "patch/D3D9.dll").write_text("theirs")
        guard = bfme.GAMES / "guard"
        guard.write_text("ours")
        with mock.patch.dict(bfme.DLLS, {"d3d9.dll": guard}):
            bfme.link(bfme.RUN / "x", ["patch", "base"])
        self.assertEqual((bfme.RUN / "x/D3D9.dll").read_text(), "ours")

    def test_license_is_a_real_file_and_the_share_stays_untouched(self):
        (bfme.LICENSES / "rotwk").mkdir(parents=True)
        (bfme.LICENSES / "rotwk/game2.dat").write_text("own")
        self.assertFalse(bfme.has_license("rotwk"))
        target = bfme.RUN / "x"
        bfme.link(target, "base")
        bfme.put_license("rotwk", target)
        self.assertFalse((target / "GAME2.DAT").exists())
        self.assertEqual((target / "game2.dat").read_text(), "own")
        self.assertEqual((bfme.GAMES / "base/GAME2.DAT").read_text(), "foreign")

    def test_serial_from_a_windows_export(self):
        folder = bfme.LICENSES / "rotwk"
        folder.mkdir(parents=True)
        text = ('Windows Registry Editor Version 5.00\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\X]\r\n'
                '@="WRONG"\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\X\\ergc]\r\n@="TEST0SERIAL"\r\n')
        for encoding in ("utf-16", "utf-8"):
            (folder / "license.reg").write_bytes(text.encode(encoding))
            self.assertEqual(bfme.read_serial("rotwk"), "TEST0SERIAL")
        (folder / "license.reg").write_text("[X]\n")
        with self.assertRaises(bfme.Problem):
            bfme.read_serial("rotwk")

    def test_options_keep_settings_and_follow_the_address(self):
        path = bfme.RUN / "Options.ini"
        bfme.write_options(path, "10.99.0.5")
        self.assertIn("Resolution = 1920 1080", path.read_text())
        path.write_text("Resolution = 1280 720\nIPAddress = 1.2.3.4\n")
        bfme.write_options(path, "10.99.0.6")
        self.assertEqual(path.read_text().split("\n"), ["Resolution = 1280 720", "IPAddress = 10.99.0.6",
                                                        "GameSpyIPAddress = 10.99.0.6", ""])
        bfme.write_options(path, None, (1700, 850))
        self.assertIn("Resolution = 1700 850", path.read_text())

    def test_nickname_is_set_once(self):
        path = bfme.RUN / "Network.ini"
        bfme.write_nickname(path, "Jo-é")
        self.assertEqual(path.read_text(), "UserName = J_00o_00_2D_00_E9_00\n")
        bfme.write_nickname(path, "other")
        self.assertIn("J_00", path.read_text())

    def test_catalog(self):
        file = bfme.GAMES / "catalog.json"
        entry = {"id": "rotwk-2.02", "name": "RotWK 2.02", "game": "rotwk", "source": "base", "exe": "Game.exe"}
        file.write_text(json.dumps({"variants": [entry]}))
        self.assertEqual(bfme.catalog()[0].name, "RotWK 2.02")
        for bad in ({"id": "../x"}, {"game": "other"}, {"unknown": 1}, {"source": ""}, {"source": "../outside"}):
            file.write_text(json.dumps({"variants": [{**entry, **bad}]}))
            with self.assertRaises(bfme.Problem):
                bfme.catalog()
        with self.assertRaises(bfme.Problem):
            bfme.share_path("../outside")


if __name__ == "__main__":
    unittest.main()
