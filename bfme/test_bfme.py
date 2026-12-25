"""python3 -m unittest discover bfme"""
import json
import tempfile
import unittest
from pathlib import Path

import bfme


class Launcher(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        bfme.GAMES, bfme.LICENSES, bfme.RUN = root / "share", root / "license", root / "run"
        for name, text in {"base/Game.exe": "old", "base/Data/a.big": "a", "mod/data/A.BIG": "mod",
                           "mod/data/b.big": "b", "base/GAME2.DAT": "foreign"}.items():
            path = bfme.GAMES / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)

    def test_layers_replace_files_ignoring_case(self):
        target = bfme.RUN / "x"
        for copy in (False, True):
            bfme.merge(target, ["base", "mod"], copy)
            self.assertEqual({p.relative_to(target).as_posix(): p.read_text() for p in target.rglob("*.*")
                              if p.is_file() and p.name != ".layers.json"},
                             {"Game.exe": "old", "Data/a.big": "mod", "Data/b.big": "b", "GAME2.DAT": "foreign"})
            self.assertEqual((target / "Game.exe").is_symlink(), not copy)

    def test_merge_keeps_an_unchanged_folder_and_rebuilds_a_changed_one(self):
        target = bfme.RUN / "x"
        bfme.merge(target, ["base"])
        (target / "written.txt").write_text("by the game")
        bfme.merge(target, ["base"])
        self.assertTrue((target / "written.txt").exists())
        bfme.merge(target, ["mod"])
        self.assertFalse((target / "Game.exe").exists())

    def test_license_is_a_real_file_and_the_share_stays_untouched(self):
        (bfme.LICENSES / "rotwk").mkdir(parents=True)
        (bfme.LICENSES / "rotwk/game2.dat").write_text("own")
        self.assertEqual(bfme.license_missing("rotwk"), ["license.reg"])
        target = bfme.RUN / "x"
        bfme.merge(target, ["base"])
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

    def test_catalog(self):
        file = bfme.GAMES / "catalog.json"
        entry = {"id": "rotwk-2.02", "name": "RotWK 2.02", "game": "rotwk", "layers": ["base"], "exe": "Game.exe"}
        file.write_text(json.dumps({"variants": [entry]}))
        self.assertEqual(bfme.catalog()[0].name, "RotWK 2.02")
        for bad in ({"id": "../x"}, {"game": "other"}, {"unknown": 1}, {"layers": []}):
            file.write_text(json.dumps({"variants": [{**entry, **bad}]}))
            with self.assertRaises(bfme.Problem):
                bfme.catalog()
        with self.assertRaises(bfme.Problem):
            bfme.share_path("../outside")


if __name__ == "__main__":
    unittest.main()
