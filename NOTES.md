# ProjMap - developer notes

Detailed handoff for the next dev session. Read this before you change code.

## State right now

- Repo: https://github.com/Bindles/projmap (public), branch `main`.
- Website: https://bindles.github.io/projmap/ (GitHub Pages from `docs/`).
- Release: v1.0.0 with a Linux x86_64 tarball (v0.2.0 was before it).
- Build: `cargo build --release` is clean (no warnings), clippy clean.
- Tests: `cargo test --release` -> 44 pass (3 in `main.rs`, 30 in `projects.rs`, 11 in `stats.rs`).
- Binary: `~/Projects/projmap/target/release/projmap`.
- Launcher: `~/.local/share/applications/projmap.desktop`.
- GUI was checked on screen in private headless sway at 700x1000, 1200x900
  and 1600x1000 this round (home, pinned grid, cards, empty state, project
  Overview and Statistics; plus 907x1006, 1200x1400, 1600x520, 700x2400 and
  1600x1700 in earlier rounds). Screenshots in `docs/screenshots/`
  (`home.png`, `project.png`, `quick-jump.png`, `help.png`) are from an
  earlier round and show older cards/tabs; they were not refreshed.

## What changed in the latest rounds

- Speed and UI pass (Dec 25, branch `improve-home-clarity`):
  - Fixed wait found: `buffdeck --fleet-json` takes about 451 ms and ran at
    start and in the 5 s live poll even when BuffDeck was closed (`ctl.env`
    missing). `buffdeck_sessions()` now returns empty unless
    `buffdeck_running()`, `buffdeck_supports_open_folder()` skips the helper
    when closed, and fleet rows load lazily (`spawn_deck_fetch`) only when a
    project page is open or a pin needs them, on a slow 15 s loop.
  - Staged load: stage 1 (`load_stats_live`) applies folder stats plus fast
    live reads (HUD, Bufferx, Deck rows, Desktop list); stage 2 (`load_tokens`)
    applies token logs after. Both are off the UI thread; the first cards
    still paint from `app-cache.json` (v1 now also stores `saved_unix`,
    `stats_mtime` and the token fingerprint cache).
  - Folder scan cache: `CACHE_TTL_SECS = 30`; `load_stats_live` reuses saved
    stats when they are fresh, the project folder mtime matches and the run
    is not forced. `Ctrl+R` forces a full rescan. New `stats::dir_mtime`.
  - Token cache: `TokenCacheEntry { files: Vec<(chat, mtime_secs, size)>,
    usage }` keyed by `token_cache_key(manicode, folder)`. Unchanged logs
    skip file reads; log lines are scanned with byte search (`has_bytes`) and
    only parsed as UTF-8 when needed. New `chat_log_fingerprint`,
    `token_usage_many_cached`; old `token_usage_many` kept as a wrapper.
  - Project open no longer runs `refresh_stats` or sync `dir_size`; git
    detail stays sync, full folder size runs in `spawn_detail_disk`.
  - List hot path: `ensure_order`, `visible_indices`, `ensure_frecency` and
    `palette_indices` return registry indexes (no `Project` clones); lowercase
    name/path index and sort order are cached by `data_rev` + `order_mode`,
    so typing or polling does not re-sort. `empty_stats()` is a static
    `OnceLock`. Render resolves indices before borrowing projects.
  - UI: compact 2x2 card stat strip (`stat_cell`: visits, CLI chats, CLI
    messages, tokens; `Not known` when missing), stronger `#1` accent chip
    and border, pinned cards in a 1-3 column grid (3 wide, 2 laptop, 1 narrow)
    with compact setup line (`✓`/`✕`) and larger name, sort heading row above
    the grid, `MOST WORKED ON` heading matches the active sort, pinned section
    hidden during search or non-All views, Statistics tab split into
    **Visits and time** and **Git and activity** cards plus **Tokens and
    chats**, shorter tile labels, clearer empty states with title, reason and
    action button, `action_plain` uses CARD_HI with hover border, focusable
    card Details/Pin buttons. In-app help mentions sort and pins.
  - Measured with `PROJMAP_PERF=1` on the real map (52 projects, 291 MB CLI
    logs, headless sway 1200x900, temp cache, same 3 s wait, old binary
    saved): first render 115-120 ms before, 114-117 ms after; fresh stats
    `background_loaded_ms` 588 ms cold / 572-585 ms warm before, 214 ms cold /
    88 ms warm after; token load 238 ms cold (scan) and 0.5 ms warm from the
    fingerprint cache; 4000-file folder tree 523 ms before, 101-108 ms after;
    idle RSS 246-248 MB before, 241-248 MB after (warm ~241 MB); binary
    22,041,672 bytes before, 22,101,064 bytes after (+59 KB); cache 105 KB
    (was 97 KB).
  - Checks: `cargo test --release` 44 pass, clippy clean, fmt clean.
  - UI viewed at 1600x1000, 1200x900 and 700x1000 (home, pinned grid, cards,
    empty Resting state, project Overview, Statistics tab) with a fixture and
    virtual pointer. Not done on purpose: no light theme (one dark theme,
    contrast tightened), docs screenshots not refreshed, token logs still load
    in full because cards show them (deferred only by stage 2), no new deps.
