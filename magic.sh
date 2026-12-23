#!/usr/bin/env bash
# magic.sh - panel every live Freebuff session in a folder into a Hyprland grid.
# All you need is a folder (the project) and one file (the Freebuff HUD snapshot).
set -euo pipefail

FOLDER="${1:-$PWD}"
FOLDER="$(cd "$FOLDER" 2>/dev/null && pwd || echo "$FOLDER")"

STATE="${XDG_STATE_HOME:-$HOME/.local/state}/freebuff-hud/status.json"
if [ ! -f "$STATE" ]; then
  echo "No HUD snapshot at $STATE" >&2
  exit 1
fi

python3 - "$FOLDER" "$STATE" <<'PY'
import json, subprocess, sys, time

folder = sys.argv[1].rstrip("/")
state = sys.argv[2]
snap = json.load(open(state))
now_ms = time.time() * 1000
updated = snap.get("updatedAt", 0)
if not updated or (now_ms - updated) > 15000 or updated > now_ms + 5000:
    print("HUD snapshot is stale; no live sessions.", file=sys.stderr)
    sys.exit(1)

def contains(cwd):
    c = cwd.rstrip("/")
    return c == folder or c.startswith(folder + "/")

sessions = [s for s in snap.get("sessions", []) if contains(s.get("cwd", ""))]
if not sessions:
    print(f"No live Freebuff sessions in {folder}")
    sys.exit(0)

mon = json.loads(subprocess.check_output(["hyprctl", "-j", "monitors"], text=True))
m = mon[0] if mon else {"width": 1920, "height": 1080, "scale": 1, "x": 0, "y": 0, "activeWorkspace": {"id": 0}}
scale = m.get("scale") or 1
mw = int(m["width"] / scale)
mh = int(m["height"] / scale)
ox, oy = m.get("x", 0), m.get("y", 0)
active_ws = (m.get("activeWorkspace") or {}).get("id", 0)

clients = json.loads(subprocess.check_output(["hyprctl", "-j", "clients"], text=True))
def valid_addr(a):
    a = a.strip()
    return len(a) >= 3 and a.startswith("0x") and all(c in "0123456789abcdefABCDEF" for c in a[2:])
def resolve(s):
    addr = s.get("windowAddress", "").strip()
    if valid_addr(addr) and any(c["address"].lower() == addr.lower() for c in clients):
        return addr
    wt = s.get("windowTitle", "").strip()
    if wt:
        for c in clients:
            if c["title"].strip() == wt:
                return c["address"]
    if s.get("project") and s.get("title"):
        marker = f"[{s['project']}]({s['title']})"
        for c in clients:
            if marker in c["title"]:
                return c["address"]
    if s.get("title"):
        for c in clients:
            if s["title"] in c["title"]:
                return c["address"]
    if s.get("pid"):
        for c in clients:
            if c.get("pid") == s["pid"]:
                return c["address"]
    return None

addrs = []
for s in sessions:
    a = resolve(s)
    if a and a not in addrs:
        addrs.append(a)
addrs = addrs[:6]

if not addrs:
    print("No open Freebuff windows to panel.", file=sys.stderr)
    sys.exit(1)

n = len(addrs)
cols = 1 if n <= 1 else 2 if n <= 2 else 3 if n <= 6 else 4
rows = (n + cols - 1) // cols
cell_w = max(200, mw // cols)
cell_h = max(150, mh // rows)

def disp(expr):
    subprocess.run(["hyprctl", "dispatch", expr], check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

for i, addr in enumerate(addrs):
    sel = f"address:{addr}"
    if active_ws:
        disp(f'hl.dsp.window.move({{ workspace = {active_ws}, follow = false, window = "{sel}" }})')
    disp(f'hl.dsp.window.float({{ action = "set", window = "{sel}" }})')
    col, row = i % cols, i // cols
    x, y = ox + col * cell_w, oy + row * cell_h
    disp(f'hl.dsp.window.move({{ x = {x}, y = {y}, window = "{sel}" }})')
    disp(f'hl.dsp.window.resize({{ x = {cell_w}, y = {cell_h}, window = "{sel}" }})')

print(f"Paned {len(addrs)} Freebuff session(s) into a {cols}x{rows} grid for {folder}")
PY