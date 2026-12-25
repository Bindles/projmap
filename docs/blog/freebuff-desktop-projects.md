# Where Freebuff Desktop keeps your projects

*December 16, 2026 · Guide*

You open Freebuff Desktop, see a project, then open your file manager and
cannot find it. The reason is simple: Freebuff Desktop does not store local
projects in `~/Projects`. It keeps them in its own config folder, under a UUID
folder name.

Everything lives under:

```
~/.config/freebuff-desktop/
```

## The folder map

| Path | What it holds |
| --- | --- |
| `local-projects/<uuid>/` | The real local project folders. The folder name is a UUID, not the project name. These hold real code. |
| `cloud-projects/<hash>/` | Only empty `.freebuff/` stubs for cloud projects. The code lives on codebuff.com, not on this machine. |
| `projects/<hash>-<uuid>/` | Per-project chat state: `project.json` and `desktop-v2.db`. No source code here. |
| `state.json` | The index. Maps each folder path to its real name, location and account. |
| `~/.config/Freebuff/` | The Electron / Chromium browser cache only. Nothing useful here. |

## How to find a project by name

Open `state.json` and look for projects with `"location": "local"`:

```
jq -r '.projects | to_entries[] | select(.value.location=="local") | "\(.value.name) | \(.key)"' \
  ~/.config/freebuff-desktop/state.json
```

The left side is the project name you see in the app. The right side is the
real folder. To jump there:

```
cd "$(jq -r '.projects | to_entries[] | select(.value.location=="local" and .value.name=="Port") | .key' \
  ~/.config/freebuff-desktop/state.json)"
```

## Local projects found on this machine

| Name | Folder under `local-projects/` | Size | Git |
| --- | --- | --- | --- |
| `2pc21` | `c69746be-78b9-4a62-85fd-7cbf0537c14f` | 8 KB | no (empty) |
| `comm` | `74d22de3-fc91-4dc2-992c-a0a45e63cf19` | 12 KB | no |
| `freebuff-bindles` | `cd60cb15-f37b-4a10-af3b-f9fe26b6e353` | 409 MB | no |
| `freebuff-xl` | `002f4d81-a92d-4498-a9c2-420ddab5ad21` | 7.1 GB | no |
| `Port` | `4f87bbd4-d6a9-4ca5-b0a9-0b8c90f23cc0` | 7.6 GB | yes |
| `rails-of-ui` | `1f04b089-44c6-4d45-b9c6-eb0e1bc4078c` | 18 GB | no |
| `Spagent` | `60787210-5d2b-4645-88df-edf26a55a2b6` | 7.3 GB | no |

Most of them are not git repos. The biggest ones take 7 to 18 GB, mostly
dependencies and build output.

## The `.freebuff/project-id` lock file

Each local project folder has a small file:

```
<project>/.freebuff/project-id
```

It holds a UUID. That id ties the folder to a Freebuff Desktop project and
account. BuffDeck and Bufferx use it as the stable project id. ProjMap shows it
on the project page and only reads it. ProjMap never changes or removes that
file, and it never touches desktop app data outside the folder.

## What ProjMap does with this

ProjMap reads `state.json` (and falls back to `state.json.bak`) and shows
every project in a read-only section on the home screen: the local folders
with **Open folder**, **Copy path**, **New chat** and optional **Show sizes**,
and the cloud projects as a compact list. It uses only the name, location
and path, and it also scans `local-projects/` so a broken index never hides
a folder. ProjMap never moves these folders and never adds them to your map
unless you use **Add existing folder** yourself.

## What about stats and tokens?

Freebuff Desktop `state.json`, `local-projects/` and the chat database files on
this PC store no token totals or chat logs. So ProjMap shows token and
chat-log counts only from Freebuff CLI logs (the manicode projects folder),
matched by folder name or project id, and says **Not known** when no logs
match. Token counts cover "Conversation summary completed" events only, not
all chat use; chat and message counts come from CLI chat logs. Freebuff
Desktop rows still give real local data: visits and opens from the ProjMap
map file, git commits and active days, disk size, branch and uncommitted
state. Time spent is not tracked. See the main README for the full list.

Token logs load after folder stats and live sessions, so cards update sooner.
ProjMap caches token logs by a fingerprint of chat folder, log mtime and size,
so unchanged logs are not read again, and the desktop list is read only from
the local index file. BuffDeck rows appear only when BuffDeck is running, and
only on a project page or a pinned card, because `buffdeck --fleet-json` takes
about 450 ms.

See also: [Why ProjMap](why-projmap.html).