- Statistics, UI and cleanup pass (Dec 25, branch `improve-home-clarity`):
  - Data: `TokenUsage` in `src/projects.rs` now has `messages` and counts
    `chats` for every chat folder with `log.jsonl` (not only chats with
    summary calls). `messages` counts `[send-message] Sending message with
    sdk run config` events. `has_tokens()` means at least one summary call;
    `has_activity()` means chats, messages or tokens. New token fields have
    `#[serde(default)]` so old caches load. `token_usage_many` stores any
    project with `has_activity()`. `stats.rs` gains `date_text()` (UTC
    calendar date, `unknown` for 0) and one generic `parallel_map()`.
  - Project page: two tabs, `Overview` and `Statistics` (`stats_tab` state,
    reset on select/view change). Overview shows a short
    `STATISTICS · SHORT SUMMARY` card + `Full statistics →`. Statistics
    shows 8 stat tiles, `VISITS, CHATS AND TIME` rows, `TOKENS AND CHATS`
    detail, the 14-day activity card and a sources card. Every unknown says
    `Not known` with the reason: time spent (never tracked), tokens/messages
    with no CLI logs, git rows with no repo, first seen with no added date.
    Visits count ProjMap opens only. Sources: map file, git, Freebuff CLI
    manicode logs, nothing estimated.
  - Redundancy: pulled repeated blocks into `project_status`,
    `status_line`, `health_parts`, `mono_line`, `plural` (replaces
    `count_word`), `token_summary`, `chat_summary`, `focus_ring`,
    `reset_overlays`, `apply_loaded`, `tab_button`, and `parallel_map` for
    stats/dirs/tokens. Roughly 200 lines of repeated code folded into
    helpers; net source grew by 535 lines because the new statistics page
    adds about 480 lines (src total 10,108 -> 10,643).
  - UI: calmer palette (`BG 0x101219`, `CARD 0x1c202b`, `BORDER 0x303747`,
    `TEXT 0xedf0f6`, `DIM 0x9aa4b8`, `ACCENT 0x63c9c5`), stronger text
    contrast, pinned-card next-step on its own line (no squeeze on narrow
    windows), detail labels 140 px, buttons not stretched full width,
    help panel explains the tabs and Tab focus.
  - Focus rings: `action_primary`, `action_plain`, `action_ghost`,
    `action_ghost_accent`, `side_row`, `side_button` and `tab_button` are
    `.focusable().tab_stop(true).focus_visible(focus_ring)`. On a project
    page or dialog `Tab` / `Shift+Tab` calls `window.focus_next/prev`; on
    home `Tab` still moves the card highlight. Checked with a real `Tab` key
    press in headless sway: focus ring shows on the Statistics tab and the
    Back to overview button.
  - Wheel timing: `detail-scroll` has `.on_scroll(...)`; with
    `PROJMAP_PERF=1` it logs `scroll_to_render_ms` and `render_ms`. Wheel
    events were sent with a small virtual Wayland pointer client
    (`wlr_virtual_pointer_unstable_v1`, move + axis_source/axis_discrete +
    axis; source in `/tmp/vptr`, not in the repo or dependencies). Measured
    wheel-to-render: 0.39-0.47 ms (render 0.37-0.45 ms), 8 steps on the
    fixture. Clicks and Tab were also sent with this pointer / `wtype`.
  - Checks: `cargo test --release` 44 pass, clippy clean, fmt clean.
  - Measured on the real map (52 projects, 291 MB CLI logs, headless sway,
    temp cache): first render 105.8 ms cold / 128.0 ms warm (was 118.4 /
    118.8; the warm run varies with startup, render itself 1.00-1.55 ms),
    background load 556.9 / 558.6 ms (was 557 / 570), binary 22,041,672
    bytes (was 21,979,592, +62 KB from the new page), idle RSS 246.3-246.9
    MB (was 244.1), idle CPU 0. Small regression in weight and RSS from the
    new statistics page; no new dependencies. Cache still 96 KB.
- Polish and speed pass (Dec 24):
  - Detail **Token use** row and pinned-card token line were checked on
    screen in a private headless sway (`1600x1700`, temp `PROJMAP_ROOT`,
    `PROJMAP_CACHE_DIR`). Fixed: detail numbers now use `human_tokens` for
    every part (`241k input (239.6k cached) · 2.5k output`), the detail row
    is cyan when real counts exist, both labels say `summary calls only`,
    pinned meta and token lines wrap instead of truncating. `human_tokens`
    drops `.0` (`19.0M` -> `19M`).
  - Speed: `new()` now does only `Registry::load()`, the saved cache and
    `freebuff_state_path()`. Stats (`project_stats_many`), token logs,
    Freebuff Desktop rows, `buffdeck --fleet-json`, HUD sessions, Bufferx,
    `rebuild_links` all run in one background task and replace the cache;
    the 5 s live poll also runs off the UI thread. Removed the blocking
    `refresh_stats` fallback from `render`. Cache: `AppCache` v1 JSON with
    `ProjectStats` + `TokenUsage` at `~/.cache/projmap/app-cache.json`
    (`PROJMAP_CACHE_DIR` override), atomic rename write, written after the
    background load and `Ctrl+R`. `Serialize`/`Deserialize` added to
    `ProjectStats`, `LangSlice`, `DayBar` (label is now `String`),
    `CommitInfo`, `Checks`, `TokenUsage`.
  - Measured with `PROJMAP_PERF=1` on the real map (31 projects, 291 MB CLI
    logs, same PC): process start to first render was 1392 ms before
    (new() 1214 ms) and is 239 ms cold / 254 ms warm after (new() 0.2-0.4 ms);
    fresh background data arrives at ~1.3 s and replaces the cached cards.
    Search keystroke to render stays ~0.7-1.0 ms (was ~0.7 ms; already fast).
    No spinner exists in the app, so none was removed.
  - Tests: 43 pass; `cargo clippy --release --all-targets` clean.
  - Still not viewed on screen: the Clear search button in the empty
    filtered state (keyboard input in the private sway stopped after one
    Escape; the real session was not used for typing).
