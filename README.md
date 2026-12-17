# projmap

A light Rust + GPUI desktop app that manages the simple project structure:
one folder = one project = one git repo.

## What it does

- Shows all projects under `~/Projects` in a sidebar.
- Creates a new project with one name: folder, `git init`,
  `README.md`, `AGENTS.md`, `TODO.md`, first commit.
- Keeps a local map file: `~/Projects/.projmap.json`.
  It is a plain JSON file in the projects root, not in any tool or account
  config. The app also finds project folders on disk and adds them to the map.
- Shows the git branch, last commit and GitHub link (read from `git remote origin`).
- Checks the structure (`README.md`, `AGENTS.md`, `TODO.md`, `.git`)
  and can add the missing files without overwriting existing ones.
- Dashboard for the selected project:
  - Health score ring and rank (BABY STEPS -> LEGEND).
  - Stat tiles: files, lines, commits, disk size.
  - Language mix donut chart with a colored legend.
  - 14-day commit activity bar chart and best streak.
  - TODO progress bar (done vs open tasks in `TODO.md`).
  - A fun status line per project.
- Stats skip `.git`, `target`, `node_modules`, build folders and binary files.
- Buttons: New Freebuff chat (`foot` + `freebuff` in the folder),
  Terminal here, Open folder, Open GitHub.
- Shortcuts: `Ctrl+N` new project, `Ctrl+R` refresh from disk,
  `Enter` create, `Esc` cancel.

## Build and run

    cd ~/Projects/projmap
    cargo build --release
    ./target/release/projmap

Override the root folder with `PROJMAP_ROOT=/path`.

## Test

    cargo test
