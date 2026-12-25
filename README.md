# ProjMap

A light Rust + GPUI desktop app for the simple project system:

**one folder = one project = one git repo.**

It is made for humans, not for file trees. Projects are cards with plain
words, grouped by how they feel, not by folder paths.

- Website: https://bindles.github.io/projmap/
- Screenshots: [docs/screenshots/](docs/screenshots/)
- Blog: [Why ProjMap](https://bindles.github.io/projmap/blog/why-projmap.html)
  and [Where Freebuff Desktop keeps projects](https://bindles.github.io/projmap/blog/freebuff-desktop-projects.html)
- Developer notes: [NOTES.md](NOTES.md)
- BuffDeck compatibility plan: [BUFFDECK.md](BUFFDECK.md)
- Task list: [TODO.md](TODO.md)

ProjMap is a personal tool, built for Omarchy / Arch Linux on Wayland and X11.

## What it does

- **Cards, not a tree.** The home view shows each project as a card with
  the **name first and biggest**, a health ring, a plain status ("Active
  this week", "Uncommitted changes", "No git repo", "Needs setup",
  "Resting"), the next step, a branch line (branch with ahead/behind and
  uncommitted changes), the last commit age (with a stale warning when the
  repo has no commits in the last 30 days), a small 14-day activity chart,
  and key numbers. Each card has a compact statistics strip: visits, CLI
  chats, CLI messages and tokens from Freebuff CLI logs (each says **Not
  known** when the logs do not have it), plus live Freebuff chats when a
  session is running. The strip sits above the 14-day bars, aligned in two
  tidy rows.
- **Most worked on and recent work**: the home cards use **Most worked on**
  first by default (weighted recent commits, active days and visits), with a
  `#1`, `#2`, `#3` rank mark on the cards. The `#1` card has an accent rank
  chip and border, and a heading above the grid (`MOST WORKED ON FIRST`) names
  the active order. The other sort pills are Name, Health and Recent. The
  home header shows how much work happened in the last 7 and 30 days: commits,
  active days and projects touched.
- **Token use**: Freebuff CLI chat logs (`~/.config/manicode/projects/`,
  or `PROJMAP_MANICODE_DIR`) store real `input_tokens`, `cached_input_tokens`
  and `output_tokens` on each "Conversation summary completed" event. ProjMap
  reads those read-only, matches folders to projects by folder name or
  project id, and shows the total on the home header, cards, pinned cards,
  the short summary and the Statistics tab (for example `243.5k`). It labels
  them plainly as summary calls only, not all chat use, because Freebuff
  Desktop stores no token totals. When no counts exist, it says **Not known**
  and never invents a number.
- **Chats and messages**: the same Freebuff CLI log folders give two more
  real counts: chats (each chat folder with a `log.jsonl`, even without
  summary calls) and messages sent (log events `[send-message] Sending
  message with sdk run config`). These are CLI chat counts only; Freebuff
  Desktop keeps no such logs here. With no matching CLI logs the count reads
  **Not known — no Freebuff CLI chat logs matched this folder**.
- **Statistics per project**: every project page has two tabs, **Overview**
  and **Statistics** (click them or use `Tab`). Overview shows a short
  **STATISTICS · SHORT SUMMARY** card: visits, chats and messages, tokens,
  commits, active days, branch, uncommitted state and time spent.   **Full
  statistics →** or the Statistics tab opens the full view: eight stat tiles,
  then tidy cards for **Visits and time**, **Git and activity**, **Tokens and
  chats** (total, input, cached, output, summary calls, newest log time), the
  14-day activity chart and a **Where these numbers come from** card. Unknown
  values say **Not known** with the reason; nothing is estimated.
- **What the statistics mean**:
  - Visits, last opened, first seen: from the local map file. Visits count
    opens from ProjMap only (not terminal or other app launches). First seen
    is when the project was added to the map.
  - Last seen: the newest of last open, last commit and newest CLI chat log.
  - Commits, commits in 7/30 days, active days in 7/30 days, branch,
    ahead/behind and uncommitted files: local git commands; recent windows
    read the last 400 commits and the total commit count is full.
  - Tokens, chats, messages: local Freebuff CLI logs, summary calls only for
    tokens. Freebuff Desktop stores no token totals or chat logs here.
  - Time spent: **Not known** — ProjMap does not track time in apps.
- **Project page (Overview tab)**: press `Enter` on the highlighted card,
  click a card, or click **Details** to open the full picture for a project:
  short statistics summary, then full path, remote and GitHub link, branch,
  ahead/behind, uncommitted changes, last commit and date, recent commits,
  setup files present or missing, TODO progress, recent 7/30-day work, health
  score details, file, line and language counts, full folder size, Freebuff
  Desktop status when the project is a local Freebuff Desktop project, and
  the token-use note with the real signal (visits, live chats, recent
  activity). **← Back to cards** or `Esc` returns to the cards. Use the arrow
  keys to move the highlight between cards.
- **Pin up to 4 apps**: click `☆ Pin` on any card (or in a project page or
  tile pane) to pin it and `★ Unpin` to remove it. Pinned apps appear at the
  top of the home view with detailed per-project info: 
  **Development** state (**Being developed now** when a live Freebuff chat
  is working in the folder, **Being developed** with commits in the last
  14 days, **Just started**, **Resting**, or **Not tracked yet**), last
  commit, 14-day activity, branch, files, lines, commits, languages, TODO
  progress, uncommitted changes, setup checks, health, live Freebuff chat
  titles and status from the Freebuff HUD snapshot, and BuffDeck session
  status. Live state refreshes every 5 s; pin flags are saved in the map
  file. Pinned projects show first in the card grid with a ★ mark and in
  quick jump. Pinned cards use a compact layout in a responsive 1-3 column
  grid (three on wide windows, two on laptops, one on narrow windows), and
  the pinned section hides while a search or a non-All view is active.
- **Live Freebuff sessions**: ProjMap reads the Freebuff HUD snapshot
  (`$XDG_STATE_HOME/freebuff-hud/status.json`, else
  `~/.local/state/freebuff-hud/status.json`) every 5 s. When a Freebuff CLI
  session is working in a project folder (or a folder inside it), ProjMap
  shows it on the home view, pinned cards, tile panes, project cards (a live
  count) and the project page with its status, account, latest task and how
  long it has been working. Click any live session row to bring that
  terminal window to the front on Hyprland (new Lua dispatch first, older
  `focuswindow` fallback) and switch to its workspace. Stale snapshots
  (older than 15 s) are ignored, and a closed window shows a clear message in
  the status bar. `PROJMAP_HYPRCTL_BIN` overrides the `hyprctl` binary.
- **Views in the sidebar**: All projects, Needs work, Active, Resting.
  Each view has a count. Search cards with `/` by name or full path (spaces
  work: `rails of ui`).
- **Quick jump (Ctrl+K or Ctrl+P)**: fuzzy search over all projects, sorted
  by frecency (how often and how recently you opened each one), like `z`.
  Visit counts and last-opened times are saved in the map file. Names with
  spaces work here too.
- **Keyboard help**: press `?` or click Keyboard shortcuts in the sidebar
  to open a shortcut panel. Esc or `?` closes it.
- **Project page**: health ring, stat tiles, language donut,
  14-day activity bars, setup file checks, TODO progress, history and
  GitHub, recent commits, largest files, buttons to open a Freebuff chat,
  terminal, folder, GitHub or copy the path. **Tile 2** shows two projects
  side by side with the same actions for each, and Single view goes back.
  A repo with no commits gets a Make first commit button. A folder that is
  missing shows a banner and a Remove from map button.
- **Create a project** with one name (`Ctrl+N`): folder, `git init`,
  `README.md`, `AGENTS.md`, `TODO.md`, first commit. A celebration banner
  confirms it.
- **Add an existing folder** (`Ctrl+O` or the sidebar button): link a folder
  that already lives somewhere else into the map. Nothing is moved, copied
  or changed.
- **Fix structure / Make a git repo**: adds missing setup files without
  overwriting anything. On a folder with no git, it runs `git init` and
  makes a first commit of `README.md`, `AGENTS.md` and `TODO.md` only.
- **Make first commit**: for a git repo with zero commits, stages only the
  existing `README.md`, `AGENTS.md` and `TODO.md` and makes the "Initial
  commit". It never stages other files.
- **From Freebuff Desktop (read-only)**: reads the visible folder
  `~/Work/desktop` by default. `BUFFDECK_DESKTOP_HOME` and then
  `PROJMAP_FREEBUFF_DIR` override it, in that order. When that folder has
  no index yet, it falls back to the old hidden `~/.config/freebuff-desktop`
  so current projects stay visible (read-only). Local
  folders show name, path and quiet actions for Open folder, Copy path,
  New chat and Add to map, plus optional disk sizes. An added folder shows
  "In map". Add to map links the folder in the map file with its real
  Freebuff name and changes nothing on disk. Cloud projects show as small
  chips. It also scans `local-projects/` and plain project folders so a
  broken index never hides a folder. ProjMap never moves these folders or
  adds them unasked. The section is hidden when no project is found.
- **Project id, read-only**: a project page shows `.freebuff/project-id`
  when the folder has one. ProjMap only reads it and never changes or
  removes it. BuffDeck and Bufferx use the same id as the stable project
  identity.
- **Moved folders**: the map keeps `.freebuff/project-id` in each entry.
  When a folder moves and the same id shows up in another folder (in the
  root or a Freebuff Desktop local folder), the missing project shows
  **Update path**. Visits stay, duplicates merge, and no file on disk moves.
- **Bufferx (read-only)**: when `~/.config/fbx/registry.json` exists, the
  project page shows one quiet Bufferx line (`home PC: ... · policy: ... ·
  live copy: ...`), matched by `.freebuff/project-id` or folder path.
  `PROJMAP_FBX_DIR` overrides the Bufferx config folder (default
  `$XDG_CONFIG_HOME/fbx` then `~/.config/fbx`). ProjMap never writes Bufferx
  files and runs no Bufferx commands.
- **BuffDeck**: when BuffDeck is running (`ctl.env` in its home) and its
  helper supports `open-folder`, the New chat button becomes **Chat in
  BuffDeck** and opens the project folder in a BuffDeck Deck tab. If BuffDeck
  is closed or the handoff fails, it falls back to
  `foot -D <folder> -e freebuff`, so a project like `~/Work` still opens in a
  Freebuff chat. The project page shows one quiet
  session line (`BuffDeck · <account> <status>`) when a BuffDeck session is
  in that folder. ProjMap reads only local files and local helper output,
  and opens no network ports.
- **Local map file**: `~/Projects/.projmap.json` stores projects, visits
  and last-opened times. It lives in the projects root, not in any tool or
  account config. Saves are atomic and keep a `.projmap.json.bak` backup.
  Every load merges the backup back in, so a short or broken main map cannot
  drop an entry. Entries whose folder is missing stay in the map as "Folder
  missing" and return when the folder is back. Remove from map only hides
  the entry and keeps an archived copy; the entry (with its visits) comes
  back when the folder returns. The folder on disk is never touched. The
  New project panel shows errors inside the panel, so nothing fails unseen. The app finds every visible project folder
  on disk: marker folders (`.git`, `Cargo.toml`, `package.json`,
  `README.md`, ...), plain folders with files, nested project folders inside
  grouping folders, and empty folders.
- **Shared code**: repeated status rows, health ring parts, card notes,
  overlay resets, parallel worker pools, number wording and token lines now
  live in one helper each (`project_status`, `status_line`, `health_parts`,
  `mono_line`, `stat_cell`, `plural`, `token_summary`, `chat_summary`,
  `reset_overlays`, `apply_stats_live`, `parallel_map`). Layout, card builders
  and the project page use the same helpers, so a fix lands in one place.
- **Fast stats and fast start**: stats skip `.git`, `target`, `node_modules`,
  build folders and binaries, and stop after 4000 files. On start, the first
  cards paint from a small local cache (`~/.cache/projmap/app-cache.json`,
  `PROJMAP_CACHE_DIR` overrides the folder). Loading runs in two background
  stages: folder stats and fast live reads first, then token logs, so fresh
  numbers reach the cards sooner. Token logs are cached by a chat-log
  fingerprint (chat folder, log mtime and size); unchanged logs are not read
  again, and log lines are scanned as bytes before UTF-8 parsing. Folder
  scans reuse cached stats for 30 seconds when the project folder mtime is
  unchanged; `Ctrl+R` always does a full scan. BuffDeck account rows come from
  `buffdeck --fleet-json`, which takes about 450 ms: ProjMap skips it when
  BuffDeck is closed, runs it off the UI thread only when a project page is
  open or a pin needs it, and refreshes it slowly (15 s), never inside the 5 s
  live poll. Opening a project reads git detail at once and measures the full
  folder size in the background. The list order is sorted once per sort mode
  and data change, not on every keystroke; search and quick jump filter cached
  lowercase names and sorted indexes, and the draw loop borrows cached stats
  and tokens instead of cloning them. Measured on the real map (52 projects,
  291 MB CLI logs, headless sway, temp cache): fresh stats arrive in 214 ms
  cold and 88 ms warm (was 588 / 572-585 ms), token load takes 238 ms cold and
  0.5 ms warm from the fingerprint cache, a 4000-file folder tree lists in
  101-108 ms (was 523 ms), idle memory is about 241-248 MB (was 246-248 MB),
  and the binary is 22.10 MB (was 22.04 MB).
- **Layout at any size**: the sidebar narrows below 1120 px and 900 px, the
  home card grid picks 1 to 4 columns from the real window width, pinned cards
  pick 1 to 3 columns, and detail pages stack their columns, tiles and action
  rows on narrow windows. Home and each project page keep their own scroll
  position, the sidebar scrolls on short windows, and modals are never wider
  than the window. Empty states have a plain title, a short reason and the
  right action (New project, Clear search, or Show all projects). Wheel
  scrolling works over the main column and sidebar; with `PROJMAP_PERF=1`
  the app logs `scroll_to_render_ms` for each wheel step. Controls are
  keyboard focusable: on a project page or dialog `Tab` / `Shift+Tab` moves
  focus through the buttons with a visible accent ring (`focus_visible`), and
  on the home view `Tab` / `Shift+Tab` moves the card highlight as before.
- **Small release binary**: the release profile uses thin LTO, one codegen
  unit and `panic = "abort"` (about 22 MB instead of 30 MB).

## Where Freebuff Desktop keeps projects

ProjMap looks in the visible folder `~/Work/desktop/` first. The Freebuff
Desktop app itself still saves its data under `~/.config/freebuff-desktop/`
(ProjMap reads it as a fallback when `~/Work/desktop` has no index yet):

- `local-projects/<uuid>/` holds the real local project folders (the
  folder name is a UUID, not the project name).
- `cloud-projects/<hash>/` holds only empty `.freebuff/` stubs for cloud
  projects. Their code lives on codebuff.com.
- `projects/<hash>-<uuid>/` holds chat state (`project.json` and
  `desktop-v2.db`), not source code.
- `state.json` maps each path to its real project name, location and
  account. That file is the index.

ProjMap does not move or import these folders. See [NOTES.md](NOTES.md) for
the full list and developer notes, and the blog post
[Where Freebuff Desktop keeps projects](https://bindles.github.io/projmap/blog/freebuff-desktop-projects.html).

## Keyboard

| Key | Action |
| --- | --- |
| `/` | Search cards |
| `←` `→` `↑` `↓` | Move the card highlight |
| `Tab` / `Shift+Tab` | Next / previous card on home; move between buttons on a project page or dialog |
| `Overview` / `Statistics` | Project page tabs (click, or reach them with `Tab`) |
| `Enter` | Open details for the highlighted card |
| `Esc` | Back to cards, close, or clear search |
| `Ctrl+K` or `Ctrl+P` | Quick jump palette |
| `Ctrl+N` | New project |
| `Ctrl+O` | Add existing folder |
| `Ctrl+R` | Refresh from disk (also reloads the Freebuff Desktop list) |
| `Enter` | Create / add / open |
| `↑` `↓` | Move in quick jump |
| `?` | Show keyboard shortcuts |

## How the health score works

Each project gets a score from 0 to 100:

- Setup files: `README.md`, `AGENTS.md`, `TODO.md`, `.git` (10 each).
- Remote link (GitHub or other): 15.
- Commits: 5 for the first, 5 more at 5 commits, 10 more at 20 commits.
- At least one commit in the last 14 days: 10.
- TODO progress: up to 10, in proportion to done tasks.
- `README.md` with at least 80 bytes: 5.

## The map file

`~/Projects/.projmap.json` is plain JSON and is safe to read or copy:

```json
{
  "version": 1,
  "root": "/home/you/Projects",
  "projects": [
    {
      "name": "projmap",
      "path": "/home/you/Projects/projmap",
      "created_unix": 1765830000,
      "visits": 4,
      "last_opened_unix": 1765900000,
      "project_id": "5505cb5c-1bf3-40a9-8891-e30810e11b0f"
    }
  ]
}
```

`project_id` is optional and comes from `.freebuff/project-id` when the
folder has one.

It does not depend on any login, account or tool config. Set `PROJMAP_ROOT`
to use a different root folder:

    PROJMAP_ROOT=/path/to/projects ./target/release/projmap

## Build and run

Needs Rust (edition 2021), `git`, and for the chat/terminal buttons:
`foot` and `xdg-open` (from `xdg-utils`). The window runs on Wayland or X11
through GPUI.

    cd ~/Projects/projmap
    cargo build --release
    ./target/release/projmap

Run in the background (for a quick manual check or from a script):

    setsid -f ./target/release/projmap >/tmp/projmap.log 2>&1 </dev/null

The desktop launcher lives at `~/.local/share/applications/projmap.desktop`.

## Test and checks

    cargo test --release
    cargo clippy --release --all-targets
    cargo fmt --check

Tests use temp folders only. They never read or change your real home
config or the Freebuff Desktop folders. Set `PROJMAP_PERF=1` to print
`perf:` lines for start, first render, background load, key and wheel
scroll timing. Use `PROJMAP_ROOT`, `PROJMAP_CACHE_DIR` and
`PROJMAP_MANICODE_DIR` with a temp fixture to try the UI without touching
real data.

## Project layout

- `src/main.rs` — all GPUI UI, state, key handling, panels, cards, charts.
- `src/projects.rs` — map file, disk sync, create, add existing, structure
  fix, first commit, remove from map, git info, frecency touch, Freebuff lock
  helpers, Freebuff Desktop state reader.
- `src/stats.rs` — file/language scan, activity, commits, TODO counts,
  health score, disk size walk, formatting helpers.
- `docs/` — the static website, blog and screenshots (published with GitHub Pages).
- `NOTES.md` — detailed developer handoff.
- `TODO.md` — the current task list.
- `LICENSE` — MIT license.

## License

MIT. See [LICENSE](LICENSE).

## Limits and notes

- The GUI was checked on screen on Wayland (headless sway, pixman renderer)
  at 700x1000, 1200x900 and 1600x1000 this round (home, pinned grid, cards,
  empty state, project Overview and Statistics), and at 907x1006, 1200x1400,
  1600x520, 700x2400 and 1600x1700 in earlier rounds. The wheel test uses a
  virtual Wayland pointer; the measured wheel-to-render time was 0.39-0.47 ms
  on the fixture. Focus rings were checked with a real `Tab` key press.
  Screenshots in `docs/screenshots/` are from an earlier round and show the
  older card and tab UI; they were not refreshed this round.
- ProjMap has one calm dark theme. Contrast was tightened for text, muted
  labels, cards, buttons and light-colour badges and accent buttons; no light
  theme was added.
- ProjMap never scans `~/Work` or `~/Deebuff` for the project map, and never
  moves them. `~/Work/desktop` is only used as the read-only Freebuff
  Desktop list.
- The Freebuff CLI launcher defaults to `~/Work`, and ProjMap's New chat
  fallback opens `~/Work` in Freebuff CLI when `Work` is in the map (add it
  with Ctrl+O if it is not listed).
- Freebuff Desktop cloud projects are listed nowhere in the map on
  purpose: their code is not on this machine.
- Token and cost totals: Freebuff Desktop on this PC has no token or cost
  fields in `state.json`, `local-projects/` or the chat database files.
  Real token counts come from Freebuff CLI chat logs and cover summary calls
  only, as labeled in the app. Freebuff CLI projects with no matching folder
  in the map are not counted.
- Not known in ProjMap: time spent (never tracked), tokens and messages when
  no Freebuff CLI logs match the folder, git state when there is no repo,
  and first seen when the map entry has no added date. ProjMap shows
  **Not known** for these and never estimates them.
