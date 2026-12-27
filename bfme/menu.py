"""Start menu: one card per variant of catalog.json, grouped by game. Arrow keys choose, Enter or a click starts.

People who only want to play see this, so it names no files, folders or error codes; those go to the log.
"""
import os
import subprocess
import sys
import threading
import time
from pathlib import Path

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GdkPixbuf, GLib, Gtk, Pango  # noqa: E402

import bfme  # noqa: E402

CARD, COVER = 300, 188
# Colours and type of Keto (kit tokens, dark)
CSS = b"""
* { font-family: "IBM Plex Sans", "Liberation Sans"; color: #f5f5f5; -gtk-icon-shadow: none; text-shadow: none; }
window { background: #030303; }
scrolledwindow, viewport, flowbox { background: transparent; }
.title { font-size: 34px; font-weight: 600; letter-spacing: -0.5px; }
.lead { font-size: 16px; color: #a1a1a1; }
.group { font-size: 14px; color: #a1a1a1; }
.card { padding: 0; background: #0f0f0f; border: 1px solid #262626; border-radius: 12px; box-shadow: none;
        outline: none; transition: border-color 120ms ease, background 120ms ease; }
.card:hover { background: #181818; border-color: #4a4a4a; }
.card:focus { background: #181818; border-color: #f5f5f5; box-shadow: 0 0 0 1px #f5f5f5; }
.card:disabled { opacity: 0.45; }
.name { font-size: 16px; font-weight: 600; }
.note { font-size: 13px; color: #a1a1a1; }
.tag { font-size: 12px; font-weight: 500; color: #f5f5f5; background: rgba(3, 3, 3, 0.78); border-radius: 6px;
       padding: 3px 8px; }
.notice { background: #0f0f0f; border: 1px solid #333333; border-radius: 12px; padding: 14px 18px; font-size: 14px; }
.again { padding: 8px 18px; font-size: 14px; font-weight: 500; background: #f5f5f5; border: 0; border-radius: 8px;
         box-shadow: none; }
.again label { color: #030303; }
progressbar trough { min-height: 2px; background: #262626; border: 0; border-radius: 1px; }
progressbar progress { min-height: 2px; background: #f5f5f5; border: 0; border-radius: 1px; }
scrollbar { background: transparent; border: 0; }
scrollbar slider { background: #333333; border: 0; border-radius: 4px; min-width: 6px; }
"""


def label(text, style, **props):
    widget = Gtk.Label(label=text, xalign=0, wrap=True, wrap_mode=Pango.WrapMode.WORD_CHAR, **props)
    widget.get_style_context().add_class(style)
    return widget


def rounded(cr, x, y, w, h, r, bottom=True):
    low = r if bottom else 0
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -1.5708, 0)
    cr.arc(x + w - low, y + h - low, low, 0, 1.5708) if low else cr.line_to(x + w, y + h)
    cr.arc(x + low, y + h - low, low, 1.5708, 3.14159) if low else cr.line_to(x, y + h)
    cr.arc(x + r, y + r, r, 3.14159, 4.71239)
    cr.close_path()


class Cover(Gtk.DrawingArea):
    """The picture of a variant, cut to size with round corners; without one a quiet area with its initials."""

    def __init__(self, variant, width, height, bottom=False):
        super().__init__()
        self.set_size_request(width, height)
        self.name, self.bottom, self.picture = variant.name, bottom, None
        try:
            if path := bfme.picture(variant):
                full = GdkPixbuf.Pixbuf.new_from_file(str(path))
                scale = max(width / full.get_width(), height / full.get_height())
                self.picture = full.scale_simple(round(full.get_width() * scale), round(full.get_height() * scale),
                                                 GdkPixbuf.InterpType.BILINEAR)
        except (GLib.Error, bfme.Problem, OSError) as error:
            print(f"{variant.id}: no picture: {error}", file=sys.stderr, flush=True)
        self.connect("draw", self.paint)

    def paint(self, _, cr):
        w, h = self.get_allocated_width(), self.get_allocated_height()
        rounded(cr, 0, 0, w, h, 11, self.bottom)
        cr.clip()
        if self.picture:
            Gdk.cairo_set_source_pixbuf(cr, self.picture, (w - self.picture.get_width()) / 2,
                                        (h - self.picture.get_height()) / 2)
            cr.paint()
            return
        cr.set_source_rgb(0.094, 0.094, 0.094)
        cr.paint()
        cr.set_source_rgb(0.48, 0.48, 0.48)
        cr.select_font_face("IBM Plex Sans", 0, 1)
        cr.set_font_size(h / 4)
        text = "".join(word[0] for word in self.name.split()[:3])
        extents = cr.text_extents(text)
        cr.move_to((w - extents.width) / 2 - extents.x_bearing, (h - extents.height) / 2 - extents.y_bearing)
        cr.show_text(text)


