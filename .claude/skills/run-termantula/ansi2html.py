#!/usr/bin/env python3
"""Turns `tmux capture-pane -e -p` output (ANSI colour codes) into an HTML
page that looks like a terminal. Usage: ansi2html.py [--light] < in > out.html"""
import html, re, sys

# A dark terminal, or with `--light` a light one (for --light-background).
FG, BG = ("#202020", "#ffffff") if "--light" in sys.argv else ("#d0d0d0", "#181818")
BASIC = ["#000000", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#e5e5e5"]

def color256(n):
    if n < 8: return BASIC[n]
    if n < 16: return BASIC[n - 8]
    if n < 232:
        n -= 16
        steps = [0, 95, 135, 175, 215, 255]
        return "#%02x%02x%02x" % (steps[n // 36], steps[n // 6 % 6], steps[n % 6])
    v = 8 + (n - 232) * 10
    return "#%02x%02x%02x" % (v, v, v)

def convert(text):
    state = dict(fg=None, bg=None, bold=False, italic=False, under=False, strike=False, rev=False)
    out = []
    for line in text.split("\n"):
        parts = re.split(r"\x1b\[([0-9;:]*)m", line)
        row = []
        for i, part in enumerate(parts):
            if i % 2 == 1:
                codes = [int(c) if c else 0 for c in re.split("[;:]", part)] or [0]
                j = 0
                while j < len(codes):
                    c = codes[j]
                    if c == 0: state.update(fg=None, bg=None, bold=False, italic=False, under=False, strike=False, rev=False)
                    elif c == 1: state["bold"] = True
                    elif c == 3: state["italic"] = True
                    elif c == 4: state["under"] = True
                    elif c == 7: state["rev"] = True
                    elif c == 9: state["strike"] = True
                    elif c == 22: state["bold"] = False
                    elif c == 23: state["italic"] = False
                    elif c == 24: state["under"] = False
                    elif c == 27: state["rev"] = False
                    elif c == 29: state["strike"] = False
                    elif c == 39: state["fg"] = None
                    elif c == 49: state["bg"] = None
                    elif 30 <= c <= 37: state["fg"] = BASIC[c - 30]
                    elif 40 <= c <= 47: state["bg"] = BASIC[c - 40]
                    elif 90 <= c <= 97: state["fg"] = BASIC[c - 90]
                    elif c in (38, 48) and j + 1 < len(codes):
                        key = "fg" if c == 38 else "bg"
                        if codes[j + 1] == 2 and j + 4 < len(codes):
                            state[key] = "#%02x%02x%02x" % tuple(codes[j + 2:j + 5]); j += 4
                        elif codes[j + 1] == 5 and j + 2 < len(codes):
                            state[key] = color256(codes[j + 2]); j += 2
                    j += 1
            elif part:
                fg, bg = state["fg"] or FG, state["bg"] or BG
                if state["rev"]: fg, bg = bg, fg
                deco = " ".join(d for d, on in (("underline", state["under"]), ("line-through", state["strike"])) if on) or "none"
                css = f"color:{fg};background:{bg};text-decoration:{deco};"
                if state["bold"]: css += "font-weight:bold;"
                if state["italic"]: css += "font-style:italic;"
                row.append(f'<span style="{css}">{html.escape(part)}</span>')
        out.append("".join(row))
    return "\n".join(out)

body = convert(sys.stdin.read().rstrip("\n"))
print(f"""<!DOCTYPE html><html><head><meta charset="utf-8"><style>
body {{ margin: 0; background: {BG}; }}
pre {{ margin: 0; padding: 12px; font: 14px/18px 'DejaVu Sans Mono', monospace; color: {FG}; background: {BG}; display: inline-block; }}
</style></head><body><pre>{body}</pre></body></html>""")
