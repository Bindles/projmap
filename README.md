# projmap

A light Rust + GPUI desktop app that manages the simple project structure:
one folder = one project = one git repo.

It is made for humans, not for file trees. Projects are cards with plain
words, grouped by how they feel, not by folder paths.

## What it does

- **Cards, not a tree.** The home view shows each project as a card:
  health ring, a plain status ("Active this week", "Uncommitted changes",
  "Needs setup", "Resting"), the next step, a small 14-day activity chart,
  and a few key numbers.
- **Views in the sidebar**: All projects, Needs a hand, On a roll, Resting.
  Each view has a count. Search cards with `/`.
- **Quick jump (Ctrl+K or Ctrl+P)**: fuzzy search over all projects, sorted
  by frecency (how often and how recently you opened each one), like `z`.
  Visit counts and last-opened times are saved in the map file.
- **Project page**: health ring and rank, stat tiles, language donut,
  14-day activity bars, setup file checks, TODO progress, history and
  GitHub, recent commits, largest files, buttons to open a Freebuff chat,
  terminal, folder, GitHub or copy the path.
- **Create a project** with one name: folder, `git init`, `README.md`,
  `AGENTS.md`, `TODO.md`, first commit. A celebration banner confirms it.
- **Fix structure** adds missing setup files without overwriting anything.
- **Hidden lock tool**: open a project and press `Ctrl+Shift+U`. It shows
  `.freebuff/project-id` if present and can strip it, so the folder is not
  tied to an old Freebuff Desktop account. It removes only that id file
  (and the `.freebuff` folder if it becomes empty). Desktop app data
  outside the folder is not touched.
- **Local map file**: `~/Projects/.projmap.json` stores projects, visits
  and last-opened times. It lives in the projects root, not in any tool or
  account config. The app also finds project folders on disk.
- Stats skip `.git`, `target`, `node_modules`, build folders and binaries.
  They are cached and only recomputed on select, create, fix or refresh.

## Where Freebuff Desktop keeps projects

Freebuff Desktop saves its own projects under `~/.config/freebuff-desktop/`:

- `local-projects/<uuid>/` holds the real local project folders (the
  folder name is a UUID, not the project name).
- `cloud-projects/<hash>/` holds only empty `.freebuff/` stubs for cloud
  projects. Their code lives on codebuff.com.
- `projects/<hash>-<uuid>/` holds chat state (`project.json` and
  `desktop-v2.db`), not source code.
- `state.json` maps each path to its real project name, location and
  account. That file is the index.

ProjMap does not move or import these folders. See `NOTES.md` for the
full list and developer notes.

## Keyboard

- `/` search cards
- `Ctrl+K` or `Ctrl+P` quick jump
- `Ctrl+N` new project
- `Ctrl+R` refresh from disk
- `Ctrl+Shift+U` hidden Freebuff account lock tool (project page)
- `Enter` create / open, `Esc` cancel / clear / go back

## Build and run

    cd ~/Projects/projmap
    cargo build --release
    ./target/release/projmap

Override the root folder with `PROJMAP_ROOT=/path`.

## Test

    cargo test