- Home clarity pass (Dec 24):
  - Default home sort is now **Most worked on** (sort pill order: Most
    worked on, Name, Health, Recent). Cards in that sort show a `#1`/`#2`
    rank mark; the top card is cyan, ranks 2-3 purple.
  - New read-only token reader in `src/projects.rs`: `TokenUsage`, `manicode_dir()`
    (`PROJMAP_MANICODE_DIR`, else `$XDG_CONFIG_HOME/manicode/projects`, else
    `~/.config/manicode/projects`), `token_usage_in_dir`, `token_usage_many`.
    It reads `chats/*/log.jsonl` for "Conversation summary" events that carry
    `input_tokens`/`cached_input_tokens`/`output_tokens` (real data only; no
    invented numbers). Matched to projects by folder name or `project_id`.
    Cached in app state at startup and on `recompute_stats` (Ctrl+R); the
    draw loop does not scan logs.
  - Header shows the real total (19.0M tokens across mapped projects on this
    PC, 111 summary calls in 24 chats) and labels it as summary calls only.
    Cards, pinned cards and the detail **Token use** row show per-project
    totals; the old note stays when no counts exist.
  - Cards always show `Last commit <age>`; the stale warning still shows
    for repos with no commits in 30 days.
  - Empty filtered state has a **Clear search** button.
  - Tests: `token_usage_reads_summary_calls_only`,
    `human_tokens_is_short_and_plain` (43 pass total).
  - Checked on screen on Wayland/Hyprland at 1100x734 with a temp
    `PROJMAP_ROOT` fixture: header token line, sort row and `#1`/`#2` rank
    cards. The detail view and pinned-card token rows were not viewed on
    screen.
- At-a-glance cards (Dec 23):
  - Card names are `text_xl` and first in the card header; pinned cards get a
    yellow ★ next to the name and sort before other cards in every sort.
  - New sort pill **Most worked on** (`SortMode::MostWorked`) uses
    `most_worked_score` from recent commits (7d/30d), active days and visits
    with a small recency bonus.
  - Home header shows **Last 7 days / Last 30 days**: commits, active days
    and projects touched via `work_summary` over cached `ProjectStats`.
  - New cached stats: `commits_7d`, `commits_30d`, `active_days_7d`,
    `active_days_30d`, `active_day_nums`, `last_commit_ts`, `has_upstream`,
    `ahead`, `behind`. `is_stale` flags a repo whose last commit is older
    than 30 days; the card shows a warning.
  - Card git line (`card_git_state`): branch, ahead/behind, uncommitted
    changes. Card signal line: visits, live Freebuff chats and 7d commits.
  - Token use: checked `~/.config/freebuff-desktop/state.json` (42 project
    records, no token/cost fields), `local-projects/` (only `.freebuff`
    ids) and all 42 `desktop-v2.db` files (63 threads; no token/cost usage
    columns, `messages.metrics_json` empty). ProjMap says plainly that
    Desktop stores no token or cost totals here and shows visits, live chats
    and recent activity instead. No invented numbers.
  - Detail view adds **Recent work**, **Token use** and **Real signal** rows.
  - Tests: `work_summary_and_sort_score_use_recent_activity_and_visits`,
    `stale_projects_have_no_commits_in_30_days`,
    `card_git_state_shows_branch_ahead_behind_and_changes`.
  - Checked on screen on the real Wayland session with a temp root at
    1100x760 and 1100x1000: header shows the 7/30-day work line and the
    token-use note; the sort row shows **Most worked on**; the pinned card
    and first grid card show the bigger name, ★ mark, `master · 1 ahead`
    branch line, signal line and Details/Pin buttons. Nick's own running
    ProjMap window was left untouched.
