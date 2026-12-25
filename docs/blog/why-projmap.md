# Why ProjMap: projects are not a file tree

*December 16, 2026 · Design note*

A file manager tells you where files are. It does not tell you which project
needs you today. After a few months of side projects, the folder list turns
into a wall of names that all look the same. You forget why you stopped, what
you were about to do, and which repo was the one with uncommitted changes.

ProjMap is a small desktop app for the opposite idea:

> one folder = one project = one git repo.

## Cards, not trees

The home screen shows each project as a card. A card has:

- a health ring and a plain status: `Active this week`, `Uncommitted changes`,
  `No git repo`, `Needs setup`, `Resting`;
- one next step in simple words;
- a tiny 14-day activity chart;
- a compact 2x2 statistics strip: visits, CLI chats, CLI messages, and
  tokens from Freebuff CLI summary calls when the logs have them;
- files, lines and commits under the bars.

Pinned projects sit in a 1-3 column grid at the top of the home view, and the
card grid names its active sort (`MOST WORKED ON FIRST`). The top card has an
accent `#1` chip.

Each project page has two tabs: **Overview** with a short statistics summary
and the full details, and **Statistics** with visits and opens, chats and
messages, tokens, commits, active days in the last 7 and 30 days, branch,
uncommitted state, and first and last seen. Values ProjMap cannot know, like
time spent, say `Not known`; nothing is estimated.

The sidebar has four human views instead of a folder tree: **All projects**,
**Needs work**, **Active**, and **Resting**. Each view has a count. You
open the app and you see what needs you first.

## The numbers are simple on purpose

The health score goes from 0 to 100. Setup files (`README.md`, `AGENTS.md`,
`TODO.md`, `.git`) give 40 points together. A remote link gives 15. Commits
and recent activity give the rest, plus a little for TODO progress and a
README that actually says something. It is not a grade. It is a nudge.

The scan is fast because it skips `.git`, `target`, `node_modules`, build
folders and binaries, stops after 4000 files, and caches every project's
stats in memory. On start, cards paint from the small local cache; folder
stats and live sessions load first, then token logs, all off the UI thread.
Folder scans reuse cached stats for 30 seconds when the folder mtime is
unchanged, and token logs are cached by a fingerprint of chat folder, mtime
and size, so unchanged logs are not read again. `Ctrl+R` forces a full scan.
The draw loop does not read files and does not re-sort on each keystroke.

## Quick jump that learns

Press `Ctrl+K` or `Ctrl+P`. Type a few letters. ProjMap filters with a fuzzy
match and sorts by frecency: visits times three, plus a bonus for how recently
you opened the project. It works like `z`, but for your whole project list.
Names with spaces work too.

Every open, chat or terminal launch bumps the visit count in the map file.

## The map is your file

Most tools hide your projects in an account or a database. ProjMap keeps a
plain JSON file in the projects root:

```
~/Projects/.projmap.json
```

It lists each project's name, path, visit count and last-open time. It does
not read any login or account config. Copy it to another machine, back it up,
or open it in an editor. Set `PROJMAP_ROOT` to point the app at another folder.

## One key for the boring parts

`Ctrl+N` makes a new project: folder, `git init`, `README.md`, `AGENTS.md`,
`TODO.md` and a first commit. **Fix structure** adds missing setup files
without overwriting anything. **Add existing folder** (`Ctrl+O`) links a
folder from anywhere on disk into the map without moving it.

## The project id stays untouched

Freebuff Desktop puts a `.freebuff/project-id` file inside each project folder.
BuffDeck and Bufferx use that id as the stable project id. ProjMap shows it on
the project page and only reads it. ProjMap never changes or removes the file,
and it never touches the desktop app's own data outside the folder.

## Built small

ProjMap is Rust and GPUI, one binary, dark and calm, accent `#63c9c5`. It runs
on Wayland and X11. There is no web service, no sync, no account. It is a
personal tool for a calm projects folder, published so you can read it, fork
it and change the rules.

Source and releases: <https://github.com/Bindles/projmap>
