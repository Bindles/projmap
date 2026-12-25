# ProjMap + BuffDeck compatibility plan

Status: decisions taken 2026-12-17. Steps 1-3 and the ProjMap side of steps
5-6 are in place. The remaining contract work is on the BuffDeck side.

ProjMap is the light project map (folders, git health, visits, project pages).
BuffDeck is the Linux control deck for Freebuff (CLI account tabs, sessions,
history, stats, messages, LAN Fleet, Freebuff Desktop pane).

Goal: ProjMap works heavily with BuffDeck without merging the two apps.
The Linux Omarchy PC is the hub/control plane. Windows PCs keep their own
projects. Each app owns its own facts. Both stay usable alone.

## What I read

From the GitHub repos and local checkout:

- **BuffDeck README / ROADMAP / UNIFIED-WORKSPACE-SPEC v3**
  - BuffDeck owns 4 CLI account slots (real PTY tabs), chat history,
    stats, messages, LAN Fleet (UDP 8790, TCP 8791), pairing, remote
    control, and the upcoming Freebuff Desktop pane (Hyprland tile/stash,
    max 2 signed-in desktop accounts).
  - It reads Freebuff Desktop data read-only from `~/.config/freebuff-desktop`
    (`BUFFDECK_DESKTOP_HOME` overrides it). It never writes there.
  - Its answer is "do not merge, join with small typed contracts,
    standalone first". BuffDeck still works fully when Lan Mouse is absent.
- **Bufferx (`fbx`) docs on GitHub** (the Linux hub plan)
  - The Omarchy 3060/12400 PC is the Tool Hub: it lends tools and jobs to
    the other PCs. It holds no Freebuff account, profile, token or prompt.
  - PC roles are `main/work/server/hub`. A project has one home PC and one
    live copy. Project identity is `.freebuff/project-id`, not the path.
  - Project files under `.freebuff/` (`fbx-policy.json`, `fbx-needs.json`,
    `fbx-writer-lock.json`) are Bufferx state.
- **Deebuff**: local Windows coordinator and delivery queue. Not part of
  ProjMap for now.

So "the Linux server-type PC" is the hub: it runs control-plane tools
(BuffDeck, a2a, Tool Hub) and keeps no Freebuff logins of its own. ProjMap
should fit that role: light, local, read-only toward other tools.

## Rules for going forward

1. **One owner per fact.**
   - ProjMap owns: project map (`~/Projects/.projmap.json`), project health,
     visits, project pages, Tile 2, project setup files.
   - BuffDeck owns: accounts, CLI sessions, live status, messages, Fleet,
     pairing, remote control, Freebuff Desktop window/accounts.
   - Freebuff Desktop owns: its profiles and thread data (read-only).
   - Bufferx owns: `fbx-*` project policy/needs/locks and copy/sync.
2. **Read-only by default.** ProjMap never writes to `~/.config/buffdeck`,
   `~/.config/freebuff-desktop`, `~/.config/Freebuff`, or `.freebuff/fbx-*`.
   BuffDeck never writes `.projmap.json`.
3. **No new network code.** ProjMap opens no ports, runs no discovery, and
   holds no tokens. BuffDeck owns LAN. ProjMap reads local files or local
   BuffDeck CLI output only.
4. **Standalone first.** Every ProjMap feature must still work when BuffDeck
   is not installed or not running (plain foot + freebuff fallback, as now).
5. **Same paths, one source.** Honor env overrides in this order:
   - Desktop data: `PROJMAP_FREEBUFF_DIR` > `BUFFDECK_DESKTOP_HOME` >
     `~/Work/desktop` > legacy `~/.config/freebuff-desktop` fallback.
   - BuffDeck home: `BUFFDECK_HOME` > `~/.config/buffdeck`.
   - Both apps must read the same desktop folder. Ask the BuffDeck agent to
     add `~/Work/desktop` as its default (or set `BUFFDECK_DESKTOP_HOME` in
     the shared environment). Until then ProjMap keeps the legacy fallback.
6. **Project identity is `.freebuff/project-id`.** Same as Bufferx. ProjMap
   reads it and shows it quietly. It never changes on a folder move. The
   current hidden "strip .freebuff lock" tool conflicts with this: it must
   become opt-in with a clear warning, or be retired.