- Project detail view (Dec 23):
  - Cards can be highlighted with the arrow keys; `Enter` opens the detail
    view for the highlighted card. Every home card has a **Details** button
    (`card-details`), and a click on the card still opens the same view. The
    back link reads **← Back to cards · Esc (view)** and `Esc` returns to
    the cards.
  - The project page now has a **DETAILS · FULL PICTURE** card: full path,
    raw remote, clickable GitHub link, branch and local branch count,
    ahead/behind from the upstream, uncommitted file count, last commit with
    short date and relative age, setup files present/missing, TODO progress,
    health score, file/folder/line counts, language lines, measured folder
    size (capped at 250,000 entries), and Freebuff Desktop local status when
    the folder is a Desktop local project. A **HEALTH SCORE DETAILS** card
    lists every scoring rule and its points.
  - `GitDetail` / `git_detail` (`src/projects.rs`) read upstream distance,
    uncommitted file count, last commit timestamp and short date with `git`.
    `freebuff_desktop_status` matches local Freebuff Desktop rows.
    `health_breakdown` (`src/stats.rs`) returns the score parts and
    `health_score` sums them. `ProjectStats` now keeps `remote` and
    `readme_bytes`. The detail git and disk values are measured when a
    project is opened (not in the draw loop).
  - Tests: `git_detail_reads_upstream_distance_and_changes`,
    `freebuff_desktop_status_matches_local_projects_only`,
    `ahead_behind_reads_in_plain_words`, plus the health breakdown in
    `health_and_rank_rise_with_structure`.
  - Checked on screen on the real Wayland session with a temp root at
    1100x760: home cards show the highlight and Details button, `Enter` opens
    the detail view (full path, remote, GitHub link, branch, ahead/behind,
    uncommitted count, last commit with date, setup files, TODO, file/language
    counts, disk size, Freebuff Desktop status), and `Esc` returns to the
    cards. A taller 1100x1000 shot confirmed the lower rows.
- Home search on path (Dec 22): `/` search now matches the full project path
  as well as the name (`card_matches_search`), like quick jump already did.
  Test: `card_search_matches_name_and_path`. `__pycache__/` and `*.pyc` are
  ignored in `.gitignore`.
- Live Freebuff focus (Dec 21):
  - `HudSession` keeps `id`, `tmuxSession`, `pid`, `task`, `statusLabel`,
    `statusColor`, `statusIcon`, `accountColor`, `windowTitle`,
    `windowAddress`, `workingSince` and `chatId` from the HUD snapshot.
  - `parse_hypr_clients` reads `hyprctl -j clients`; `window_address_for`
    picks the snapshot address if that client still exists, else a client
    with the same `windowTitle`, else a title containing
    `[Project](Chat title)`. `focus_hud_session_with` / `focus_hud_session`
    run `hyprctl dispatch 'hl.dsp.focus({ window = "address:0x…" })'`
    (Hyprland 0.57 Lua dispatch) and fall back to the old
    `focuswindow address:` form. `PROJMAP_HYPRCTL_BIN` overrides `hyprctl`.
  - `live_session_row` is clickable and appears in a global **LIVE FREEBUFF**
    section on the home view, pinned cards (up to 2), tile panes (up to 2)
    and a **FREEBUFF SESSIONS NOW** card on the project page (all sessions
    whose cwd is the folder or inside it). Project cards show a live count
    line. Status bar reports focus success or a closed-window error.
  - Tests: `focus_hud_session_uses_lua_dispatch_and_title_fallback`; the HUD
    parse test checks the new fields, color parsing and subfolder matching.
  - Checked on screen in a temp root (home view and project page, sample HUD
    snapshot). The Lua `hl.dsp.focus` command was checked with real
    `hyprctl`; the row click path is covered by the fake-hyprctl unit test,
    not by a mouse click.
- Pinned apps + Work open fix (Dec 21):
  - `Project.pinned` (`#[serde(default)]`) is saved in `.projmap.json`;
    `MAX_PINNED = 4`. `Registry::toggle_pin(path)` pins/unpins and returns
    `"You can pin up to 4 apps. Unpin one first."` past the limit;
    `load_from` clamps pins to 4 if the map file was edited by hand.
  - Home view: a **PINNED APPS** section at the top shows one detailed
    `pinned_card` per pinned app (health ring, status, Development state,
    last commit, 14-day activity, branch/files/lines/commits/languages,
    TODO, uncommitted changes, setup checks, live Freebuff HUD chat titles,
    BuffDeck line, Open page / New chat / Terminal buttons). With no pins a
    compact hint row shows how to pin. Cards have a `☆ Pin` / `★ Unpin`
    button (`cx.stop_propagation()` so the card does not open); the same
    button is on the project page and tile pane. Quick jump sorts pinned
    apps first.
  - Live state: `freebuff_hud_sessions()` reads
    `$XDG_STATE_HOME/freebuff-hud/status.json` else
    `~/.local/state/freebuff-hud/status.json` (same as the HUD widget); a
    snapshot older than 15 s is ignored. `hud_sessions_for(folder)` matches
    cwd equal to the folder or inside it. `poll_live` runs every 5 s via a
    detached GPUI task (HUD sessions, BuffDeck running state and fleet
    sessions) and calls `cx.notify()` only when something changed.
  - **New chat opens Work again**: `buffdeck_supports_open_folder()` now
    also needs `ctl.env` in the BuffDeck home (`buffdeck_can_open_folder`);
    `launch_chat` re-checks this, runs `buffdeck-msg open-folder` with a
    pipe-free `Command` (not detached), and falls back to
    `foot -D <folder> -e freebuff` if the helper exits non-zero. Root cause
    was the helper printing `open-folder` in its help while BuffDeck was
    stopped; the detached helper failed silently and no chat opened.
  - Tests: `pin_toggle_respects_the_limit_and_persists`,
    `hud_sessions_are_fresh_and_match_subfolders`, plus the `ctl.env` check
    in `open_folder_is_detected_from_the_helper_help`.
