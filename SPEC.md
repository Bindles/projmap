# ProjMap mPOWER spec

This spec turns the request "see every chat, pull any chat no matter what, panel all chats up to 6 ways, token usage always in motion" into concrete behavior.

## 1. See every chat
- ProjMap reads the Freebuff HUD snapshot every 5 s.
- Every session is listed on the home view (LIVE FREEBUFF), on pinned cards, on tile panes, on project cards (live count) and on the project page (FREEBUFF SESSIONS NOW).
- Each row shows status color, status label, account, title, task preview and working time.

## 2. Pull a chat no matter what
- Clicking a row brings that session's window to the front.
- Resolution order: snapshot address if the client still exists; then a client with the same window title; then a title containing `[Project](Chat title)`; then a title containing the chat title; then a client with the same pid.
- Focus uses Hyprland 0.57 Lua dispatch `hl.dsp.focus({ window = "address:0x…" })` with fallback to `focuswindow address:`.
- If no window can be found or focus fails, ProjMap launches a new Freebuff chat in that folder (tmux attach when a tmux session is known) so the chat is never unreachable. Status bar reports the result.

## 3. Panel all chats
- A "Panel all" button tiles every live session for the scope (home: all; project page: that folder) into an even grid on the current workspace.
- Windows are brought to the current workspace first, then floated, moved and resized into equal cells.
- Maximum 6 windows at once, with grid layouts: 1x1, 2x1, 3x1, 2x2, 3x2 (for 5 or 6).
- Standalone `magic.sh <folder>` does the same using only the folder and the HUD snapshot file.

## 4. Smaller layout
- Default window 1000x700, minimum 620x480. The layout adapts from 620 px wide up (no fixed cut-off).

## 5. Token usage and per-project statistics (done)
- Pinned projects that use tokens (AI chats) stay in motion: if a pinned project has no live session, ProjMap shows a "Start a chat" action and, on click, launches one.
- Token counts come from Freebuff CLI chat logs (manicode) "Conversation summary completed" events only: real `input_tokens`, `cached_input_tokens` and `output_tokens`; summary calls only, not all chat use. No counts means "Not known".
- The same logs give chat count (chat folders with `log.jsonl`) and messages sent (`send-message` events). Freebuff Desktop stores no token totals or chat logs here.
- Each project page has Overview (short statistics summary) and Statistics (full view): visits and opens, chats and messages, tokens, commits, active days in the last 7 and 30 days, branch, uncommitted state, first and last seen. Time spent is not tracked and says "Not known". Nothing is estimated.
- Visits count opens from ProjMap only. Stats, token logs and live sessions load in parallel off the UI thread and cache to `~/.cache/projmap/app-cache.json` (`PROJMAP_CACHE_DIR`).

## 6. Freebuff Plus reader (planned)
- A richer reader for Freebuff CLI chats, like Freebuff Desktop for cloud projects, without touching the default Freebuff CLI.
- Provides projects without duplicates, usage, and more detail.
- ProjMap reads `FREEBUFF_PLUS_STATE` or `~/.local/state/freebuff-plus/status.json` when present and fresh, and falls back to the HUD snapshot.
