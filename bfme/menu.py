"""Start menu: one row per variant of catalog.json."""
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
        self.page = tk.Frame(self, bg=BG)
        self.page.place(relx=0.5, rely=0.5, anchor="center", width=720)
        self.show()

    def label(self, parent, text, size=13, color=FG, **pack):
        tk.Label(parent, text=text, font=("Liberation Sans", size), bg=BG, fg=color, justify="left", anchor="w",
                 wraplength=560).pack(anchor="w", fill="x", **pack)

    def show(self, problem=""):
        for child in self.page.winfo_children():
            child.destroy()
        self.label(self.page, "The Battle for Middle-earth", 24, pady=(0, 24))
        try:
            variants = bfme.catalog()
        except bfme.Problem as error:
            variants, problem = [], str(error)
        if problem:
            self.label(self.page, problem, color=BAD, pady=(0, 24))
        for variant in variants:
            self.row(variant)
        if not variants:
            self.button(self.page, "Try again", self.show).pack(anchor="w")

    def row(self, variant):
        tk.Frame(self.page, bg=LINE, height=1).pack(fill="x")
        row = tk.Frame(self.page, bg=BG)
        row.pack(fill="x", pady=16)
        missing = bfme.license_missing(variant.game)
        self.button(row, "Play", lambda: self.start(variant), not missing).pack(side="right", padx=(16, 0))
        text = tk.Frame(row, bg=BG)
        text.pack(side="left", fill="x", expand=True)
        self.label(text, variant.name, 15)
        if missing:
            self.label(text, f"Licence missing: add {' and '.join(missing)} to license/{variant.game}", 11, BAD)
        elif variant.description:
            self.label(text, variant.description, 11, DIM)

    @staticmethod
    def button(parent, text, command, enabled=True):
        return tk.Button(parent, text=text, command=command, state="normal" if enabled else "disabled",
                         bg=FG if enabled else LINE, fg=BG,
                         activebackground="#ffffff", disabledforeground=DIM, font=("Liberation Sans", 12), bd=0,
                         highlightthickness=0, padx=20, pady=8)

    def start(self, variant):
        for child in self.page.winfo_children():
            child.destroy()
        self.label(self.page, variant.name, 24, pady=(0, 12))
        self.label(self.page, "Starting. The first time takes a few minutes.", color=DIM)
        threading.Thread(target=self.play, args=(variant,), daemon=True).start()

    def play(self, variant):
        problem = ""
        try:
            folder = bfme.prepare(variant)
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