- Completion tasks (Dec 17):
  - Bufferx read-only line on the project page: reads `registry.json` and
    `live-copy/*.json` from `PROJMAP_FBX_DIR` / `$XDG_CONFIG_HOME/fbx` /
    `~/.config/fbx` (honors `FBX_LIVE_COPY_DIR`), matches by
    `.freebuff/project-id` first and path second, and shows one quiet line:
    `Bufferx · home PC: ... · policy: ... · live copy: ...`. Missing or
    broken files are ignored. No writes, no network; cached per load/refresh.
  - Moved folders: `Project.project_id` is now stored in `.projmap.json`
    from `.freebuff/project-id` (read-only). A missing entry whose id is
    found in another map entry or a Freebuff Desktop local folder shows an
    **Update path** button on the project page (`update_project_path`).
    Visits stay, a duplicate entry is merged, and no file moves on disk.
  - BuffDeck helper check on Dec 17: `buffdeck` is on PATH, but
    `buffdeck-msg help` still had no `open-folder` then; it lists
    `open-folder` now (Dec 21). The handoff also needs `ctl.env` (BuffDeck
    running) and falls back to foot + freebuff when it fails.
  - Checked in private headless sway at 1240x1000 with a test root and a
    fake Bufferx registry: the demo page showed
    `Bufferx · home PC: LEGIONPC · policy: exclusive · live copy: LEGIONPC`;
    clicking **Update path** on a missing ghost project opened moved-ghost,
    merged visits into its map entry and left the folder untouched.
- Simpler UI + safety round:
  - Views renamed to plain words: All projects, Needs work, Active, Resting.
  - Home: stat tiles replaced by one compact totals line; cards show name,
    path, health ring, status line, next step, mini activity and key numbers
    (no chips, no fun line on cards). Sidebar secondary actions are quiet
    rows. Freebuff Desktop section is compact: one-line local rows with
    ghost actions (Open folder, Copy path, New chat, Add to map or green
    "In map"), cloud projects as small chips, short footer.
  - Project page: shorter action labels (New chat, Terminal, Folder, Copy
    path, GitHub), no rank badge, quiet fun line at the bottom, no cached
    stats note. New **Tile 2** button opens the palette to pick a second
    project and shows both side by side with actions for each; Single view
    or Open page returns to one page. State: `tiled`, `palette_tile`.
  - New project / Add folder panels show errors inside the panel (red text)
    instead of only in the status bar behind the backdrop. Root refocuses
    on any left mouse down, so keyboard shortcuts keep working after clicks.
    Enter and return both submit.
  - Map safety: `MapFile.archived` keeps removed entries; they return with
    visits when the folder is back. `load_from` always merges the `.bak`
    copy back in (skipping archived paths), so a short or broken main map
    cannot drop entries. `remove_project` archives instead of deleting.
  - Freebuff Desktop default folder is now `~/Work/desktop`
    (`PROJMAP_FREEBUFF_DIR` overrides). If it has no `state.json`, ProjMap
    falls back to `~/.config/freebuff-desktop` so current projects stay
    visible. Direct project folders in the visible folder are also found.
  - Freebuff CLI launcher in `~/.bashrc` starts in `~/Work`.
- 1.0 polish:
  - `?` key or the sidebar "Keyboard shortcuts" row opens a modal help panel
    (Esc or `?` closes); Ctrl shortcuts still work while it is open.
  - Freebuff Desktop local rows use two lines: name + full path + size, then
    Open folder, Copy path, New chat, Add to map. Add to map calls
    `add_existing_named` so the map uses the real Freebuff name (e.g. `2pc21`)
    instead of the folder UUID, and changes nothing on disk. Each row has
    unique element ids.
  - Project page: a repo with 0 commits shows "Make first commit"
    (`make_first_commit`: stages only existing README/AGENTS/TODO, commits
    "Initial commit"). A missing folder shows a banner, hides setup actions,
    and offers "Remove from map" (`Registry::remove_project`, map only).
  - Card meta line and language legend no longer truncate at 1040 px (donut
    118/28, legend col width 46). `last_commit` strips git reflog prefixes
    ("commit (initial): ", "commit: ", ...). Counts use singular words
    (1 file · 1 line · 1 commit).
- Freebuff Desktop section now lists **all** projects from `state.json`:
  local folders (Open folder, Copy path, New chat, optional sizes) and
  cloud projects (compact grid with a `cloud` chip). Reads `state.json.bak`
  when the main file is missing or broken, and scans `local-projects/` as a
  last resort. `freebuff_projects` replaced `freebuff_local_projects`;
  struct `FreebuffProject` has `location` (`local`/`cloud`).
- Layout fixes found with real screenshots: `card()` is `w_full` + `flex_none`
  (project page two-column cards now fill both halves), scroll column
  children use `.flex_none()` so the home header and tiles no longer shrink,
  and the Freebuff section header/rows are stacked in a column.
