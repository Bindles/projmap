# projmap

A light Rust + GPUI desktop app that manages the simple project structure:
one folder = one project = one git repo.

## What it does

- Shows all projects under `~/Projects` in a sidebar, with a health score
  and a 7-day commit sparkline per project.
- Creates a new project with one name: folder, `git init`,
  `README.md`, `AGENTS.md`, `TODO.md`, first commit.
- Keeps a local map file: `~/Projects/.projmap.json`.
  It is a plain JSON file in the projects root, not in any tool or account
  config. The app also finds project folders on disk and adds them to the map.
- Checks the structure (`README.md`, `AGENTS.md`, `TODO.md`, `.git`)
  and can add the missing files without overwriting existing ones.
- Overview dashboard (the "Overview" item):
  - Fleet health ring and average health.
  - Total tiles: projects, lines, commits, disk size.
  - Merged language mix donut chart.
  - Project size bars (lines per project, colored by health).
  - Leaderboard sorted by health; click a row to open a project.
- Project dashboard:
  - Health score ring, percent and rank (BABY STEPS -> LEGEND).
  - Stat tiles: files, lines, commits, disk size.
  - Language mix donut chart with a colored legend.
  - 14-day commit activity bar chart and best streak.
  - Structure badges and TODO progress bar (done vs open tasks).
  - Git card: branch, clean/uncommitted badge, last commit, GitHub link.
  - Recent commits list (short hash, subject, relative time).
  - Largest files list with size bars.
  - A fun status line per project.
- They are fun touches: celebration banner on create / structure fix,
  ranks, streaks and a status star line.
- Stats skip `.git`, `target`, `node_modules`, build folders and binary files.
- Buttons: New Freebuff chat (`foot` + `freebuff` in the folder),
  Terminal here, Open folder, Open GitHub.
- Keyboard: `/` search projects, `↑`/`↓` move selection, `Ctrl+N` new
  project, `Ctrl+R` refresh from disk, `Enter` create, `Esc` cancel/clear.
- Sidebar: click "Sort: Name" to cycle sorting by Name, Health or Recent.

## Build and run

    cd ~/Projects/projmap
    cargo build --release
    ./target/release/projmap

Override the root folder with `PROJMAP_ROOT=/path`.

## Test

    cargo test