class Menu(Gtk.Window):
    def __init__(self):
        super().__init__(title="Battle for Middle-earth")
        style = Gtk.CssProvider()
        style.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), style,
                                                 Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self.set_default_size(1280, 720)
        self.set_decorated(False)
        self.stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.CROSSFADE, transition_duration=180)
        self.add(self.stack)
        self.pulse, self.cards = 0, []
        self.connect("destroy", Gtk.main_quit)
        self.connect("key-press-event", self.arrows)
        self.show_all()
        self.maximize()
        # Picked on Keto's page already: go straight there, the menu comes after the game
        chosen = next((v for v in self.variants() if v.id == os.environ.get("KETO_CHOICE")), None)
        if chosen and not bfme.unavailable(chosen):
            GLib.timeout_add(600, lambda: self.start(chosen, wait=True))
        else:
            self.choose()

    def swap(self, page):
        old = self.stack.get_visible_child()
        page.show_all()
        self.stack.add(page)
        self.stack.set_visible_child(page)
        if old:
            GLib.timeout_add(250, lambda: self.stack.remove(old))

    @staticmethod
    def variants():
        try:
            return bfme.catalog()
        except bfme.Problem as error:
            print(error, file=sys.stderr, flush=True)
            return []

    # --- Choosing ---
    def choose(self, notice=""):
        if self.pulse:
            GLib.source_remove(self.pulse)
            self.pulse = 0
        self.cards = []
        variants = self.variants()
        last, focus = bfme.active(), None
        page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER,
                       margin_top=56, margin_bottom=56, margin_start=32, margin_end=32)
        page.pack_start(label("Battle for Middle-earth", "title"), False, False, 0)
        page.pack_start(label("What do you want to play?" if variants else
                              "There is nothing to play yet. Whoever runs this server can add the games.", "lead",
                              margin_top=6), False, False, 0)
        if notice:
            page.pack_start(label(notice, "notice", margin_top=28), False, False, 0)
        games = [g for g in bfme.GAMES_KNOWN if any(v.game == g for v in variants)]
        for game in games:
            if len(games) > 1:
                page.pack_start(label(bfme.GAMES_KNOWN[game].title, "group", margin_top=32), False, False, 0)
            mine = [v for v in variants if v.game == game]
            columns = min(3, max(sum(v.game == g for v in variants) for g in games))
            grid = Gtk.Grid(column_spacing=20, row_spacing=20, margin_top=12 if len(games) > 1 else 32)
            for i, variant in enumerate(mine):
                card = self.card(variant, variant.id == last)
                grid.attach(card, i % columns, i // columns, 1, 1)
                if card.get_sensitive() and (focus is None or variant.id == last):
                    focus = card
            page.pack_start(grid, False, False, 0)
        if not variants:
            again = Gtk.Button(label="Look again", halign=Gtk.Align.START, margin_top=28)
            again.get_style_context().add_class("again")
            again.connect("clicked", lambda _: self.choose())
            page.pack_start(again, False, False, 0)
            focus = again
        scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
        scroll.add(page)
        self.scroll = scroll
        self.swap(scroll)
        self.present()
        if focus:
            focus.grab_focus()

    def card(self, variant, last):
        problem = bfme.unavailable(variant)
        if problem:
            print(f"{variant.id}: {problem}", file=sys.stderr, flush=True)
        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        picture = Gtk.Overlay()
        picture.add(Cover(variant, CARD, COVER))
        if last and not problem:
            picture.add_overlay(label("Played last", "tag", halign=Gtk.Align.START, valign=Gtk.Align.START,
                                      margin_start=12, margin_top=12))
        body.pack_start(picture, False, False, 0)
        text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3, margin=16)
        text.pack_start(label(variant.name, "name", max_width_chars=28), False, False, 0)
        note = "Not available right now" if problem else variant.description
        text.pack_start(label(note, "note", max_width_chars=34), False, False, 0)
        body.pack_start(text, False, False, 0)
        card = Gtk.Button(sensitive=not problem)
        card.add(body)
        card.get_style_context().add_class("card")
        card.connect("clicked", lambda _: self.start(variant))
        card.connect("focus-in-event", self.reveal)
        self.cards.append(card)
        return card

    def reveal(self, card, _):
        """Scrolls so far that the chosen card is seen whole."""
        def move():
            if spot := card.translate_coordinates(self.scroll.get_child(), 0, 0):
                self.scroll.get_vadjustment().clamp_page(spot[1] - 56, spot[1] + card.get_allocated_height() + 56)
        GLib.idle_add(move)

    def arrows(self, _, event):
        """Left and right walk through all cards, also into the next game; up and down are GTK's own."""
        step = {Gdk.KEY_Left: -1, Gdk.KEY_Right: 1}.get(event.keyval)
        cards = [c for c in self.cards if c.get_sensitive()]
        if not step or not cards:
            return False
        at = next((i for i, c in enumerate(cards) if c.has_focus()), None)
        cards[0 if at is None else max(0, min(len(cards) - 1, at + step))].grab_focus()
        return True

    # --- Playing ---
    def start(self, variant, wait=False):
        self.cards = []
        page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
        page.pack_start(Cover(variant, 480, 300, bottom=True), False, False, 0)
        page.pack_start(label(variant.name, "title", margin_top=28), False, False, 0)
        page.pack_start(label("Loading, this can take a minute.", "lead", margin_top=6), False, False, 0)
        bar = Gtk.ProgressBar(margin_top=24, pulse_step=0.02)
        page.pack_start(bar, False, False, 0)
        self.swap(page)
        begun = time.time()

        def beat():
            if bfme.drawing(begun):          # behind the game it would keep a third of a processor core busy
                self.pulse = 0
                bar.set_fraction(1)          # pulsing goes on by itself until the bar has a length
                return False
            bar.pulse()
            return True
        self.pulse = GLib.timeout_add(30, beat)
        settled = bfme.Settled()

        def go():
            if wait and not settled.look(self.screen(), bfme.watched()):
                return True
            # The page stays: the game opens on top of it, so the screen is never empty
            threading.Thread(target=self.play, args=(variant, self.screen()), daemon=True).start()
            return False
        if go():
            GLib.timeout_add(250, go)

    def screen(self):
        size, scale = self.get_allocation(), self.get_scale_factor()
        return size.width * scale, size.height * scale

    def play(self, variant, screen):
        notice = ""
        try:
            folder = bfme.prepare(variant, screen)
            if not bfme.launch(variant, folder):
                notice = "The game closed unexpectedly. Your saved games are still there, just start it again."
        except (bfme.Problem, OSError, subprocess.CalledProcessError) as error:
            print(f"{variant.id}: {error}", file=sys.stderr, flush=True)
            notice = f"{variant.name} could not be started. Try again, or tell whoever runs this server."
        GLib.idle_add(self.choose, notice)


if __name__ == "__main__":
    # Not in autostart_wayland: that file is copied into a new home once and never again
    subprocess.Popen([sys.executable, str(Path(__file__).with_name("metrics.py"))])
    Menu()
    Gtk.main()