- Project discovery finds every visible folder in the root: marker folders
  (`.git`, `Cargo.toml`, `package.json`, `README.md`, ...), plain folders
  with files, nested project folders inside grouping folders (depth 3),
  and empty folders. Freebuff Desktop scan also reads `local-projects/`
  directly when `state.json` misses an entry.
- Map safety: atomic write (temp file + sync + rename), `.projmap.json.bak`
  backup copy, recovery from the backup when the main map is broken.
  Entries whose folder is gone stay in the map with `missing = true` (shown
  as "Folder missing") and come back when the folder returns.
- Performance: stats for all projects run in parallel (`project_stats_many`),
  git calls drop from 6 to 2 per repo (branch count read from git files,
  one `git log` gives activity, total count and first commit for repos
  under 400 commits), files count lines in 64 KB chunks, desk sizes run in
  parallel, search/sort lowercases each name once, and the project page
  uses cached git/setup data (no disk reads in the draw loop).

- Read-only "From Freebuff Desktop" section on the home screen. Reads
  `~/.config/freebuff-desktop/state.json` (only `name`, `location`, path),
  lists `location == "local"` folders that exist on disk. Hidden when the
  file is missing. Buttons: Open folder, New chat. "Show sizes" walks
  folders without opening files (entry limit 250k each).
- "+ Add existing folder" button and `Ctrl+O` panel: links a folder outside
  `~/Projects` into the map. Nothing is moved, copied or changed.
- Cards show "No git repo" when there is no `.git`, and a `no remote` chip
  when a repo has no remote. Project page has "Make a git repo" when there
  is no `.git`.
- `ensure_structure` now makes an "Initial commit" of README/AGENTS/TODO
  when it runs `git init`, even if those files already existed.
- `/` search and quick jump accept spaces and `/` (limit 48 chars), so
  names like "Rails of UI" match.
- Detailed README, static website in `docs/`, two blog posts in
  `docs/blog/` (each as `.md` and `.html`).

## Files

- `src/main.rs` (~120 KB): all GPUI UI, state, key handling, panels, cards,
  charts. Do not add a framework on top. Keep it one file until it hurts.
- `src/projects.rs`: map file (`~/Projects/.projmap.json`), disk sync,
  `create_project`, `add_existing` / `add_existing_named`, `ensure_structure`,
  `make_first_commit`, `remove_project`, `update_project_path`,
  `moved_path_for`, `git_info`, `touch` (frecency), `freebuff_lock`
  (read-only `.freebuff/project-id`), `freebuff_projects` (read-only
  state.json + `.bak` + `local-projects/` scan, local and cloud), `fbx_dir` /
  `fbx_registry_path` / `fbx_projects` / `fbx_line_for` (read-only Bufferx
  registry + live-copy records), `buffdeck_home`, `buffdeck_bin`,
  `buffdeck_helper`, `buffdeck_supports_open_folder`, `buffdeck_sessions` /
  `buffdeck_line_for` (read-only `buffdeck --fleet-json`). No strip helper
  exists anymore.
- `src/stats.rs`: file/language scan, 14-day activity, recent commits,
  largest files, TODO counts, health score, `dir_size`, frecency helpers,
  parallel helpers (`project_stats_many`, `measure_dirs_many`).
- `docs/`: website (`index.html`, `style.css`) and blog (`docs/blog/`).
- `README.md`: user guide. `TODO.md`: task list.

## Rules that must not break

1. One folder = one project = one git repo. Root is `~/Projects`
   (override with `PROJMAP_ROOT`).
2. Never move `~/Work` or `~/Deebuff` projects. Never move or strip any
   real Freebuff project unless the user asks. The only map change from the
   Freebuff list is the Add to map button the user clicks (map entry only).
3. The map file must stay account independent: `~/Projects/.projmap.json`
   only. Never read login data to build it. The Freebuff Desktop reader
   ignores `authSessions`; cloud projects are listed read-only in the desk
   section and never added to the map automatically.
4. No project tree in the sidebar. Cards and plain words only.
5. Stats are cached in `HashMap<String, ProjectStats>` and only recomputed
   on select, create, add, repair, refresh. Keep the draw loop file-free.
6. Stats scan skips `.git`, `target`, `node_modules`, `.venv`, `venv`,
   `dist`, `build`, `.cache`, `__pycache__`, `.next`, `.idea`, `.vscode`,
   `vendor`, hidden files, binaries >1.5 MB. Budget is 4000 files.
7. `dir_size` is only called from the "Show sizes" button, never in render.

## UI map (main.rs)

- Sidebar (280 px): brand, search box (first), + New project (Ctrl+N),
  quiet rows for Add folder (Ctrl+O), Quick jump (Ctrl+K), Refresh (Ctrl+R),
  Keyboard shortcuts (`?`), 4 views with counts (All projects, Needs work,
  Active, Resting), footer stats. Filter logic: `needs_hand` =
  `!all_ok || dirty`; `OnRoll` = commits in the last 7 days; `Resting` =
  neither.