7. **Same words for sessions.** Use BuffDeck's words on ProjMap badges:
   `working`, `idle`, `ended`, `offline`. Keep ProjMap's own project words
   (`Active this week`, `Needs work`, `Resting`, ...) unchanged.

## Small steps

### Step 1 - Shared paths and identity (safe, small)
- `freebuff_desktop_dir()` reads `BUFFDECK_DESKTOP_HOME` after
  `PROJMAP_FREEBUFF_DIR` and before `~/Work/desktop`.
- Read `BUFFDECK_HOME` for BuffDeck state paths.
- Show which Desktop folder ProjMap is reading (already in the section
  footer).
- Read `.freebuff/project-id` and show it on the project page.
- Tests for env precedence and the fallback.
- Ask the BuffDeck agent (a2a note) to accept `~/Work/desktop` by default
  and to keep `BUFFDECK_DESKTOP_HOME`.

### Step 2 - Read BuffDeck status on the project page
- Read local BuffDeck data only. Start with the documented
  `buffdeck --fleet-json` output (accounts, desktop snapshot, totals) run
  off the UI thread with a short timeout and cached.
- For live tabs, ask BuffDeck for a local read-only status command (for
  example `buffdeck --status-json` on loopback) or read its saved
  `restore.json` tabs. No new LAN call from ProjMap.
- Project page shows one quiet line: `BuffDeck · A2 working 4m` or
  `BuffDeck · no running session`, matched by folder path or project id.
- Card gets a small dot only while a session is working.
- Never duplicate BuffDeck accounts, tokens, messages or chat lists.

### Step 3 - Project actions go through BuffDeck when it is there
- `New chat` on a project:
  - If BuffDeck is running, open the folder in BuffDeck Deck.
  - Else keep today's fallback: `foot -D <folder> -e freebuff`.
- Proposed contract for the BuffDeck agent (no ProjMap network code):
  local loopback route or helper, for example
  `buffdeck-msg open-folder <folder>` / `POST /ctl/open-folder`
  (`{ "folder": "/abs/path" }`, token from `ctl.env`). BuffDeck picks the
  next free account tab and starts in that folder.
- `Terminal` stays a plain terminal in the folder.
- Button label says `Chat in BuffDeck` when BuffDeck is present, else
  `New chat`.

### Step 4 - Desktop pane, handled by BuffDeck
- `Open in Freebuff Desktop` / `Tile desktop` on a project page asks
  BuffDeck to show the desktop pane for that project folder.
- ProjMap never calls `hyprctl` and never launches extra desktop profiles.
- BuffDeck keeps the max-2-signed-in cap and the profile/account logic.

### Step 5 - Linux hub view (Bufferx, optional, read-only) - done
- Reads `registry.json` and `live-copy/*.json` from `PROJMAP_FBX_DIR` >
  `$XDG_CONFIG_HOME/fbx` > `~/.config/fbx` (honors `FBX_LIVE_COPY_DIR`).
- Matches projects by `.freebuff/project-id` first, then path, and shows
  one quiet line on the project page: `Bufferx · home PC: LEGIONPC ·
  policy: exclusive · live copy: <PC>`. Missing or broken files hide it.
- Read-only: never writes registry, live-copy records or `.freebuff/fbx-*`.
- Later: when BuffDeck Fleet is sharing, read its local snapshot to show
  which other PC has a matching project (`On: PC-B`). ProjMap still opens
  no socket; it reads BuffDeck's local snapshot or `--fleet-json`.
- Windows projects stay owned by Windows tools. ProjMap only shows what
  Bufferx already recorded.

### Step 6 - No project lost, across the hub
- ProjMap keeps its archive + backup merge rule.
- Done: the map stores `.freebuff/project-id` in each project entry. When a
  missing entry's id is found in another map entry or a Freebuff Desktop
  local folder, the project page offers **Update path**. Visits stay, a
  duplicate entry is merged, and files never move. Never auto-move.
- BuffDeck keeps `restore.json` for tabs; Bufferx keeps copy/lock state.
- No shared writable file between the apps.

## Do not do

- Do not merge ProjMap into BuffDeck, embed a terminal, or share account
  slots. Do not create a second LAN beacon or add keyboard/mouse control.
