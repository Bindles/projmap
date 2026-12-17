# ProjMap - developer notes

Detailed handoff for the next dev session. Read this before you change code.

## State right now

- Build: `cargo build --release` is clean (no warnings).
- Tests: `cargo test --release` -> 14 pass (9 in `projects.rs`, 6 in `stats.rs`, minus shared count).
- Binary: `~/Projects/projmap/target/release/projmap`.
- Launcher: `~/.local/share/applications/projmap.desktop`.
- Last commit: `c0bf55d` on `main` (not pushed, `gh` is not logged in).
- The GUI has **not** been checked on screen by an agent. The user must
  look at it and report layout or key problems.

## Files

- `src/main.rs` (~104 KB): all GPUI UI, state, key handling, panels, cards,
  charts. Do not add a framework on top. Keep it one file until it hurts.
- `src/projects.rs` (~19 KB): map file (`~/Projects/.projmap.json`), disk
  sync, `create_project`, `ensure_structure`, `git_info`, `touch` (frecency),
  `freebuff_lock`, `strip_freebuff_lock`.
- `src/stats.rs` (~20 KB): file/language scan, 14-day activity, recent
  commits, largest files, TODO counts, health score, frecency helpers.

## Rules that must not break

1. One folder = one project = one git repo. Root is `~/Projects`
   (override with `PROJMAP_ROOT`).
2. Never move `~/Work` or `~/Deebuff` projects. Never move or strip any
   real Freebuff project unless the user asks.
3. The map file must stay account independent: `~/Projects/.projmap.json`
   only. Never read login data to build it.
4. No project tree in the sidebar. Cards and plain words only.
5. Stats are cached in `HashMap<String, ProjectStats>` and only recomputed
   on select, create, repair, refresh. Keep the draw loop file-free.
6. Stats scan skips `.git`, `target`, `node_modules`, `.venv`, `venv`,
   `dist`, `build`, `.cache`, `__pycache__`, `.next`, `.idea`, `.vscode`,
   `vendor`, hidden files, binaries >1.5 MB. Budget is 4000 files.

## UI map (main.rs)

- Sidebar: 4 views with counts: All projects, Needs a hand, On a roll,
  Resting. Filter logic: `needs_hand` = `!all_ok || dirty`;
  `OnRoll` = has commits in the last 7 days; `Resting` = neither.
- Home: project cards (health ring, status text, next step, 14-day mini
  activity chart, key numbers). Sort pills: Name, Health, Recent
  (default Recent = frecency). `Ctrl+R` refreshes from disk.
- Quick jump palette (`Ctrl+K` / `Ctrl+P`): fuzzy match, sorted by
  frecency = `visits * 3 + recency bonus` (6 if <1h, 4 if <1d, 2 if <7d,
  0.5 if <30d). `Enter` opens, arrows move, `Esc` closes.
- Project page: health ring and rank, stat tiles, language donut
  (`canvas()` + `PathBuilder::fill()` + `window.paint_path`), 14-day
  activity bars, setup file checks, TODO progress, history/GitHub,
  recent commits, largest files. Actions: new Freebuff chat
  (`foot -D <path> -e freebuff`), terminal, folder, GitHub, Copy path
  (`cx.write_to_clipboard`).
- Create project (`Ctrl+N`): one name; makes folder, `git init`, README,
  AGENTS, TODO, first commit. Celebration banner on success.
- Hidden lock tool (`Ctrl+Shift+U` on a project page): shows
  `.freebuff/project-id`, and strips only that file (plus `.freebuff` if
  it becomes empty). It never touches `~/.config/freebuff-desktop`.
- Search (`/`): filters cards by name.
- Keys: `/`, `Ctrl+K`, `Ctrl+P`, `Ctrl+N`, `Ctrl+R`, `Ctrl+Shift+U`,
  `Enter`, `Esc`.

## Keyboard / GPUI notes

- GPUI 0.3 via `gpui_platform::application` (wayland + x11).
- Theme: dark; accent `0x5cc8c8`; cards `0x1f2330`; border `0x2c3140`.
- Fonts: `Adwaita Sans` (UI), `Adwaita Mono` (code).
- Window: 1240x860 default, min 1040x680.
- `.w(relative(frac))`, `.gap(px(2.))`, `.text_size(px(..))`,
  `rgb(c).alpha(0.14)` all work. `canvas()` for donuts.
- Run detached for a manual look:
  `setsid -f ./target/release/projmap >/tmp/projmap.log 2>&1 </dev/null`.