- Dialogs (new project, add folder, quick jump, help panel)
  draw as centered modal panels over a dim backdrop (`modal_backdrop`,
  `modal_panel`, `modal_title`); Esc closes them. Held in `modal` and
  added last to the root element. The help panel opens with `?`.
- Status line: fixed 28 px bar at the bottom of main; shows a hint when
  empty so the page never jumps.
- Home: compact header (title, summary, totals line, 7/30-day work line,
  token-use note, avg health ring), sort pills (Name, Health, Recent, Most
  worked on; default Recent = frecency), project cards (big name, path,
  health ring, status line, next step, branch state, stale warning, live
  note, signal line, 14-day mini activity, key numbers, Details and Pin
  buttons). Pinned cards sort first with a ★ mark. The highlighted card has
  an accent border; arrows move it and `Enter` opens the detail view.
  `Ctrl+R` refreshes from disk and reloads the Freebuff Desktop list.
- "Freebuff Desktop" section below the cards: header with counts
  (`N local · M cloud · read-only`) and Show sizes, one-line local rows
  (name, short path, optional size, ghost actions Open folder, Copy path,
  New chat, Add to map or green `In map`), cloud projects as small chips,
  short footer with the source folder. Data comes from `freebuff_projects`
  in `desk`; default folder `~/Work/desktop` with legacy fallback.
- Quick jump palette (`Ctrl+K` / `Ctrl+P`): fuzzy match, sorted by
  frecency = `visits * 3 + recency bonus` (6 if <1h, 4 if <1d, 2 if <7d,
  0.5 if <30d). `Enter` opens, arrows move, `Esc` closes.
- Project page (detail view): fixed top area (back to cards link + action row with New chat,
  Terminal, Folder, Copy path, GitHub, Tile 2; name/path + health ring;
  Overview / Statistics tabs), then a scroll area. Overview: missing banner
  if needed, short statistics summary (`stat_summary`, `Full statistics →`),
  full details card, stat tiles, language donut
  (`canvas()` + `PathBuilder::fill()` + `window.paint_path`), 14-day
  activity bars, setup file checks, TODO progress, history/GitHub (with
  "Make a git repo" when no `.git` and "Make first commit" when a repo has 0
  commits), recent commits, largest files. A missing folder shows a banner,
  hides setup actions, and offers Remove from map. Actions: new Freebuff chat
  (`foot -D <path> -e freebuff`), terminal, folder, Copy path
  (`cx.write_to_clipboard`), GitHub. Statistics tab (`stats_view`): 8 stat
  tiles, visits/chats/time rows, token detail, activity card, sources card.
- Tile view: `tiled` holds a second project path. `Tile 2` opens the
  palette with `palette_tile = true` (current project excluded); picking a
  project renders two `tile_pane` cards side by side (name, path, health,
  status, next step, mini activity, key numbers, Open page, actions).
  Single view clears `tiled`; selecting a project or view also clears it.
- Create project (`Ctrl+N`): one name; makes folder, `git init`, README,
  AGENTS, TODO, first commit. Celebration banner on success. Errors show
  inside the panel (`create_error`); Add folder uses `add_error`.
- Add folder (`Ctrl+O`): type a path (`~` works), Enter adds it to
  `.projmap.json`. Nothing is moved.
- Project page meta: read-only `.freebuff/project-id` (from `ids`,
  refreshed on load/select/refresh), one BuffDeck session line from
  `buffdeck --fleet-json` when a session cwd matches the folder, and one
  Bufferx line from `fbx` (loaded on load/refresh). The strip tool was
  retired; ProjMap never changes `.freebuff/project-id`. Missing entries
  read `moved_links` (rebuilt on load/refresh from project ids) and show
  **Update path** when a folder with the same project id exists elsewhere.
- BuffDeck handoff: `buffdeck_supports_open_folder()` checks
  `buffdeck-msg help` for `open-folder` AND that `<buffdeck_home>/ctl.env`
  exists (BuffDeck running). If true, New chat shows **Chat in BuffDeck**
  and runs `buffdeck-msg open-folder <folder>`, waiting for its exit status.
  If that fails, or when BuffDeck is closed, it runs
  `foot -D <folder> -e freebuff`. Env: `BUFFDECK_HOME`,
  `PROJMAP_BUFFDECK_BIN`, `BUFFDECK_DESKTOP_HOME`.
- Search (`/`): filters cards by name; spaces allowed.
- Keys: `/`, `Ctrl+K`, `Ctrl+P`, `Ctrl+N`, `Ctrl+O`, `Ctrl+R`,
  `Enter`, `Esc`, `?`.

## Keyboard / GPUI notes

- GPUI 0.3 via `gpui_platform::application` (wayland + x11).
- Theme: dark; bg `0x101219`; accent `0x63c9c5`; cards `0x1c202b`; border
  `0x303747`; text `0xedf0f6`; dim `0x9aa4b8`.
- Fonts: `Adwaita Sans` (UI), `Adwaita Mono` (code).
- Window: 1000x700 default, min 620x480.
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
`5505cb5c-1bf3-40a9-8891-e30810e11b0f`. ProjMap reads it and shows it on
the project page. It never removes it (the old strip tool is gone).

## Ideas for later