- Do not write BuffDeck config, messages, peers, `ctl.env`, Freebuff
  Desktop data, or profile cookies.
- Do not strip `.freebuff/project-id` by default; BuffDeck/Bufferx use it
  as the stable project id.
- Do not copy BuffDeck stats (tokens, tool calls, messages) into ProjMap.
  ProjMap keeps git/project health only.
- Do not break standalone use when BuffDeck is absent.

## Decisions (user, 2026-12-17)

1. **New chat goes to BuffDeck when it is there** (plain `foot` fallback
   stays). ProjMap checks `buffdeck-msg help` for `open-folder`. If the
   helper offers it, the button reads `Chat in BuffDeck` and runs
   `buffdeck-msg open-folder <folder>`. Today the helper has no such
   command, so the fallback runs until the BuffDeck agent adds it.
2. **The hidden `.freebuff/project-id` strip tool is retired.** ProjMap
   only reads `.freebuff/project-id` and shows it on the project page.
   ProjMap never writes, moves or deletes inside a project folder, and it
   never opens or closes Freebuff Desktop.
3. **The map stays local to each PC.** Windows is the main PC; Freebuff
   work there lives in `C:\project\freebuff\desk` and `C:\project\freebuff\cli`.
   ProjMap does not try to mount or scan Windows disks. A project on the
   Windows PC is matched by `.freebuff/project-id` (same id on both PCs)
   when Bufferx registry or BuffDeck Fleet data is present (Step 5,
   optional, read-only).
4. **No shared writable map file; no new network code in ProjMap.**
   - Each PC keeps its own `.projmap.json` (its own local paths).
   - Cross-PC work and control from either PC stay in BuffDeck Fleet and
     Bufferx (they own LAN, pairing, tokens, remote control).
   - A project keeps one identity: `.freebuff/project-id`. ProjMap can
     later match a moved folder by that id and offer an
     "Update path" action; it never moves folders.

## What ProjMap now reads (all local, read-only)

- Desktop data: `PROJMAP_FREEBUFF_DIR` > `BUFFDECK_DESKTOP_HOME` >
  `~/Work/desktop` > legacy `~/.config/freebuff-desktop` fallback.
- BuffDeck home: `BUFFDECK_HOME` > `~/.config/buffdeck`.
- BuffDeck helper: `buffdeck-msg` on PATH, else `<home>/bin/buffdeck-msg`.
- BuffDeck status: `buffdeck --fleet-json` (`PROJMAP_BUFFDECK_BIN` or
  `buffdeck` on PATH). One quiet line on the project page when an account
  cwd matches the folder. ProjMap skips the call when BuffDeck is not
  running (`ctl.env` missing), runs it off the UI thread, and refreshes it
  slowly (15 s) only when a project page or a pinned card needs it.
- Project id: `.freebuff/project-id`.
- Bufferx: `registry.json` + `live-copy/*.json` under `PROJMAP_FBX_DIR` >
  `$XDG_CONFIG_HOME/fbx` > `~/.config/fbx` (or `FBX_LIVE_COPY_DIR` for the
  live-copy folder), matched by project id or path. Read-only.

## Still needed from the BuffDeck agent

1. Done: `buffdeck-msg open-folder <folder>` is in the helper (Dec 21).
   ProjMap shows **Chat in BuffDeck** when BuffDeck is running (`ctl.env`)
   and `buffdeck-msg help` lists `open-folder`; if the handoff fails it falls
   back to `foot -D <folder> -e freebuff`. See README.
2. `buffdeck` is on PATH now (verified Dec 17), so the session line works.
   Extra: `--status-json` with live tab folders.
3. Accept `~/Work/desktop` as the default desktop folder, or set
   `BUFFDECK_DESKTOP_HOME=$HOME/Work/desktop` in the shared environment.

## Stats stay separate

ProjMap's per-project statistics (visits, Freebuff CLI chats and messages,
summary-call tokens, commits and active days) come only from local files:
the map file, git, and Freebuff CLI chat logs. They are read-only and never
copy BuffDeck stats, accounts, tokens or messages. Freebuff Desktop stores
no token totals here, so those numbers say "Not known". See README for the
full list of sources and unknowns.

## Open questions

None for ProjMap right now.