## Where Freebuff Desktop keeps projects (found Dec 16, 2026)

Freebuff Desktop (the AppImage, `~/.local/bin/freebuff.AppImage`) stores
everything under `~/.config/freebuff-desktop/`:

- `local-projects/<uuid>/` -> the real local project folders. The folder
  name is a UUID, not the project name. These hold real code (40 GB total
  on this machine) and a `.freebuff/project-id` lock file. Most are not
  git repos.
- `cloud-projects/<hash>/` -> only empty `.freebuff/` skeletons for
  cloud projects (the code lives on codebuff.com, not here). 30 entries.
- `projects/<project-hash>-<uuid>/` -> per-project chat state:
  `project.json` + `desktop-v2.db` (SQLite + WAL). 37 entries, ~11 MB.
  No source code here.
- `state.json` -> the index. `projects` maps folder path -> project
  record: `id`, `name`, `location` ("local" or "cloud"), `apiHost`,
  `accountId`, `cloudProjectId`, `sources`. Also `recentProjects` (list
  of local project paths) and `authSessions` (tokens; never read or copy
  these for the map).
- `~/.config/Freebuff/` is the Electron/Chromium browser cache only.

Local projects found in `state.json` on Dec 16, 2026:

| Name | Folder under `local-projects/` | Size | Git |
| --- | --- | --- | --- |
| `2pc21` | `c69746be-78b9-4a62-85fd-7cbf0537c14f` | 8 KB | no (empty) |
| `comm` | `74d22de3-fc91-4dc2-992c-a0a45e63cf19` | 12 KB | no |
| `freebuff-bindles` | `cd60cb15-f37b-4a10-af3b-f9fe26b6e353` | 409 MB | no |
| `freebuff-xl` | `002f4d81-a92d-4498-a9c2-420ddab5ad21` | 7.1 GB | no |
| `Port` | `4f87bbd4-d6a9-4ca5-b0a9-0b8c90f23cc0` | 7.6 GB | yes |
| `rails-of-ui` | `1f04b089-44c6-4d45-b9c6-eb0e1bc4078c` | 18 GB | no |
| `Spagent` | `60787210-5d2b-4645-88df-edf26a55a2b6` | 7.3 GB | no |

The lock file is `.freebuff/project-id` inside each local project folder.
Example: `~/Projects/agent2agent/.freebuff/project-id` =
`5505cb5c-1bf3-40a9-8891-e30810e11b0f`. ProjMap's hidden tool removes
only that file.

## Useful next steps (ranked)

1. **Find Freebuff Desktop projects in ProjMap (read-only).**
   Add a view or section "From Freebuff Desktop" that reads
   `~/.config/freebuff-desktop/state.json` only if it exists, lists
   `location == "local"` projects with their real `name` and UUID path,
   and lets the user open the folder or a chat there. Never move them.
   Acceptance: works with no state.json (section hidden), shows the 7
   names above, and a refresh after the app creates a new project picks
   it up. Keep it read-only; do not add these to `.projmap.json` unless
   the user asks.
2. **Add existing folder.** A small `+ Add folder` action (or CLI flag)
   to link an existing project folder that lives outside `~/Projects`
   into the map. Avoid moving anything.
3. **Visual check with the user.** Ask for a screenshot or report:
   sidebar counts, card spacing at 1040 px wide, palette colors,
   project page scroll, donut rendering. Fix what they see.
4. **Repo health in the card.** Show "no git" / "no remote" clearly.
   Most Freebuff folders have no `.git`; the user may want a one-key
   "make it a git repo" action (init + README/AGENTS/TODO + commit).
5. **Cleanup helper for Freebuff Desktop.** Non-destructive: show the
   40 GB total and per-project size so the user can see what takes
   space. Never delete without a clear yes.
6. **Palette extras.** Let `/` and the palette accept spaces for names
   with spaces (for example "Disuss Putting Omarchy").
7. **Fix-structure on folders with no git.** `ensure_structure` already
   runs `git init`; check that it works on large Freebuff folders without
   scanning everything, and that it does not add `.gitignore` over an
   existing one.
8. **Tests to add with any of the above.** Keep tests temp-dir based
   like the current ones. Do not test against the real home config.

## Verify

    cd ~/Projects/projmap
    cargo test --release
    cargo build --release

`bindles/filesys` on GitHub returned 404 on Dec 16, 2026. If the user
gives access or a link, read it and align the card design with its
"humans do not think in trees" idea.