1. **Visual check with the user.** Ask for a screenshot or report of anything
   that looks off at their window size or theme. Fix what they see.
2. **BuffDeck open-folder contract.** `buffdeck-msg open-folder <folder>`
   is in the helper now; ProjMap needs BuffDeck running (`ctl.env`) and has
   the foot + freebuff fallback. Live BuffDeck session status comes from
   `buffdeck --fleet-json`; Freebuff CLI chat status comes from the HUD
   snapshot.
3. **Size display is built.** Show sizes gives per-folder and total size,
   read-only. Any delete/cleanup helper stays out unless the user asks.
4. **Palette extras.** Quick jump and home search both match names and full
   paths now. Sorting home results by path match strength is optional.

## Verify

    cd ~/Projects/projmap
    cargo test --release
    cargo build --release

On-screen check (Wayland/Hyprland with Lua dispatch): start the app with
`setsid -f ./target/release/projmap >/tmp/projmap.log 2>&1 </dev/null`, then
move its window with
`hyprctl dispatch "hl.dsp.window.move({ workspace = \"9\", follow = false, window = \"address:<addr>\" })"`,
focus with `hyprctl dispatch 'hl.dsp.focus({ workspace = "9" })'`, and take a
window-only screenshot with `grim -g "x,y WxH" out.png`. `wtype` sends keys
(`-M ctrl -k k -m ctrl`, `-k Return`, `-k Escape`, text) to test shortcuts and
typing. NOTE: never `pkill -f` with a pattern that matches your own shell
command; use `pkill -x projmap`. The 1.0 checks used a private headless sway
(`WAYLAND_DISPLAY=wayland-2`), `grim`, `wtype`, and a small wlr virtual
pointer client to click buttons, so other apps on the real desktop were not
touched. Always use `PROJMAP_ROOT=/tmp/...` when testing buttons that change
the map or run git.

`bindles/filesys` on GitHub returned 404 on Dec 16, 2026. If the user
gives access or a link, read it and align the card design with its
"humans do not think in trees" idea.

## Dec 25 layout, polish, speed and weight pass

Branch `improve-home-clarity`. All numbers on the real map (52 projects,
291 MB Freebuff CLI chat logs), private headless sway (`/tmp/pm-sway`,
software pixman renderer), `PROJMAP_PERF=1`, temp cache dirs.

Layout (checked on screen with a temp fixture at 700x1000, 907x1006,
1200x1400, 1600x1000, 1600x520, 700x2400 and 1600x1700):

- Sidebar width 280 / 240 / 208 px by window width; main padding
  24 / 20 / 16 px. Home card grid picks 4 / 3 / 2 / 1 columns from the
  content width and cards take the full column width.
- Detail pages stack two-column cards, tile panes, stat tiles (4 / 2 / 1),
  the header health ring and the top action row when the content is narrow.
  Back link goes on its own line on stacked pages.
- Card names, next-step text, git state and last-commit lines wrap instead
  of truncating; pinned card Unpin/Open page moved to the bottom action row;
  setup and BuffDeck lines wrap; Freebuff Desktop rows stack below 760 px.
- Modals use `w_full().max_w(...)` with backdrop padding and show 4 quick
  jump rows on short windows. Sidebar scrolls on short windows. Home and
  each project page have separate scroll ids, so a new page starts at top.
- Keyboard: Tab / Shift+Tab moves the card highlight; opening a card keeps
  the highlight there so Esc returns to the same card. Hover uses a quiet
  border, the keyboard highlight keeps the accent border.

Speed before -> after (release binary):

- First card: process start to first render 284.5 ms cold / 288.0 ms warm
  -> 118.4 ms cold / 118.8 ms warm. Render call 4.61 ms -> 1.00 ms cold;
  warm render 2.69 ms -> 1.65 ms.
- Background fresh load: 3046 ms cold / 2180 ms warm -> 557 ms / 570 ms.
  Stats, token logs and live sources now run in parallel, token logs are
  streamed line by line and read in parallel per folder, and Ctrl+R loads in
  the background.
- Search view render on the real map: 1.61 ms (cached stats, 52 projects).
  Before the pass a search keystroke to redraw was 0.79-1.01 ms and there
  was no spinner; card loop no longer clones `ProjectStats` per card.
- Idle CPU: 0.00 % of one core over 5 s, before and after.

Weight before -> after:

- Release binary: 30,249,032 bytes (28.8 MiB) -> 21,979,592 bytes
  (21.0 MiB), -27 %. Release profile now uses thin LTO, `codegen-units = 1`
  and `panic = "abort"`.
- Idle RSS: 256,172 kB -> 244,064 kB (about 12 MB less). An empty root is
  220,228 kB, so most of the rest is GPUI and the software renderer.
- Dependency count: unchanged, 410 unique crate names (565 unique
  name+version rows) in the normal graph; all four direct deps are used.
- Cache file: `app-cache.json` is 96 KB.

Checks: `cargo test --release` 43 passed, `cargo clippy --release --all-targets`
clean, `cargo fmt --check` clean.

Wheel-scroll timing and focus rings were finished in the Dec 25 pass above
(virtual Wayland pointer + real `Tab` key; see that section).
