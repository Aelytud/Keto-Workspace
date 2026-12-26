"""Start menu: one row per variant of catalog.json, grouped by game. Arrow keys choose, Enter starts."""
import subprocess
import threading
import tkinter as tk

import bfme

BG, FG, DIM, LINE, BAD = "#000000", "#f2f2f2", "#8c8c8c", "#262626", "#ff8a80"


class Menu(tk.Tk):
    def __init__(self):
        super().__init__()
        self.title("BFME")
        self.configure(bg=BG)
        self.geometry(f"{self.winfo_screenwidth()}x{self.winfo_screenheight()}+0+0")
        self.canvas = tk.Canvas(self, bg=BG, highlightthickness=0)
        self.canvas.place(relwidth=1, relheight=1)
        self.page = tk.Frame(self.canvas, bg=BG)
        self.window = self.canvas.create_window(0, 0, window=self.page, anchor="n", width=720)
        self.plays = []
        for widget in (self.canvas, self.page):
            widget.bind("<Configure>", self.layout)
        self.bind_all("<MouseWheel>", lambda e: self.scroll(-1 if e.delta > 0 else 1))
        self.bind_all("<Button-4>", lambda _: self.scroll(-1))
        self.bind_all("<Button-5>", lambda _: self.scroll(1))
        self.bind_all("<Up>", lambda _: self.move(-1))
        self.bind_all("<Down>", lambda _: self.move(1))
        self.show()

    def layout(self, _=None):
        """Centres a short list; a long one starts at the top and scrolls."""
        width, height, need = self.canvas.winfo_width(), self.canvas.winfo_height(), self.page.winfo_reqheight() + 96
        self.canvas.coords(self.window, width // 2, max(0, height - need) // 2 + 48)
        self.canvas.configure(scrollregion=(0, 0, width, max(height, need)), yscrollincrement=48)

    def scroll(self, steps):
        self.canvas.yview_scroll(steps, "units")

    def move(self, step):
        """Focus on the next variant that can be played."""
        if self.plays:
            focus = self.focus_get()
            at = self.plays.index(focus) + step if focus in self.plays else 0
            self.choose(self.plays[max(0, min(len(self.plays) - 1, at))])

    def choose(self, play):
        play.focus_force()
        self.update_idletasks()
        y = play.winfo_rooty() - self.page.winfo_rooty() + self.canvas.coords(self.window)[1]
        top, height = self.canvas.canvasy(0), self.canvas.winfo_height()
        if not top + 96 <= y <= top + height - 144:
            total = float(self.canvas.cget("scrollregion").split()[3])
            self.canvas.yview_moveto(max(0, y - height / 2) / total)

    def label(self, parent, text, size=13, color=FG, **pack):
        tk.Label(parent, text=text, font=("Liberation Sans", size), bg=BG, fg=color, justify="left", anchor="w",
                 wraplength=560).pack(anchor="w", fill="x", **pack)

    def clear(self):
        self.plays = []
        for child in self.page.winfo_children():
            child.destroy()
        self.canvas.yview_moveto(0)

    def show(self, problem=""):
        self.clear()
        self.label(self.page, "Choose a version", 24, pady=(0, 24))
        try:
            variants = bfme.catalog()
        except bfme.Problem as error:
            variants, problem = [], str(error)
        if problem:
            self.label(self.page, problem, color=BAD, pady=(0, 24))
        last, chosen = bfme.active(), None
        games = [g for g in bfme.GAMES_KNOWN if any(v.game == g for v in variants)]
        for game in games:
            if len(games) > 1:
                self.label(self.page, bfme.GAMES_KNOWN[game].title, 11, DIM, pady=(24, 8))
            for variant in (v for v in variants if v.game == game):
                play = self.row(variant, variant.id == last)
                if variant.id == last and play in self.plays:
                    chosen = play
        if not variants:
            self.button(self.page, "Try again", self.show).pack(anchor="w")
        if self.plays:
            self.after_idle(self.choose, chosen or self.plays[0])

    def row(self, variant, last):
        tk.Frame(self.page, bg=LINE, height=1).pack(fill="x")
        row = tk.Frame(self.page, bg=BG)
        row.pack(fill="x", pady=12)
        problem = bfme.unavailable(variant)
        play = self.button(row, "Play", lambda: self.start(variant), not problem)
        play.pack(side="right", padx=(16, 0))
        if not problem:
            self.plays.append(play)
            play.configure(bg=LINE, fg=FG, activeforeground=BG)      # white only where Enter starts
            play.bind("<Return>", lambda _: play.invoke())
            play.bind("<FocusIn>", lambda _: play.configure(bg=FG, fg=BG))
            play.bind("<FocusOut>", lambda _: play.configure(bg=LINE, fg=FG))
        text = tk.Frame(row, bg=BG)
        text.pack(side="left", fill="x", expand=True)
        self.label(text, variant.name, 15)
        if problem:
            self.label(text, problem, 11, BAD)
        elif note := " · ".join(filter(None, ("Played last" if last else "", variant.description))):
            self.label(text, note, 11, DIM)
        return play

    @staticmethod
    def button(parent, text, command, enabled=True):
        return tk.Button(parent, text=text, command=command, state="normal" if enabled else "disabled",
                         bg=FG if enabled else LINE, fg=BG,
                         activebackground="#ffffff", disabledforeground=DIM, font=("Liberation Sans", 12), bd=0,
                         highlightthickness=0, padx=20, pady=8)

    def start(self, variant):
        self.clear()
        self.label(self.page, variant.name, 24, pady=(0, 12))
        self.label(self.page, "Starting. The first time takes a few minutes.", color=DIM)
        screen = self.winfo_width(), self.winfo_height()        # maximised; Tk does not notice a changed screen size
        threading.Thread(target=self.play, args=(variant, screen), daemon=True).start()

    def play(self, variant, screen):
        problem = ""
        try:
            folder = bfme.prepare(variant, screen)
            self.after(0, self.withdraw)
            if code := bfme.launch(variant, folder):
                problem = f"{variant.name} ended with error {code}."
        except bfme.Problem as error:
            problem = str(error)
        except (OSError, subprocess.CalledProcessError) as error:
            problem = f"{variant.name} could not be prepared: {error}"
        self.after(0, self.back, problem)

    def back(self, problem):
        self.deiconify()
        self.show(problem)


if __name__ == "__main__":
    Menu().mainloop()
