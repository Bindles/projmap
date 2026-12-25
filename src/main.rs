//! ProjMap - a light GPUI app for the simple project system:
//! one folder = one project = one git repo, with a local map file in the root.
//! Human first: projects are cards with plain words, not a file tree.

mod projects;
mod stats;

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;
use projects::{
    buffdeck_bin, buffdeck_helper, buffdeck_line_for, buffdeck_sessions,
    buffdeck_supports_open_folder, ensure_structure, fbx_line_for, fbx_projects, fbx_registry_path,
    freebuff_desktop_status, freebuff_live_sessions, freebuff_lock, freebuff_projects,
    freebuff_state_path, git_detail, group_hud_sessions, hud_sessions_for, make_first_commit,
    manicode_dir, moved_path_for, token_usage_many_cached, BuffdeckSession, FbxProject,
    FreebuffProject, GitDetail, HudSession, Registry, TokenCacheEntry, TokenUsage, MAX_PINNED,
};
use serde::{Deserialize, Serialize};
use stats::{
    date_text, dir_mtime, dir_size, empty_project_stats, fun_line, health_breakdown, human_bytes,
    human_count, human_tokens, is_stale, lang_color, measure_dirs_many, most_worked_score,
    now_secs, project_stats, project_stats_many, rank_color, relative_time, work_summary,
    LangSlice, ProjectStats,
};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static PROCESS_START: OnceLock<Instant> = OnceLock::new();

fn perf_enabled() -> bool {
    std::env::var("PROJMAP_PERF")
        .map(|v| v == "1")
        .unwrap_or(false)
}

fn perf_log(line: String) {
    if perf_enabled() {
        eprintln!("perf: {line}");
    }
}

const BG: u32 = 0x101219;
const SIDEBAR: u32 = 0x161922;
const CARD: u32 = 0x1c202b;
const CARD_HI: u32 = 0x232836;
const HOVER: u32 = 0x262c3a;
const BORDER: u32 = 0x303747;
const TEXT: u32 = 0xedf0f6;
const DIM: u32 = 0x9aa4b8;
const ACCENT: u32 = 0x63c9c5;
const ACCENT_HOVER: u32 = 0x86dedb;
const SELECTED: u32 = 0x1f353c;
const GREEN: u32 = 0x86d99a;
const YELLOW: u32 = 0xf0c75e;
const ORANGE: u32 = 0xe89558;
const PURPLE: u32 = 0xb9a0ef;
const PINK: u32 = 0xef7fa3;
const RED: u32 = 0xef7b86;
const UI_FONT: &str = "Adwaita Sans";
const MONO_FONT: &str = "Adwaita Mono";
const DAY: u64 = 86_400;
/// Short TTL for the saved folder scan: reuse cached stats when unchanged.
const CACHE_TTL_SECS: u64 = 30;

#[derive(Clone, Copy, PartialEq)]
enum SortMode {
    Name,
    Health,
    Recent,
    MostWorked,
}

impl SortMode {
    fn label(self) -> &'static str {
        match self {
            SortMode::Name => "Name",
            SortMode::Health => "Health",
            SortMode::Recent => "Recent",
            SortMode::MostWorked => "Most worked on",
        }
    }
    fn heading(self) -> &'static str {
        match self {
            SortMode::MostWorked => "MOST WORKED ON FIRST",
            SortMode::Name => "SORTED BY NAME",
            SortMode::Health => "SORTED BY HEALTH",
            SortMode::Recent => "SORTED BY RECENT OPENS",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ViewKind {
    All,
    NeedsHelp,
    OnRoll,
    Resting,
}

impl ViewKind {
    fn label(self) -> &'static str {
        match self {
            ViewKind::All => "All projects",
            ViewKind::NeedsHelp => "Needs work",
            ViewKind::OnRoll => "Active",
            ViewKind::Resting => "Resting",
        }
    }
    fn color(self) -> u32 {
        match self {
            ViewKind::All => ACCENT,
            ViewKind::NeedsHelp => YELLOW,
            ViewKind::OnRoll => GREEN,
            ViewKind::Resting => DIM,
        }
    }
    fn empty_line(self) -> &'static str {
        match self {
            ViewKind::All => "No projects yet. Make the first one!",
            ViewKind::NeedsHelp => "Nothing needs work. All clear!",
            ViewKind::OnRoll => "No active projects. One commit this week lights this up.",
            ViewKind::Resting => "No resting projects. Everything is moving.",
        }
    }
}

fn short_path(p: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        if p == home {
            return "~".into();
        }
        let prefix = format!("{home}/");
        if let Some(rest) = p.strip_prefix(&prefix) {
            return format!("~/{rest}");
        }
    }
    p.to_string()
}

fn needs_hand(s: &ProjectStats) -> bool {
    !s.all_ok || s.dirty
}

fn matches_view(view: ViewKind, s: &ProjectStats) -> bool {
    match view {
        ViewKind::All => true,
        ViewKind::NeedsHelp => needs_hand(s),
        ViewKind::OnRoll => s.recent_commits > 0,
        ViewKind::Resting => !needs_hand(s) && s.recent_commits == 0,
    }
}

/// zoxide-like frecency score: visits plus how recent the last open was.
fn frecent_score(p: &projects::Project, now: u64) -> f64 {
    let age = now.saturating_sub(p.last_opened_unix);
    let recency = if p.last_opened_unix == 0 {
        0.0
    } else if age < 3600 {
        6.0
    } else if age < DAY {
        4.0
    } else if age < 7 * DAY {
        2.0
    } else if age < 30 * DAY {
        0.5
    } else {
        0.0
    };
    p.visits as f64 * 3.0 + recency
}

fn fuzzy_match_chars(q: &[char], text_lower: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let mut qi = 0;
    for c in text_lower.chars() {
        if qi < q.len() && c == q[qi] {
            qi += 1;
        }
    }
    qi == q.len()
}

/// Home card search: fuzzy match on the name or the full path.
fn card_matches_search(q: &[char], name_lower: &str, path_lower: &str) -> bool {
    q.is_empty() || fuzzy_match_chars(q, name_lower) || fuzzy_match_chars(q, path_lower)
}

/// Plain words for how far the local branch is from its upstream.
fn ahead_behind_text(has_upstream: bool, ahead: u64, behind: u64) -> String {
    if !has_upstream {
        return "No upstream branch set".into();
    }
    if ahead == 0 && behind == 0 {
        return "Up to date with upstream".into();
    }
    let mut parts: Vec<String> = Vec::new();
    if ahead > 0 {
        parts.push(format!(
            "{} commit{} ahead",
            ahead,
            if ahead == 1 { "" } else { "s" }
        ));
    }
    if behind > 0 {
        parts.push(format!(
            "{} commit{} behind",
            behind,
            if behind == 1 { "" } else { "s" }
        ));
    }
    parts.join(" · ")
}

/// Short git state line for a home card: branch, ahead/behind, changes.
fn card_git_state(s: &ProjectStats) -> String {
    if !s.is_repo {
        return "No git repo yet".into();
    }
    if s.commits == 0 {
        return "No commits yet".into();
    }
    let mut bits: Vec<String> = Vec::new();
    bits.push(if s.branch.is_empty() {
        "detached".into()
    } else {
        s.branch.clone()
    });
    if s.has_upstream {
        if s.ahead > 0 {
            bits.push(format!("{} ahead", s.ahead));
        }
        if s.behind > 0 {
            bits.push(format!("{} behind", s.behind));
        }
    }
    if s.dirty {
        bits.push("uncommitted changes".into());
    }
    bits.join(" · ")
}

/// One plain-words row in the project detail card.
fn detail_row(label_text: &'static str, value: String, color: u32) -> Div {
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap_3()
        .w_full()
        .child(
            div()
                .w(px(140.))
                .flex_none()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(rgb(DIM))
                .child(label_text),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(color))
                .flex_1()
                .min_w_0()
                .child(value),
        )
}

/// Plain words for a project: (headline, color, next step).
fn status_info(s: &ProjectStats) -> (String, u32, String) {
    if !s.is_repo {
        return (
            "No git repo".into(),
            RED,
            "Fix structure to start one.".into(),
        );
    }
    if !s.all_ok {
        return (
            "Needs setup".into(),
            RED,
            "Fix structure to fill the gaps.".into(),
        );
    }
    if s.dirty {
        return (
            "Uncommitted changes".into(),
            YELLOW,
            "Commit your changes to save progress.".into(),
        );
    }
    if s.commits == 0 {
        return ("Just born".into(), ACCENT, "Make your first commit.".into());
    }
    if s.recent_commits > 0 {
        return (
            "Active this week".into(),
            GREEN,
            if s.has_github {
                "Nothing needs you. Keep shipping!".into()
            } else {
                "Connect GitHub when you are ready.".into()
            },
        );
    }
    (
        "Resting".into(),
        DIM,
        "No commits for 14 days. Say hello!".into(),
    )
}

fn label(text: &'static str) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(DIM))
        .child(text)
}

/// Count with a plural word: 1 file, 3 files.
fn plural(n: u64, word: &str) -> String {
    format!(
        "{} {}{}",
        human_count(n),
        word,
        if n == 1 { "" } else { "s" }
    )
}

/// Ring parts for a health score (0..=100).
fn health_parts(health: u32) -> Vec<(u32, f32)> {
    let color = rank_color(health);
    vec![
        (color, health as f32 / 100.0),
        (BORDER, 1.0 - health as f32 / 100.0),
    ]
}

/// Dot and bold headline used on every project card and tile.
fn status_line(text: String, color: u32) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .min_w_0()
        .child(div().size(px(7.)).rounded_full().flex_none().bg(rgb(color)))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .flex_1()
                .min_w_0()
                .child(text),
        )
}

/// Plain status for a project, with the missing-folder case in one place.
fn project_status(missing: bool, s: &ProjectStats) -> (String, u32, String) {
    if missing {
        (
            "Folder missing".to_string(),
            RED,
            "The folder is not on disk right now. The map keeps it safe.".to_string(),
        )
    } else {
        status_info(s)
    }
}

/// One label + value cell in a compact card statistics strip.
fn stat_cell(label_text: &'static str, value: String, color: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .flex_1()
        .min_w(px(88.))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(DIM))
                .child(label_text),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(rgb(color))
                .child(value),
        )
}

/// One small mono line for card notes.
fn mono_line(text: String, color: u32) -> Div {
    div()
        .font_family(MONO_FONT)
        .text_xs()
        .text_color(rgb(color))
        .w_full()
        .min_w_0()
        .child(text)
}

/// Token line for cards and headers. Summary calls only, never invented.
fn token_summary(t: &TokenUsage) -> String {
    format!(
        "{} tokens (input + output) · {} summary call{} in {} chat{} · summary calls only",
        human_tokens(t.total()),
        t.calls,
        if t.calls == 1 { "" } else { "s" },
        t.chats,
        if t.chats == 1 { "" } else { "s" }
    )
}

/// "3 chats · 7 messages sent" from Freebuff CLI logs.
fn chat_summary(t: &TokenUsage) -> String {
    format!(
        "{} · {} sent",
        plural(t.chats, "chat"),
        plural(t.messages, "message")
    )
}

/// Focus ring shared by every keyboard-focusable button and row.
fn focus_ring(s: StyleRefinement) -> StyleRefinement {
    s.border_1().border_color(rgb(ACCENT_HOVER))
}

fn label_dot(color: u32, text: &'static str) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
        .child(label(text))
}

fn hud_status_color(h: &HudSession) -> u32 {
    if let Some(c) = projects::parse_hex_color(&h.status_color) {
        return c;
    }
    match h.status.as_str() {
        "working" => YELLOW,
        "done" => GREEN,
        "needs-you" | "login" => PINK,
        _ => DIM,
    }
}

fn hud_status_label(h: &HudSession) -> String {
    if !h.status_label.trim().is_empty() {
        h.status_label.trim().to_string()
    } else if !h.status.trim().is_empty() {
        h.status.replace('-', " ")
    } else {
        "open".to_string()
    }
}

fn hud_title(h: &HudSession) -> String {
    if !h.title.trim().is_empty() {
        h.title.trim().to_string()
    } else if !h.project.trim().is_empty() {
        h.project.trim().to_string()
    } else {
        short_path(&h.cwd)
    }
}

fn hud_duration(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

fn hud_working_time(h: &HudSession) -> Option<String> {
    if h.status != "working" || h.working_since == 0 {
        return None;
    }
    let now_ms = now_secs().saturating_mul(1000);
    if now_ms <= h.working_since {
        return None;
    }
    Some(format!(
        "for {}",
        hud_duration((now_ms - h.working_since) / 1000)
    ))
}

/// One clickable live Freebuff session row. Clicking brings that session's
/// terminal window to the front. `key` must be unique for each row id.
fn live_session_row(
    id_base: &'static str,
    key: usize,
    h: HudSession,
    show_project: bool,
    compact: bool,
    count: usize,
    cx: &mut Context<ProjMapApp>,
) -> Stateful<Div> {
    let color = hud_status_color(&h);
    let status = hud_status_label(&h);
    let mut title = hud_title(&h);
    if count > 1 {
        title = format!("{title} (x{count})");
    }
    let acct = if h.account.is_empty() {
        String::new()
    } else {
        format!(" {}", h.account)
    };
    let prefix = if show_project && !h.project.is_empty() {
        format!("[{}] ", h.project)
    } else {
        String::new()
    };
    let task = h.task.clone();
    let mut meta_bits: Vec<String> = vec![format!("{status}{acct}")];
    if let Some(t) = hud_working_time(&h) {
        meta_bits.push(t);
    }
    let meta = meta_bits.join(" · ");
    let click_session = h.clone();
    let row = div()
        .id((id_base, key))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .min_w_0()
        .px_2()
        .py(px(if compact { 3. } else { 6. }))
        .rounded_md()
        .bg(rgb(BG))
        .border_1()
        .border_color(rgb(BORDER))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)).border_color(rgb(color)))
        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
            this.focus_hud(click_session.clone(), cx)
        }))
        .child(div().size(px(7.)).rounded_full().flex_none().bg(rgb(color)));
    if compact {
        row.child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(rgb(color))
                .flex_none()
                .child(status),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT))
                .flex_1()
                .min_w_0()
                .truncate()
                .child(format!("{prefix}{title}")),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(ACCENT))
                .flex_none()
                .child("Bring to front"),
        )
    } else {
        row.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(format!("{prefix}{title}")),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(color))
                                .flex_none()
                                .child(meta),
                        ),
                )
                .when(!task.is_empty(), |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .child(task),
                    )
                }),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(ACCENT))
                .flex_none()
                .child("Bring to front"),
        )
    }
}

fn action_primary(id: impl Into<ElementId>, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(focus_ring)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(ACCENT))
        .text_color(rgb(BG))
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|s| s.bg(rgb(ACCENT_HOVER)))
        .active(|s| s.opacity(0.82))
        .child(text)
}

fn action_plain(id: impl Into<ElementId>, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(focus_ring)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(CARD_HI))
        .border_1()
        .border_color(rgb(BORDER))
        .text_color(rgb(TEXT))
        .text_sm()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)).border_color(rgb(0x3a5261)))
        .active(|s| s.opacity(0.82))
        .child(text)
}

fn action_disabled(id: impl Into<ElementId>, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(BORDER))
        .text_color(rgb(DIM))
        .text_sm()
        .opacity(0.4)
        .child(text)
}

/// Quiet sidebar row with a shortcut hint on the right.
fn side_row(id: &'static str, text: &'static str, hint: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(focus_ring)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)))
        .child(div().text_sm().text_color(rgb(TEXT)).child(text))
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(rgb(DIM))
                .child(hint),
        )
}

/// Small quiet text button for rows with many actions.
fn action_ghost(id: impl Into<ElementId>, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(focus_ring)
        .px_2()
        .py_1()
        .rounded_md()
        .text_xs()
        .text_color(rgb(DIM))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)).text_color(rgb(ACCENT)))
        .active(|s| s.opacity(0.82))
        .child(text)
}

/// Like `action_ghost`, with the accent color to mark the main action.
fn action_ghost_accent(id: impl Into<ElementId>, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(focus_ring)
        .px_2()
        .py_1()
        .rounded_md()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(ACCENT))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)))
        .active(|s| s.opacity(0.82))
        .child(text)
}

fn side_button(
    id: &'static str,
    text: &'static str,
    hint: &'static str,
    primary: bool,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(focus_ring)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        .py_2()
        .rounded_md()
        .text_sm()
        .cursor_pointer();
    let base = if primary {
        base.bg(rgb(ACCENT))
            .text_color(rgb(BG))
            .font_weight(FontWeight::BOLD)
            .hover(|s| s.bg(rgb(ACCENT_HOVER)))
            .active(|s| s.opacity(0.82))
    } else {
        base.bg(rgb(BG))
            .border_1()
            .border_color(rgb(BORDER))
            .text_color(rgb(TEXT))
            .hover(|s| s.border_color(rgb(ACCENT)).bg(rgb(HOVER)))
            .active(|s| s.opacity(0.82))
    };
    base.child(text).child(
        div()
            .font_family(MONO_FONT)
            .text_xs()
            .text_color(if primary {
                rgb(BG).alpha(0.7)
            } else {
                rgb(DIM)
            })
            .child(hint),
    )
}

/// Tab button for the project page (Overview / Statistics).
fn tab_button(
    id: &'static str,
    text: &'static str,
    active: bool,
    cx: &mut Context<ProjMapApp>,
    on_click: impl Fn(&mut ProjMapApp, &mut Context<ProjMapApp>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus_visible(focus_ring)
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(rgb(if active { ACCENT } else { BORDER }))
        .bg(rgb(if active { SELECTED } else { SIDEBAR }))
        .text_xs()
        .font_weight(if active {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if active { ACCENT } else { DIM }))
        .cursor_pointer()
        .hover(|s| s.text_color(rgb(TEXT)).bg(rgb(HOVER)))
        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| on_click(this, cx)))
        .child(text)
}

/// Full-screen dim layer behind a dialog.
fn modal_backdrop() -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .bg(rgb(0x05060a).alpha(0.72))
        .occlude()
}

/// Centered dialog card. It is never wider than the window.
fn modal_panel(width: f32, border: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .w_full()
        .max_w(px(width))
        .p_5()
        .rounded_lg()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(border))
        .shadow_2xl()
}

fn modal_title(title: &'static str, hint: &'static str) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT))
                .child(title),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(rgb(DIM))
                .flex_none()
                .child(hint),
        )
}

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .gap_3()
        .p_4()
        .rounded_lg()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(BORDER))
}

fn stat_tile(
    id: &'static str,
    width: f32,
    value: String,
    sub: String,
    label_text: &'static str,
    color: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap_1()
        .w(px(width))
        .flex_none()
        .min_w_0()
        .min_h(px(104.))
        .p_3()
        .rounded_lg()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(BORDER))
        .hover(|s| s.border_color(rgb(color)).bg(rgb(CARD_HI)))
        .child(div().w(px(20.)).h(px(3.)).rounded_full().bg(rgb(color)))
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT))
                .truncate()
                .child(value),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(DIM))
                .w_full()
                .min_w_0()
                .child(sub),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(label_text),
        )
}

fn pill(text: String, ok: bool) -> Div {
    div()
        .px_2()
        .py_1()
        .rounded_full()
        .bg(rgb(if ok { 0x1b2f26 } else { 0x33212a }))
        .border_1()
        .border_color(rgb(if ok { 0x2f5a3f } else { 0x6b3340 }))
        .text_xs()
        .font_family(MONO_FONT)
        .text_color(rgb(if ok { GREEN } else { RED }))
        .child(text)
}

/// Donut chart drawn with canvas paths. Each part is (color, fraction of full circle).
fn donut(size_px: f32, thickness: f32, parts: Vec<(u32, f32)>) -> impl IntoElement {
    canvas(
        move |_bounds, _window, _cx| {},
        move |bounds, _, window, _cx| {
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            let cx = bounds.origin.x.as_f32() + w / 2.0;
            let cy = bounds.origin.y.as_f32() + h / 2.0;
            let r_outer = w.min(h) / 2.0 - 2.0;
            let r_inner = (r_outer - thickness).max(0.0);
            if r_outer <= 0.0 {
                return;
            }
            let mut start = -std::f32::consts::FRAC_PI_2;
            for (color, frac) in parts {
                let frac = frac.clamp(0.0, 1.0);
                if frac <= 0.0001 {
                    continue;
                }
                let end = start + frac * std::f32::consts::TAU;
                let segs = ((frac * 120.0).ceil() as usize).max(2);
                let mut b = PathBuilder::fill();
                for i in 0..=segs {
                    let a = start + (end - start) * (i as f32 / segs as f32);
                    let p = point(px(cx + a.cos() * r_outer), px(cy + a.sin() * r_outer));
                    if i == 0 {
                        b.move_to(p);
                    } else {
                        b.line_to(p);
                    }
                }
                for i in (0..=segs).rev() {
                    let a = start + (end - start) * (i as f32 / segs as f32);
                    b.line_to(point(
                        px(cx + a.cos() * r_inner),
                        px(cy + a.sin() * r_inner),
                    ));
                }
                b.close();
                if let Ok(path) = b.build() {
                    window.paint_path(path, rgb(color));
                }
                start = end;
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

fn language_card(langs: &[LangSlice], caption: String) -> Div {
    let total: u64 = langs.iter().map(|l| l.lines).sum();
    let parts: Vec<(u32, f32)> = if total == 0 {
        vec![(BORDER, 1.0)]
    } else {
        langs
            .iter()
            .map(|l| (lang_color(&l.name), l.lines as f32 / total as f32))
            .collect()
    };
    let mut legend = div().flex().flex_col().flex_1().min_w_0().gap_2();
    if langs.is_empty() {
        legend = legend.child(
            div()
                .text_sm()
                .text_color(rgb(DIM))
                .child("No code yet. Start writing!"),
        );
    }
    for l in langs {
        let pct = if total > 0 {
            (l.lines as f64 / total as f64 * 100.0).round() as u32
        } else {
            0
        };
        legend = legend.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .size(px(9.))
                        .rounded_sm()
                        .flex_none()
                        .bg(rgb(lang_color(&l.name))),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(l.name.clone()),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child(format!("{}%", pct)),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(rgb(DIM))
                        .w(px(46.))
                        .child(human_count(l.lines)),
                ),
        );
    }
    card()
        .child(label_dot(ACCENT, "LANGUAGE MIX"))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_4()
                .child(donut(118.0, 28.0, parts))
                .child(legend),
        )
        .child(div().text_xs().text_color(rgb(DIM)).child(caption))
}

fn activity_card(s: &ProjectStats) -> Div {
    let max_day = s.activity.iter().map(|d| d.count).max().unwrap_or(0).max(1);
    let mut bars = div()
        .flex()
        .flex_row()
        .items_end()
        .gap_1()
        .h(px(110.))
        .w_full();
    let last_idx = s.activity.len().saturating_sub(1);
    for (i, day) in s.activity.iter().enumerate() {
        let h = if day.count == 0 {
            4.0
        } else {
            10.0 + 78.0 * (day.count as f32 / max_day as f32)
        };
        let bar_color = if day.count == 0 {
            BORDER
        } else if i == last_idx {
            GREEN
        } else {
            ACCENT
        };
        bars = bars.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .justify_end()
                .gap_1()
                .child(div().w_full().h(px(h)).rounded_sm().bg(rgb(bar_color)))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(if day.count > 0 { TEXT } else { DIM }))
                        .child(day.label.clone()),
                ),
        );
    }
    card()
        .child(label_dot(GREEN, "ACTIVITY · LAST 14 DAYS"))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(ACCENT))
                        .child(plural(s.recent_commits, "commit")),
                )
                .child(div().text_xs().text_color(rgb(DIM)).child(format!(
                    "{} total · {} branch{}",
                    s.commits,
                    s.branches,
                    if s.branches == 1 { "" } else { "es" }
                ))),
        )
        .child(bars)
        .child(div().text_xs().text_color(rgb(DIM)).child(format!(
            "Best streak: {} day{} · {}",
            s.best_streak(),
            if s.best_streak() == 1 { "" } else { "s" },
            if s.recent_commits > 0 {
                "Keep the green bars coming!"
            } else {
                "No commits in 2 weeks. Time to code?"
            }
        )))
}

/// Small activity bars for cards.
fn mini_activity(s: &ProjectStats, height: f32) -> Div {
    let max = s.activity.iter().map(|d| d.count).max().unwrap_or(0).max(1);
    let last_idx = s.activity.len().saturating_sub(1);
    let mut row = div()
        .flex()
        .flex_row()
        .items_end()
        .gap(px(2.))
        .h(px(height))
        .w_full();
    if s.activity.is_empty() {
        return row;
    }
    for (i, day) in s.activity.iter().enumerate() {
        let h = if day.count == 0 {
            3.0
        } else {
            5.0 + (height - 5.0) * (day.count as f32 / max as f32)
        };
        let color = if day.count == 0 {
            BORDER
        } else if i == last_idx {
            GREEN
        } else {
            ACCENT
        };
        row = row.child(div().flex_1().h(px(h)).rounded_sm().bg(rgb(color)));
    }
    row
}

fn progress_track(frac: f32, color: u32) -> Div {
    let f = frac.clamp(0.0, 1.0);
    let w = if f > 0.0 { f.max(0.04) } else { 0.0 };
    div()
        .w_full()
        .h(px(8.))
        .rounded_full()
        .bg(rgb(BORDER))
        .child(div().h_full().rounded_full().bg(rgb(color)).w(relative(w)))
}

/// Compact project pane for the side-by-side tile view.
fn tile_pane(
    slot: usize,
    p: projects::Project,
    s: &ProjectStats,
    hud: Vec<HudSession>,
    cx: &mut Context<ProjMapApp>,
) -> Div {
    let (headline, scolor, next_step) = project_status(p.missing, s);
    let hc = rank_color(s.health);
    let ring = health_parts(s.health);
    let name = p.name.clone();
    let path_str = p.path.clone();
    let state_line = if p.missing {
        "missing".to_string()
    } else if !s.is_repo {
        "no git".to_string()
    } else if s.dirty {
        "changes".to_string()
    } else if s.branch.is_empty() {
        "detached".to_string()
    } else {
        s.branch.clone()
    };
    let meta = format!(
        "{} · {} · {} · {}",
        plural(s.files, "file"),
        plural(s.lines, "line"),
        plural(s.commits, "commit"),
        state_line
    );
    let p_full = path_str.clone();
    let pin_path = path_str.clone();
    let pinned = p.pinned;
    let open_page = action_ghost(("tile-full", slot), "Open page").on_click(cx.listener(
        move |this, _: &ClickEvent, _w, cx| this.set_selection(Some(p_full.clone()), cx),
    ));
    let mut actions = div().flex().flex_row().items_center().flex_wrap().gap_2();
    if !p.missing {
        let p_chat = path_str.clone();
        let p_term = path_str.clone();
        let p_open = path_str.clone();
        let gh_url = s.github.clone();
        actions = actions
            .child(
                action_primary(("tile-chat", slot), "New chat").on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| this.launch_chat(p_chat.clone(), cx),
                )),
            )
            .child(
                action_plain(("tile-term", slot), "Terminal").on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| this.launch_terminal(p_term.clone(), cx),
                )),
            )
            .child(action_plain(("tile-folder", slot), "Folder").on_click(
                cx.listener(move |this, _: &ClickEvent, _w, cx| this.open_link(p_open.clone(), cx)),
            ))
            .child(
                action_plain(("tile-pin", slot), if pinned { "★ Unpin" } else { "☆ Pin" })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.toggle_pin(pin_path.clone(), cx)
                    })),
            );
        if gh_url.is_empty() {
            actions = actions.child(action_disabled(("tile-gh", slot), "GitHub"));
        } else {
            actions = actions.child(action_plain(("tile-gh", slot), "GitHub").on_click(
                cx.listener(move |this, _: &ClickEvent, _w, cx| this.open_link(gh_url.clone(), cx)),
            ));
        }
    }
    let mut live_rows = div().flex().flex_col().gap_1().w_full();
    for (i, h) in hud.iter().take(2).enumerate() {
        live_rows = live_rows.child(live_session_row(
            "tile-live",
            slot * 16 + i,
            h.clone(),
            false,
            true,
            1,
            cx,
        ));
    }
    if hud.len() > 2 {
        live_rows = live_rows.child(
            div()
                .text_xs()
                .text_color(rgb(DIM))
                .child(format!("+{} more live Freebuff", hud.len() - 2)),
        );
    }
    card()
        .flex_none()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT))
                                .truncate()
                                .child(name),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(DIM))
                                .truncate()
                                .child(short_path(&path_str)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_none()
                        .child(donut(40.0, 6.0, ring))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(hc))
                                .child(format!("{}%", s.health)),
                        ),
                ),
        )
        .child(status_line(headline, scolor))
        .child(div().text_xs().text_color(rgb(DIM)).child(next_step))
        .when(!hud.is_empty(), |this| this.child(live_rows))
        .child(mini_activity(s, 26.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(rgb(DIM))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(meta),
                )
                .child(open_page),
        )
        .child(actions)
}

/// Detailed card for one pinned app: status, development state, recent
/// activity, live Freebuff chats and health — per project.
fn pinned_card(
    idx: usize,
    p: &projects::Project,
    s: &ProjectStats,
    hud: Vec<HudSession>,
    deck_line: Option<String>,
    token_use: Option<&TokenUsage>,
    cx: &mut Context<ProjMapApp>,
) -> Div {
    let name = p.name.clone();
    let path_str = p.path.clone();
    let (headline, scolor, _next_step) = project_status(p.missing, s);
    let hc = rank_color(s.health);
    let ring = health_parts(s.health);
    let working = hud.iter().filter(|h| h.status == "working").count();
    let (dev_label, dev_color) = if p.missing {
        ("Folder missing", RED)
    } else if working > 0 {
        ("Being developed now", GREEN)
    } else if s.recent_commits > 0 {
        ("Being developed", GREEN)
    } else if !s.is_repo {
        ("Not tracked yet", YELLOW)
    } else if s.commits == 0 {
        ("Just started", ACCENT)
    } else {
        ("Resting", DIM)
    };
    let last_ts = s.recent_log.first().map(|c| c.ts).unwrap_or(0);
    let last_commit = if last_ts > 0 {
        format!("last commit {}", relative_time(last_ts))
    } else {
        "no commits yet".to_string()
    };
    let dev_detail = if p.missing {
        "Bring the folder back, then press Ctrl+R.".to_string()
    } else if working > 0 {
        format!(
            "Freebuff is working in this folder now · {} · {} in last 14 days",
            last_commit,
            plural(s.recent_commits, "commit")
        )
    } else if s.recent_commits > 0 {
        format!(
            "{} · {} in last 14 days · commits are moving",
            last_commit,
            plural(s.recent_commits, "commit")
        )
    } else if !s.is_repo {
        "No git repo yet, so development is not tracked in commits.".to_string()
    } else if s.commits == 0 {
        "No commits yet. Make the first commit to start development.".to_string()
    } else {
        format!(
            "{} · no commits in last 14 days. Give it a commit to keep development moving.",
            last_commit
        )
    };
    let tasks = s.todo_done + s.todo_open;
    let mut meta_parts: Vec<String> = Vec::new();
    if !s.branch.is_empty() {
        meta_parts.push(format!("branch {}", s.branch));
    }
    meta_parts.push(plural(s.files, "file"));
    meta_parts.push(plural(s.lines, "line"));
    meta_parts.push(plural(s.commits, "commit"));
    meta_parts.push(format!(
        "{} language{}",
        s.languages.len(),
        if s.languages.len() == 1 { "" } else { "s" }
    ));
    if tasks > 0 {
        meta_parts.push(format!("TODO {}/{}", s.todo_done, tasks));
    }
    if s.dirty {
        meta_parts.push("uncommitted changes".into());
    }
    let mark = |b: bool| if b { "✓" } else { "✕" };
    let setup_line = format!(
        "Setup: README {} · AGENTS {} · TODO {} · git {} · {}",
        mark(s.setup.readme),
        mark(s.setup.agents),
        mark(s.setup.todo),
        mark(s.setup.git),
        if s.has_github {
            "GitHub linked"
        } else {
            "no GitHub remote"
        }
    );
    let live_block = if hud.is_empty() {
        let pp = path_str.clone();
        div().child(action_plain("pin-start-chat", "Start a chat").on_click(
            cx.listener(move |this, _: &ClickEvent, _w, cx| this.launch_chat(pp.clone(), cx)),
        ))
    } else {
        let mut rows = div().flex().flex_col().gap_1().w_full();
        for (i, h) in hud.iter().take(2).enumerate() {
            rows = rows.child(live_session_row(
                "pin-live",
                idx * 16 + i,
                h.clone(),
                false,
                true,
                1,
                cx,
            ));
        }
        if hud.len() > 2 {
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(rgb(DIM))
                    .child(format!("+{} more on the project page", hud.len() - 2)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(label_dot(ACCENT, "LIVE FREEBUFF"))
            .child(rows)
    };
    let pin_path = path_str.clone();
    let open_path = path_str.clone();
    let chat_path = path_str.clone();
    let term_path = path_str.clone();
    card()
        .flex_none()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(donut(40.0, 6.0, ring))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(TEXT))
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(SELECTED))
                                        .font_family(MONO_FONT)
                                        .text_xs()
                                        .text_color(rgb(YELLOW))
                                        .flex_none()
                                        .child("PINNED"),
                                ),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(DIM))
                                .truncate()
                                .child(short_path(&path_str)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_none()
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(hc))
                                .child(format!("{}%", s.health)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_wrap()
                .child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .flex_none()
                        .bg(rgb(scolor)),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(scolor))
                        .child(headline),
                )
                .child(div().text_xs().text_color(rgb(DIM)).child("·"))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(dev_color))
                        .child(format!("Development: {dev_label}")),
                ),
        )
        .child(div().text_xs().text_color(rgb(TEXT)).child(dev_detail))
        .child(mini_activity(s, 20.))
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(rgb(DIM))
                .w_full()
                .min_w_0()
                .child(meta_parts.join(" · ")),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(rgb(DIM))
                .w_full()
                .min_w_0()
                .child(setup_line),
        )
        .when(!hud.is_empty(), |this| this.child(live_block))
        .when(deck_line.is_some(), |this| {
            this.child(
                div()
                    .font_family(MONO_FONT)
                    .text_xs()
                    .text_color(rgb(PURPLE))
                    .w_full()
                    .min_w_0()
                    .child(deck_line.unwrap_or_default()),
            )
        })
        .when(token_use.is_some_and(|t| t.has_tokens()), |this| {
            let text = token_use
                .filter(|t| t.has_tokens())
                .map(|t| format!("Tokens: {}", token_summary(t)))
                .unwrap_or_default();
            this.child(mono_line(text, ACCENT))
        })
        .when(token_use.is_some_and(|t| t.chats > 0), |this| {
            let text = token_use
                .filter(|t| t.chats > 0)
                .map(|t| format!("Freebuff CLI logs: {}", chat_summary(t)))
                .unwrap_or_default();
            this.child(mono_line(text, DIM))
        })
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_wrap()
                .child(
                    action_plain(("pin-row-chat", idx), "New chat").on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| this.launch_chat(chat_path.clone(), cx),
                    )),
                )
                .child(
                    action_plain(("pin-row-term", idx), "Terminal").on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| {
                            this.launch_terminal(term_path.clone(), cx)
                        },
                    )),
                )
                .child(
                    action_plain(("pin-row-open", idx), "Open page").on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| {
                            this.set_selection(Some(open_path.clone()), cx)
                        },
                    )),
                )
                .child(
                    action_plain(("pin-row-unpin", idx), "★ Unpin").on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| this.toggle_pin(pin_path.clone(), cx),
                    )),
                ),
        )
}

struct ProjMapApp {
    registry: Registry,
    selected: Option<String>,
    view: ViewKind,
    stats: HashMap<String, ProjectStats>,
    creating: bool,
    new_name: String,
    searching: bool,
    query: String,
    sort: SortMode,
    palette: bool,
    palette_query: String,
    palette_idx: usize,
    help: bool,
    adding: bool,
    add_path: String,
    desk: Vec<FreebuffProject>,
    desk_sizes: HashMap<String, u64>,
    /// True when BuffDeck is running and its helper offers `open-folder`.
    buffdeck_open: bool,
    /// BuffDeck account rows from `buffdeck --fleet-json` (read-only).
    deck_sessions: Vec<BuffdeckSession>,
    /// Live Freebuff CLI sessions from the Freebuff HUD snapshot (read-only).
    hud: Vec<HudSession>,
    /// Read-only `.freebuff/project-id` per project folder.
    ids: HashMap<String, String>,
    /// Read-only Bufferx project rows (registry.json + live-copy records).
    fbx: Vec<FbxProject>,
    /// Missing map path -> folder that now has the same project id.
    moved_links: HashMap<String, String>,
    /// Read-only token totals from Freebuff CLI chat log summary calls.
    tokens: HashMap<String, TokenUsage>,
    /// Chat-log fingerprints for the token cache (unchanged logs are skipped).
    token_cache: HashMap<String, TokenCacheEntry>,
    /// Folder mtime per project path, saved with the short-TTL scan cache.
    stats_mtime: HashMap<String, u64>,
    /// Lowercase name and path per registry project (same order).
    lower: Vec<(String, String)>,
    /// Sorted registry indices for the current sort mode and data revision.
    order: Vec<usize>,
    order_mode: Option<SortMode>,
    order_rev: u64,
    /// Sorted registry indices by frecency for quick jump.
    frecency_order: Vec<usize>,
    frecency_rev: u64,
    /// Bumped when data that affects list order or search changes.
    data_rev: u64,
    /// True while `buffdeck --fleet-json` runs in the background.
    deck_fetching: bool,
    celebrate: Option<String>,
    create_error: Option<String>,
    add_error: Option<String>,
    /// Second project shown beside the selected one (tile view).
    tiled: Option<String>,
    /// Highlighted card in the card view (keyboard selection).
    card_idx: usize,
    /// Cached git detail for the open project (only read when opened).
    detail_git: Option<(String, GitDetail)>,
    /// Cached full folder size for the open project: (path, bytes, complete).
    detail_disk: Option<(String, u64, bool)>,
    /// True when the quick-jump palette is picking the second tile project.
    palette_tile: bool,
    /// Project page tab: false = overview, true = statistics.
    stats_tab: bool,
    focus_handle: FocusHandle,
    status: String,
    status_bad: bool,
    /// Path text for the Freebuff Desktop index, computed once per refresh.
    desk_dir_short: String,
    started: Instant,
    first_render_done: bool,
    key_at: Option<Instant>,
    scroll_at: Option<Instant>,
}

/// Saved stats and token totals so the next start can paint cards at once.
/// The fresh numbers are always checked in the background after start.
#[derive(Serialize, Deserialize, Default)]
struct AppCache {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    saved_unix: u64,
    #[serde(default)]
    stats: HashMap<String, ProjectStats>,
    #[serde(default)]
    stats_mtime: HashMap<String, u64>,
    #[serde(default)]
    tokens: HashMap<String, TokenUsage>,
    #[serde(default)]
    token_cache: HashMap<String, TokenCacheEntry>,
}

#[derive(Serialize)]
struct AppCacheRef<'a> {
    version: u32,
    saved_unix: u64,
    stats: &'a HashMap<String, ProjectStats>,
    stats_mtime: &'a HashMap<String, u64>,
    tokens: &'a HashMap<String, TokenUsage>,
    token_cache: &'a HashMap<String, TokenCacheEntry>,
}

fn cache_file() -> std::path::PathBuf {
    let base = std::env::var("PROJMAP_CACHE_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var("XDG_CACHE_HOME")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(|s| std::path::PathBuf::from(s).join("projmap"))
        })
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                .join(".cache")
                .join("projmap")
        });
    base.join("app-cache.json")
}

fn load_cache() -> Option<AppCache> {
    let text = std::fs::read_to_string(cache_file()).ok()?;
    let cache: AppCache = serde_json::from_str(&text).ok()?;
    if cache.version != 1 {
        return None;
    }
    Some(cache)
}

fn save_cache(
    stats: &HashMap<String, ProjectStats>,
    tokens: &HashMap<String, TokenUsage>,
    stats_mtime: &HashMap<String, u64>,
    token_cache: &HashMap<String, TokenCacheEntry>,
) {
    let path = cache_file();
    if let Some(dir) = path.parent() {
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
    }
    let cache = AppCacheRef {
        version: 1,
        saved_unix: now_secs(),
        stats,
        stats_mtime,
        tokens,
        token_cache,
    };
    if let Ok(text) = serde_json::to_string(&cache) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Fast, read-only live sources (no subprocesses).
struct LiveData {
    desk: Vec<FreebuffProject>,
    buffdeck_open: bool,
    hud: Vec<HudSession>,
    fbx: Vec<FbxProject>,
}

/// Scan project folders in parallel and read the fast live sources. Cached
/// stats are reused when the cache is younger than the short TTL and the
/// project folder has the same mtime; `force` skips the reuse.
fn load_stats_live(
    paths: Vec<String>,
    prev_stats: HashMap<String, ProjectStats>,
    prev_mtimes: HashMap<String, u64>,
    saved_unix: u64,
    force: bool,
    desk_dir: std::path::PathBuf,
) -> (
    HashMap<String, ProjectStats>,
    HashMap<String, u64>,
    LiveData,
) {
    let now = now_secs();
    let fresh = !force && saved_unix > 0 && now.saturating_sub(saved_unix) <= CACHE_TTL_SECS;
    let mut stats = HashMap::with_capacity(paths.len());
    let mut mtimes = HashMap::with_capacity(paths.len());
    let mut to_scan = Vec::new();
    for p in &paths {
        let mt = dir_mtime(Path::new(p));
        mtimes.insert(p.clone(), mt);
        if fresh && prev_mtimes.get(p) == Some(&mt) {
            if let Some(s) = prev_stats.get(p) {
                stats.insert(p.clone(), s.clone());
                continue;
            }
        }
        to_scan.push(p.clone());
    }
    let live = std::thread::scope(|scope| {
        let live_h = scope.spawn(move || {
            let desk = freebuff_projects(&desk_dir);
            let buffdeck_open = buffdeck_supports_open_folder();
            let hud = freebuff_live_sessions();
            let fbx = fbx_projects(&fbx_registry_path());
            LiveData {
                desk,
                buffdeck_open,
                hud,
                fbx,
            }
        });
        stats.extend(project_stats_many(&to_scan));
        live_h.join().unwrap_or(LiveData {
            desk: Vec::new(),
            buffdeck_open: false,
            hud: Vec::new(),
            fbx: Vec::new(),
        })
    });
    (stats, mtimes, live)
}

/// Read the token logs off the UI thread. Unchanged chat logs are reused
/// from the fingerprint cache.
fn load_tokens(
    load_projects: Vec<projects::Project>,
    prev: HashMap<String, TokenCacheEntry>,
) -> (
    HashMap<String, TokenUsage>,
    HashMap<String, TokenCacheEntry>,
    f64,
) {
    let start = Instant::now();
    let manicode = manicode_dir();
    let (tokens, cache) = token_usage_many_cached(&load_projects, &manicode, &prev);
    (tokens, cache, start.elapsed().as_secs_f64() * 1000.0)
}

/// Static empty stats so the draw loop does not allocate one per frame.
fn empty_stats() -> &'static ProjectStats {
    static EMPTY: OnceLock<ProjectStats> = OnceLock::new();
    EMPTY.get_or_init(empty_project_stats)
}

impl ProjMapApp {
    /// Save the stats, token and fingerprint caches.
    fn save_cache(&self) {
        save_cache(
            &self.stats,
            &self.tokens,
            &self.stats_mtime,
            &self.token_cache,
        );
    }

    fn bump_data(&mut self) {
        self.data_rev = self.data_rev.wrapping_add(1);
    }

    /// Rebuild lowercase name/path index after the project list changes.
    fn reindex(&mut self) {
        self.lower = self
            .registry
            .projects
            .iter()
            .map(|p| (p.name.to_lowercase(), p.path.to_lowercase()))
            .collect();
        self.bump_data();
    }

    /// Store fresh folder stats and fast live sources. Tokens arrive in a
    /// second step so cards show stats sooner.
    fn apply_stats_live(
        &mut self,
        stats: HashMap<String, ProjectStats>,
        mtimes: HashMap<String, u64>,
        live: LiveData,
        desk_dir_short: Option<String>,
        status: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.stats = stats;
        self.stats_mtime = mtimes;
        self.desk = live.desk;
        self.buffdeck_open = live.buffdeck_open;
        self.hud = live.hud;
        self.fbx = live.fbx;
        if !self.buffdeck_open {
            self.deck_sessions.clear();
        }
        self.desk_sizes.clear();
        if let Some(d) = desk_dir_short {
            self.desk_dir_short = d;
        }
        self.rebuild_links();
        self.bump_data();
        self.save_cache();
        if self.buffdeck_open
            && (self.selected.is_some() || self.registry.projects.iter().any(|p| p.pinned))
        {
            self.spawn_deck_fetch(cx);
        }
        match status {
            Some(msg) => self.set_status(msg, false, cx),
            None => cx.notify(),
        }
    }

    /// Store freshly loaded token totals and the new fingerprint cache.
    fn apply_tokens(
        &mut self,
        tokens: HashMap<String, TokenUsage>,
        cache: HashMap<String, TokenCacheEntry>,
        cx: &mut Context<Self>,
    ) {
        let changed = tokens != self.tokens;
        self.tokens = tokens;
        self.token_cache = cache;
        self.save_cache();
        if changed {
            cx.notify();
        }
    }

    /// Read BuffDeck account rows in the background. Skipped when BuffDeck is
    /// closed; never blocks cards or the 5 s live poll.
    fn spawn_deck_fetch(&mut self, cx: &mut Context<Self>) {
        if !self.buffdeck_open || self.deck_fetching {
            return;
        }
        let Some(bin) = buffdeck_bin() else {
            self.deck_sessions.clear();
            return;
        };
        self.deck_fetching = true;
        cx.spawn(async move |this, cx| {
            let work = cx
                .background_executor()
                .spawn(async move { buffdeck_sessions(&bin) });
            let sessions = work.await;
            let _ = this.update(cx, |this, cx| {
                this.deck_fetching = false;
                if sessions != this.deck_sessions {
                    this.deck_sessions = sessions;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let new_start = Instant::now();
        let registry = Registry::load();
        let paths: Vec<String> = registry.projects.iter().map(|p| p.path.clone()).collect();
        let path_set: std::collections::HashSet<&String> = paths.iter().collect();
        let cached = load_cache();
        let saved_unix = cached.as_ref().map(|c| c.saved_unix).unwrap_or(0);
        let fresh_cache = saved_unix > 0 && now_secs().saturating_sub(saved_unix) <= CACHE_TTL_SECS;
        let (mut stats, mut tokens, prev_mtimes, prev_token_cache) = match cached {
            Some(c) => (c.stats, c.tokens, c.stats_mtime, c.token_cache),
            None => (
                HashMap::new(),
                HashMap::new(),
                HashMap::new(),
                HashMap::new(),
            ),
        };
        stats.retain(|path, _| path_set.contains(path));
        tokens.retain(|path, _| path_set.contains(path));
        let had_cache = !stats.is_empty();
        // Reuse fresh scans for unchanged folders; force a full scan for a
        // stale cache or Ctrl+R.
        let prev_stats = if fresh_cache {
            stats.clone()
        } else {
            HashMap::new()
        };
        let prev_mtimes = if fresh_cache {
            prev_mtimes
        } else {
            HashMap::new()
        };
        let desk_dir = freebuff_state_path();
        let desk_dir_short = short_path(
            &desk_dir
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default()
                .to_string_lossy(),
        );
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let lower = registry
            .projects
            .iter()
            .map(|p| (p.name.to_lowercase(), p.path.to_lowercase()))
            .collect();
        let app = Self {
            registry,
            selected: None,
            view: ViewKind::All,
            stats,
            creating: false,
            new_name: String::new(),
            searching: false,
            query: String::new(),
            sort: SortMode::MostWorked,
            tokens,
            token_cache: HashMap::new(),
            stats_mtime: HashMap::new(),
            lower,
            order: Vec::new(),
            order_mode: None,
            order_rev: u64::MAX,
            frecency_order: Vec::new(),
            frecency_rev: u64::MAX,
            data_rev: 0,
            deck_fetching: false,
            palette: false,
            palette_query: String::new(),
            palette_idx: 0,
            help: false,
            adding: false,
            add_path: String::new(),
            desk: Vec::new(),
            desk_sizes: HashMap::new(),
            buffdeck_open: false,
            deck_sessions: Vec::new(),
            hud: Vec::new(),
            ids: HashMap::new(),
            fbx: Vec::new(),
            moved_links: HashMap::new(),
            celebrate: None,
            create_error: None,
            add_error: None,
            tiled: None,
            card_idx: 0,
            detail_git: None,
            detail_disk: None,
            palette_tile: false,
            stats_tab: false,
            focus_handle,
            status: String::new(),
            status_bad: false,
            desk_dir_short,
            started: new_start,
            first_render_done: false,
            key_at: None,
            scroll_at: None,
        };
        perf_log(format!(
            "new_ms={:.1} process_ms={:.1} cached_stats={}",
            new_start.elapsed().as_secs_f64() * 1000.0,
            PROCESS_START
                .get()
                .map(|s| s.elapsed().as_secs_f64() * 1000.0)
                .unwrap_or(0.0),
            app.stats.len()
        ));
        // Stage 1: folder stats and fast live reads. Fresh stats replace the
        // cached cards without waiting for token logs or BuffDeck.
        let load_paths = paths;
        cx.spawn(async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                load_stats_live(
                    load_paths,
                    prev_stats,
                    prev_mtimes,
                    saved_unix,
                    false,
                    desk_dir,
                )
            });
            let (stats, mtimes, live) = work.await;
            let _ = this.update(cx, |this, cx| {
                let status = if !had_cache && this.status.is_empty() {
                    let count = this.registry.projects.len();
                    Some(format!("Map ready · {}", plural(count as u64, "project")))
                } else {
                    None
                };
                this.apply_stats_live(stats, mtimes, live, None, status, cx);
                perf_log(format!(
                    "background_loaded_ms={:.1}",
                    new_start.elapsed().as_secs_f64() * 1000.0
                ));
            });
        })
        .detach();
        // Stage 2: token logs (cached by chat-log fingerprint).
        let token_projects = app.registry.projects.clone();
        cx.spawn(async move |this, cx| {
            let work = cx
                .background_executor()
                .spawn(async move { load_tokens(token_projects, prev_token_cache) });
            let (tokens, cache, ms) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.apply_tokens(tokens, cache, cx);
                perf_log(format!(
                    "tokens_loaded_ms={:.1} scan_ms={:.1}",
                    new_start.elapsed().as_secs_f64() * 1000.0,
                    ms
                ));
            });
        })
        .detach();
        // Keep live status ("being developed now") fresh without Ctrl+R.
        // The checks run off the UI thread so scrolling never waits for them.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let live = cx.background_executor().spawn(async move {
                let hud = freebuff_live_sessions();
                let buffdeck_open = buffdeck_supports_open_folder();
                (hud, buffdeck_open)
            });
            let (hud, buffdeck_open) = live.await;
            if this
                .update(cx, |this, cx| this.apply_live(hud, buffdeck_open, cx))
                .is_err()
            {
                break;
            }
        })
        .detach();
        // BuffDeck account rows refresh slowly, in the background, and only
        // when it is running and a page or pinned card shows them.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            let res = this.update(cx, |this, cx| {
                if this.buffdeck_open
                    && (this.selected.is_some() || this.registry.projects.iter().any(|p| p.pinned))
                {
                    this.spawn_deck_fetch(cx);
                }
            });
            if res.is_err() {
                break;
            }
        })
        .detach();
        app
    }

    fn apply_live(&mut self, hud: Vec<HudSession>, buffdeck_open: bool, cx: &mut Context<Self>) {
        let mut changed = hud != self.hud || buffdeck_open != self.buffdeck_open;
        self.hud = hud;
        self.buffdeck_open = buffdeck_open;
        if !buffdeck_open && !self.deck_sessions.is_empty() {
            self.deck_sessions.clear();
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Refresh only the live, read-only signals (Freebuff HUD sessions and
    /// BuffDeck status). Called on Ctrl+R and after a failed window focus.
    fn poll_live(&mut self, cx: &mut Context<Self>) {
        let hud = freebuff_live_sessions();
        let buffdeck_open = buffdeck_supports_open_folder();
        self.apply_live(hud, buffdeck_open, cx);
        if self.buffdeck_open {
            self.spawn_deck_fetch(cx);
        }
    }

    /// Pin or unpin an app (max 4). Pinned apps show in detail at the top.
    fn toggle_pin(&mut self, path: String, cx: &mut Context<Self>) {
        let name = self
            .registry
            .projects
            .iter()
            .find(|p| p.path == path)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| path.clone());
        let res = self.registry.toggle_pin(&path);
        if res.is_ok() {
            self.bump_data();
        }
        match res {
            Ok(true) => self.set_status(
                format!("Pinned {name}. Pinned apps show at the top (max {MAX_PINNED})."),
                false,
                cx,
            ),
            Ok(false) => self.set_status(format!("Unpinned {name}."), false, cx),
            Err(e) => self.set_status(e, true, cx),
        }
    }

    /// Rebuild the read-only project-id maps and moved-folder hints.
    fn rebuild_links(&mut self) {
        self.ids = self
            .registry
            .projects
            .iter()
            .filter(|p| !p.missing)
            .filter_map(|p| freebuff_lock(Path::new(&p.path)).map(|id| (p.path.clone(), id)))
            .collect();
        let mut candidates: Vec<(String, String)> = self
            .registry
            .projects
            .iter()
            .filter(|p| !p.missing && !p.project_id.is_empty())
            .map(|p| (p.path.clone(), p.project_id.clone()))
            .collect();
        for d in self.desk.iter().filter(|d| d.location == "local") {
            if let Some(id) = freebuff_lock(Path::new(&d.path)) {
                if !candidates.iter().any(|(path, _)| path == &d.path) {
                    candidates.push((d.path.clone(), id));
                }
            }
        }
        self.moved_links = self
            .registry
            .projects
            .iter()
            .filter(|p| p.missing)
            .filter_map(|p| {
                moved_path_for(p, &candidates).map(|new_path| (p.path.clone(), new_path))
            })
            .collect();
    }

    fn set_status(&mut self, msg: String, bad: bool, cx: &mut Context<Self>) {
        self.status = msg;
        self.status_bad = bad;
        cx.notify();
    }

    fn refresh_stats(&mut self, path: &str) {
        self.stats
            .insert(path.to_string(), project_stats(Path::new(path)));
        self.stats_mtime
            .insert(path.to_string(), dir_mtime(Path::new(path)));
        match freebuff_lock(Path::new(path)) {
            Some(id) => {
                self.ids.insert(path.to_string(), id);
            }
            None => {
                self.ids.remove(path);
            }
        }
        self.bump_data();
    }

    /// Sort registry indices once per sort mode and data revision. Search
    /// keystrokes then filter this order instead of sorting again.
    fn ensure_order(&mut self) {
        if self.order_mode == Some(self.sort) && self.order_rev == self.data_rev {
            return;
        }
        let now = now_secs();
        let mut list: Vec<usize> = (0..self.registry.projects.len()).collect();
        let regs = &self.registry.projects;
        let stats = &self.stats;
        let lower = &self.lower;
        match self.sort {
            SortMode::Name => list.sort_by(|&ia, &ib| {
                regs[ib]
                    .pinned
                    .cmp(&regs[ia].pinned)
                    .then_with(|| lower[ia].0.cmp(&lower[ib].0))
            }),
            SortMode::Health => list.sort_by(|&ia, &ib| {
                let ha = stats.get(&regs[ia].path).map(|s| s.health).unwrap_or(0);
                let hb = stats.get(&regs[ib].path).map(|s| s.health).unwrap_or(0);
                regs[ib]
                    .pinned
                    .cmp(&regs[ia].pinned)
                    .then(hb.cmp(&ha))
                    .then_with(|| lower[ia].0.cmp(&lower[ib].0))
            }),
            SortMode::Recent => list.sort_by(|&ia, &ib| {
                let sa = frecent_score(&regs[ia], now);
                let sb = frecent_score(&regs[ib], now);
                regs[ib]
                    .pinned
                    .cmp(&regs[ia].pinned)
                    .then_with(|| sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal))
                    .then_with(|| lower[ia].0.cmp(&lower[ib].0))
            }),
            SortMode::MostWorked => list.sort_by(|&ia, &ib| {
                let sa = stats
                    .get(&regs[ia].path)
                    .map(|s| most_worked_score(s, regs[ia].visits, regs[ia].last_opened_unix, now))
                    .unwrap_or(0.0);
                let sb = stats
                    .get(&regs[ib].path)
                    .map(|s| most_worked_score(s, regs[ib].visits, regs[ib].last_opened_unix, now))
                    .unwrap_or(0.0);
                regs[ib]
                    .pinned
                    .cmp(&regs[ia].pinned)
                    .then_with(|| sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal))
                    .then_with(|| lower[ia].0.cmp(&lower[ib].0))
            }),
        }
        self.order = list;
        self.order_mode = Some(self.sort);
        self.order_rev = self.data_rev;
    }

    /// Visible project indices in the current sort order. No project clones.
    fn visible_indices(&mut self) -> Vec<usize> {
        self.ensure_order();
        let q: Vec<char> = self.query.trim().to_lowercase().chars().collect();
        let empty = empty_stats();
        let mut out = Vec::new();
        for &i in &self.order {
            let p = &self.registry.projects[i];
            let st = self.stats.get(&p.path).unwrap_or(empty);
            if !matches_view(self.view, st) {
                continue;
            }
            let (nl, pl) = &self.lower[i];
            if !card_matches_search(&q, nl, pl) {
                continue;
            }
            out.push(i);
        }
        out
    }

    fn ensure_frecency(&mut self) {
        if self.frecency_rev == self.data_rev {
            return;
        }
        let now = now_secs();
        let mut list: Vec<usize> = (0..self.registry.projects.len()).collect();
        let regs = &self.registry.projects;
        let lower = &self.lower;
        list.sort_by(|&ia, &ib| {
            regs[ib]
                .pinned
                .cmp(&regs[ia].pinned)
                .then_with(|| {
                    let sa = frecent_score(&regs[ia], now);
                    let sb = frecent_score(&regs[ib], now);
                    sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| lower[ia].0.cmp(&lower[ib].0))
        });
        self.frecency_order = list;
        self.frecency_rev = self.data_rev;
    }

    /// Quick jump results: fuzzy filter over the cached frecency order.
    fn palette_indices(&mut self) -> Vec<usize> {
        self.ensure_frecency();
        let q: Vec<char> = self.palette_query.trim().to_lowercase().chars().collect();
        let selected = self.selected.clone();
        let mut out = Vec::new();
        for &i in &self.frecency_order {
            let p = &self.registry.projects[i];
            if self.palette_tile && selected.as_deref() == Some(p.path.as_str()) {
                continue;
            }
            if !q.is_empty() {
                let (nl, pl) = &self.lower[i];
                if !fuzzy_match_chars(&q, nl) && !fuzzy_match_chars(&q, pl) {
                    continue;
                }
            }
            out.push(i);
        }
        out
    }

    /// Measure the full folder size off the UI thread when a project opens.
    fn spawn_detail_disk(&mut self, path: String, cx: &mut Context<Self>) {
        let p = path.clone();
        cx.spawn(async move |this, cx| {
            let work = cx
                .background_executor()
                .spawn(async move { dir_size(Path::new(&p), 250_000) });
            let (bytes, complete) = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.selected.as_deref() == Some(path.as_str()) {
                    this.detail_disk = Some((path.clone(), bytes, complete));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Close every overlay and clear the status line.
    fn reset_overlays(&mut self) {
        self.creating = false;
        self.searching = false;
        self.adding = false;
        self.palette = false;
        self.palette_tile = false;
        self.palette_query.clear();
        self.celebrate = None;
        self.create_error = None;
        self.add_error = None;
        self.status.clear();
        self.status_bad = false;
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_overlays();
        self.palette = true;
        self.palette_idx = 0;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn open_tile_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_overlays();
        self.palette = true;
        self.palette_tile = true;
        self.palette_idx = 0;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn close_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = false;
        self.palette_tile = false;
        self.palette_query.clear();
        self.palette_idx = 0;
        cx.notify();
    }

    fn palette_accept(&mut self, cx: &mut Context<Self>) {
        let results = self.palette_indices();
        if let Some(&pi) = results.get(self.palette_idx) {
            let path = self.registry.projects[pi].path.clone();
            let tile = self.palette_tile;
            self.palette = false;
            self.palette_tile = false;
            self.palette_query.clear();
            self.palette_idx = 0;
            if tile {
                self.tiled = Some(path);
                cx.notify();
            } else {
                self.set_selection(Some(path), cx);
            }
        } else {
            self.close_palette(cx);
        }
    }

    fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_overlays();
        self.creating = true;
        self.new_name.clear();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn cancel_create(&mut self, cx: &mut Context<Self>) {
        self.creating = false;
        self.new_name.clear();
        self.create_error = None;
        cx.notify();
    }

    fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_overlays();
        self.searching = true;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn set_selection(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        if target.is_some() {
            // Keep the keyboard highlight on the card you opened, so Esc
            // returns to the same card.
            let visible = self.visible_indices();
            if let Some(i) = target.as_ref().and_then(|p| {
                visible
                    .iter()
                    .position(|&i| &self.registry.projects[i].path == p)
            }) {
                self.card_idx = i;
            }
        }
        if let Some(p) = &target {
            self.registry.touch(p);
            self.bump_data();
            // Git detail is quick; the full folder walk runs in background
            // so opening a huge repo never freezes the window.
            self.detail_git = Some((p.clone(), git_detail(Path::new(p))));
            self.detail_disk = None;
            self.spawn_detail_disk(p.clone(), cx);
            if self.buffdeck_open {
                self.spawn_deck_fetch(cx);
            }
        } else {
            self.detail_git = None;
            self.detail_disk = None;
        }
        self.selected = target;
        self.tiled = None;
        self.stats_tab = false;
        self.reset_overlays();
        cx.notify();
    }

    fn set_view(&mut self, view: ViewKind, cx: &mut Context<Self>) {
        self.view = view;
        self.selected = None;
        self.tiled = None;
        self.stats_tab = false;
        self.card_idx = 0;
        self.detail_git = None;
        self.detail_disk = None;
        self.query.clear();
        self.reset_overlays();
        cx.notify();
    }

    fn copy_path(&mut self, path: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
        self.set_status(format!("Copied path: {}", short_path(&path)), false, cx);
    }

    fn start_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_overlays();
        self.adding = true;
        self.add_path.clear();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn cancel_add(&mut self, cx: &mut Context<Self>) {
        self.adding = false;
        self.add_path.clear();
        self.add_error = None;
        cx.notify();
    }

    fn submit_add(&mut self, cx: &mut Context<Self>) {
        match self.registry.add_existing(&self.add_path) {
            Ok(p) => {
                let root = self.registry.root.clone();
                self.registry = Registry::load_from(root);
                self.reindex();
                self.refresh_stats(&p.path);
                self.adding = false;
                self.add_path.clear();
                self.add_error = None;
                self.tiled = None;
                self.view = ViewKind::All;
                self.set_status(
                    format!(
                        "Added {} to the map. The folder stayed in place.",
                        short_path(&p.path)
                    ),
                    false,
                    cx,
                );
            }
            Err(e) => {
                self.add_error = Some(e.clone());
                self.set_status(e, true, cx);
            }
        }
    }

    fn toggle_desk_sizes(&mut self, cx: &mut Context<Self>) {
        if !self.desk_sizes.is_empty() {
            self.desk_sizes.clear();
            cx.notify();
            return;
        }
        let paths: Vec<String> = self
            .desk
            .iter()
            .filter(|d| d.location == "local")
            .map(|d| d.path.clone())
            .collect();
        self.desk_sizes = measure_dirs_many(&paths, 250_000);
        let total: u64 = self.desk_sizes.values().sum();
        self.set_status(
            format!(
                "Measured {} Freebuff Desktop folder{} · {} total. Read-only.",
                paths.len(),
                if paths.len() == 1 { "" } else { "s" },
                human_bytes(total)
            ),
            false,
            cx,
        );
    }

    fn submit_create(&mut self, cx: &mut Context<Self>) {
        match self.registry.create_project(&self.new_name) {
            Ok(p) => {
                let root = self.registry.root.clone();
                self.registry = Registry::load_from(root);
                self.reindex();
                self.refresh_stats(&p.path);
                self.registry.touch(&p.path);
                self.selected = Some(p.path.clone());
                self.tiled = None;
                self.creating = false;
                self.searching = false;
                self.palette = false;
                self.new_name.clear();
                self.create_error = None;
                self.query.clear();
                self.view = ViewKind::All;
                self.celebrate = Some(format!(
                    "{} is born! Fresh repo, README, rules and a map entry.",
                    p.name
                ));
                self.set_status(
                    format!(
                        "Created {} · git repo + README.md + AGENTS.md + TODO.md · added to map",
                        p.name
                    ),
                    false,
                    cx,
                );
            }
            Err(e) => {
                self.create_error = Some(e.clone());
                self.set_status(e, true, cx);
            }
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if perf_enabled() {
            self.key_at = Some(Instant::now());
        }
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        if mods.control && !mods.shift && !mods.alt {
            self.help = false;
            match key {
                "n" => {
                    self.start_create(window, cx);
                    return;
                }
                "r" => {
                    self.refresh(cx);
                    return;
                }
                "k" | "p" => {
                    self.open_palette(window, cx);
                    return;
                }
                "o" => {
                    self.start_add(window, cx);
                    return;
                }
                _ => {}
            }
        }
        if self.help {
            if key == "escape" || ev.keystroke.key_char.as_deref() == Some("?") {
                self.help = false;
                cx.notify();
            }
            return;
        }
        if self.palette {
            match key {
                "escape" => self.close_palette(cx),
                "enter" | "return" => self.palette_accept(cx),
                "up" => {
                    if self.palette_idx > 0 {
                        self.palette_idx -= 1;
                        cx.notify();
                    }
                }
                "down" => {
                    let len = self.palette_indices().len();
                    if self.palette_idx + 1 < len {
                        self.palette_idx += 1;
                        cx.notify();
                    }
                }
                "backspace" => {
                    if self.palette_query.pop().is_some() {
                        self.palette_idx = 0;
                        cx.notify();
                    }
                }
                _ => {
                    if mods.control || mods.alt || mods.platform {
                        return;
                    }
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        let mut changed = false;
                        for c in ch.chars() {
                            if (c.is_ascii_alphanumeric()
                                || matches!(c, '-' | '_' | '.' | '/' | ' '))
                                && self.palette_query.len() < 48
                            {
                                self.palette_query.push(c);
                                changed = true;
                            }
                        }
                        if changed {
                            self.palette_idx = 0;
                            cx.notify();
                        }
                    }
                }
            }
            return;
        }
        if self.searching {
            match key {
                "escape" => {
                    self.searching = false;
                    self.query.clear();
                    cx.notify();
                }
                "enter" | "return" => {
                    self.searching = false;
                    cx.notify();
                }
                "backspace" => {
                    if self.query.pop().is_some() {
                        cx.notify();
                    }
                }
                _ => {
                    if mods.control || mods.alt || mods.platform {
                        return;
                    }
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        let mut changed = false;
                        for c in ch.chars() {
                            if (c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
                                && self.query.len() < 48
                            {
                                self.query.push(c);
                                changed = true;
                            }
                        }
                        if changed {
                            cx.notify();
                        }
                    }
                }
            }
            return;
        }
        if self.adding {
            match key {
                "escape" => {
                    self.cancel_add(cx);
                }
                "enter" | "return" => {
                    self.submit_add(cx);
                }
                "backspace" => {
                    if self.add_path.pop().is_some() {
                        self.add_error = None;
                        cx.notify();
                    }
                }
                _ => {
                    if mods.control || mods.alt || mods.platform {
                        return;
                    }
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        let mut changed = false;
                        for c in ch.chars() {
                            if (c.is_ascii_alphanumeric()
                                || matches!(c, '-' | '_' | '.' | '/' | '~' | ' '))
                                && self.add_path.len() < 200
                            {
                                self.add_path.push(c);
                                changed = true;
                            }
                        }
                        if changed {
                            self.add_error = None;
                            cx.notify();
                        }
                    }
                }
            }
            return;
        }
        if self.creating {
            match key {
                "escape" => {
                    self.cancel_create(cx);
                }
                "enter" | "return" => {
                    self.submit_create(cx);
                }
                "backspace" => {
                    if self.new_name.pop().is_some() {
                        self.create_error = None;
                        cx.notify();
                    }
                }
                _ => {
                    if mods.control || mods.alt || mods.platform {
                        return;
                    }
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        let mut changed = false;
                        for c in ch.chars() {
                            if (c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                                && self.new_name.len() < 40
                            {
                                self.new_name.push(c);
                                changed = true;
                            }
                        }
                        if changed {
                            self.create_error = None;
                            cx.notify();
                        }
                    }
                }
            }
            return;
        }
        match key {
            "enter" | "return" if self.selected.is_none() => {
                let visible = self.visible_indices();
                if !visible.is_empty() {
                    let idx = self.card_idx.min(visible.len() - 1);
                    let path = self.registry.projects[visible[idx]].path.clone();
                    self.set_selection(Some(path), cx);
                }
            }
            "left" | "right" | "up" | "down" if self.selected.is_none() => {
                let len = self.visible_indices().len();
                if len > 0 {
                    let cur = self.card_idx.min(len - 1);
                    let next = match key {
                        "left" => cur.saturating_sub(1),
                        "right" => (cur + 1).min(len - 1),
                        "up" => cur.saturating_sub(3),
                        _ => (cur + 3).min(len - 1),
                    };
                    if next != cur {
                        self.card_idx = next;
                        cx.notify();
                    }
                }
            }
            "tab"
                if self.selected.is_none()
                    && !(self.help || self.adding || self.creating || self.palette) =>
            {
                let len = self.visible_indices().len();
                if len > 0 {
                    let cur = self.card_idx.min(len - 1);
                    let next = if mods.shift {
                        cur.saturating_sub(1)
                    } else {
                        (cur + 1).min(len - 1)
                    };
                    if next != cur {
                        self.card_idx = next;
                        cx.notify();
                    }
                }
            }
            "tab" => {
                // Project page and dialogs: Tab moves through the buttons, so
                // every mouse action also shows a focus ring from the keyboard.
                if mods.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "escape" => {
                if !self.query.is_empty() {
                    self.query.clear();
                    cx.notify();
                } else if self.selected.is_some() {
                    self.set_selection(None, cx);
                }
            }
            _ => {
                if !mods.control && !mods.alt && !mods.platform {
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        if ch == "/" {
                            self.start_search(window, cx);
                        } else if ch == "?" {
                            self.help = true;
                            self.reset_overlays();
                            cx.notify();
                        }
                    }
                }
            }
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let root = self.registry.root.clone();
        self.registry = Registry::load_from(root);
        self.reindex();
        self.desk_sizes.clear();
        self.rebuild_links();
        if let Some(sel) = self.selected.clone() {
            if !self.registry.projects.iter().any(|p| p.path == sel) {
                self.selected = None;
                self.detail_git = None;
                self.detail_disk = None;
            } else {
                self.detail_git = Some((sel.clone(), git_detail(Path::new(&sel))));
                self.detail_disk = None;
                self.spawn_detail_disk(sel, cx);
            }
        }
        if let Some(tiled) = &self.tiled {
            if !self.registry.projects.iter().any(|p| &p.path == tiled) {
                self.tiled = None;
            }
        }
        self.celebrate = None;
        let count = self.registry.projects.len();
        self.set_status(
            format!(
                "Refreshing… {count} project{}",
                if count == 1 { "" } else { "s" }
            ),
            false,
            cx,
        );
        // Heavy reads run off the UI thread so the window never freezes.
        let paths: Vec<String> = self
            .registry
            .projects
            .iter()
            .map(|p| p.path.clone())
            .collect();
        let load_projects = self.registry.projects.clone();
        let desk_dir = freebuff_state_path();
        let desk_dir_short = short_path(
            &desk_dir
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default()
                .to_string_lossy(),
        );
        let refresh_start = Instant::now();
        cx.spawn(async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                load_stats_live(paths, HashMap::new(), HashMap::new(), 0, true, desk_dir)
            });
            let (stats, mtimes, live) = work.await;
            let _ = this.update(cx, |this, cx| {
                let count = this.registry.projects.len();
                let status = Some(format!(
                    "Map refreshed · {}",
                    plural(count as u64, "project")
                ));
                this.apply_stats_live(stats, mtimes, live, Some(desk_dir_short), status, cx);
                perf_log(format!(
                    "refresh_ms={:.1}",
                    refresh_start.elapsed().as_secs_f64() * 1000.0
                ));
            });
        })
        .detach();
        let prev_tokens = self.token_cache.clone();
        cx.spawn(async move |this, cx| {
            let work = cx
                .background_executor()
                .spawn(async move { load_tokens(load_projects, prev_tokens) });
            let (tokens, cache, _ms) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.apply_tokens(tokens, cache, cx);
            });
        })
        .detach();
    }

    /// Short and full statistics rows for one project. Only real local data;
    /// every unknown value says "Not known" with the reason.
    fn stat_summary(
        &self,
        p: &projects::Project,
        s: &ProjectStats,
        t: Option<&TokenUsage>,
        git: &GitDetail,
    ) -> Vec<(&'static str, String, u32)> {
        let live = hud_sessions_for(&self.hud, &p.path).len();
        let logs = t.filter(|t| t.chats > 0);
        let chats = match logs {
            Some(t) => format!(
                "{} from Freebuff CLI logs · {} live now",
                chat_summary(t),
                live
            ),
            None => "Not known — no Freebuff CLI chat logs matched this folder".to_string(),
        };
        let tokens = match t.filter(|t| t.has_tokens()) {
            Some(t) => format!(
                "{} tokens from {} summary call{} (input + output) · summary calls only, not all chat use",
                human_tokens(t.total()),
                t.calls,
                if t.calls == 1 { "" } else { "s" }
            ),
            None => "Not known — no summary calls in Freebuff CLI logs for this folder. Freebuff Desktop stores no token totals.".to_string(),
        };
        let commits = if !s.is_repo {
            "Not known — no git repo yet".to_string()
        } else {
            format!(
                "{} total · {} in last 7 days · {} in last 30 days",
                plural(s.commits, "commit"),
                s.commits_7d,
                s.commits_30d
            )
        };
        let active = if !s.is_repo {
            "Not known — no git repo yet".to_string()
        } else {
            format!(
                "Active on {} of the last 7 days · {} of the last 30 days",
                s.active_days_7d, s.active_days_30d
            )
        };
        let branch = if !s.is_repo {
            "Not known — no git repo yet".to_string()
        } else {
            format!(
                "{} · {}",
                if s.branch.is_empty() {
                    "Detached HEAD".to_string()
                } else {
                    format!("branch {}", s.branch)
                },
                ahead_behind_text(git.has_upstream, git.ahead, git.behind)
            )
        };
        let uncommitted = if !s.is_repo {
            "Not known — no git repo yet".to_string()
        } else if git.dirty_files > 0 {
            format!(
                "{} uncommitted file{} changed",
                git.dirty_files,
                if git.dirty_files == 1 { "" } else { "s" }
            )
        } else {
            "Clean · no uncommitted changes".to_string()
        };
        let mut seen: Vec<(u64, String)> = Vec::new();
        if p.last_opened_unix > 0 {
            seen.push((p.last_opened_unix, "opened in ProjMap".into()));
        }
        if s.last_commit_ts > 0 {
            seen.push((s.last_commit_ts, "last commit".into()));
        }
        if let Some(t) = t.filter(|t| t.last_ts > 0) {
            seen.push((t.last_ts, "Freebuff CLI chat log".into()));
        }
        let last_seen = match seen.into_iter().max_by_key(|(ts, _)| *ts) {
            Some((ts, what)) => format!("{} ({}) · {}", relative_time(ts), date_text(ts), what),
            None => "Not known — no opens, commits or chat logs yet".into(),
        };
        let first_seen = if p.created_unix > 0 {
            format!(
                "Added to map {} ({})",
                date_text(p.created_unix),
                relative_time(p.created_unix)
            )
        } else {
            "Not known — no added date in the map file".to_string()
        };
        let last_opened = if p.last_opened_unix > 0 {
            format!(
                "{} ({})",
                relative_time(p.last_opened_unix),
                date_text(p.last_opened_unix)
            )
        } else {
            "Not known — never opened from ProjMap".to_string()
        };
        vec![
            (
                "Visits",
                format!(
                    "{} counted by ProjMap (opens from this app only)",
                    plural(p.visits, "visit")
                ),
                TEXT,
            ),
            ("Last opened", last_opened, TEXT),
            ("First seen", first_seen, TEXT),
            ("Last seen", last_seen, TEXT),
            (
                "Chats and messages",
                chats,
                if logs.is_some() { TEXT } else { DIM },
            ),
            (
                "Tokens",
                tokens,
                if t.is_some_and(|t| t.has_tokens()) {
                    ACCENT
                } else {
                    DIM
                },
            ),
            ("Commits", commits, TEXT),
            ("Active days", active, TEXT),
            ("Branch", branch, TEXT),
            (
                "Uncommitted",
                uncommitted,
                if git.dirty_files > 0 { YELLOW } else { TEXT },
            ),
            (
                "Time spent",
                "Not known — ProjMap does not track time in apps".to_string(),
                DIM,
            ),
        ]
    }

    /// Full statistics page for one project: real local data only.
    fn stats_view(
        &self,
        p: &projects::Project,
        s: &ProjectStats,
        t: Option<&TokenUsage>,
        git: &GitDetail,
        content_w: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows = self.stat_summary(p, s, t, git);
        let has_logs = t.is_some_and(|t| t.chats > 0);
        let has_tokens = t.is_some_and(|t| t.has_tokens());
        let live = hud_sessions_for(&self.hud, &p.path).len();
        let unknown = "Not known".to_string();
        let tile_cols: usize = if content_w >= 760.0 {
            4
        } else if content_w >= 400.0 {
            2
        } else {
            1
        };
        let tile_gap = 12.0;
        let tile_w = ((content_w - tile_gap * (tile_cols as f32 - 1.0)) / tile_cols as f32)
            .floor()
            .max(150.0);
        let tile =
            |id: &'static str, value: String, sub: String, label_text: &'static str, color: u32| {
                stat_tile(id, tile_w, value, sub, label_text, color)
            };
        let empty_usage = TokenUsage::default();
        let tokens = t.unwrap_or(&empty_usage);
        let tiles = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(tile_gap))
            .child(tile(
                "st-visits",
                human_count(p.visits),
                "opens from ProjMap".into(),
                "VISITS",
                ACCENT,
            ))
            .child(tile(
                "st-chats",
                if has_logs {
                    human_count(tokens.chats)
                } else {
                    unknown.clone()
                },
                if has_logs {
                    "Freebuff CLI chat logs".into()
                } else {
                    "no CLI chat logs".into()
                },
                "CHATS",
                GREEN,
            ))
            .child(tile(
                "st-messages",
                if has_logs {
                    human_count(tokens.messages)
                } else {
                    unknown.clone()
                },
                if has_logs {
                    "sent in CLI chats".into()
                } else {
                    "no CLI chat logs".into()
                },
                "MESSAGES",
                GREEN,
            ))
            .child(tile(
                "st-tokens",
                if has_tokens {
                    human_tokens(tokens.total())
                } else {
                    unknown.clone()
                },
                if has_tokens {
                    format!(
                        "{} summary call{}",
                        tokens.calls,
                        if tokens.calls == 1 { "" } else { "s" }
                    )
                } else {
                    "no summary calls in logs".into()
                },
                "TOKENS",
                ORANGE,
            ))
            .child(tile(
                "st-commits",
                if s.is_repo {
                    human_count(s.commits)
                } else {
                    unknown.clone()
                },
                if s.is_repo {
                    format!("{} in last 7 days", s.commits_7d)
                } else {
                    "no git repo yet".into()
                },
                "COMMITS",
                ORANGE,
            ))
            .child(tile(
                "st-active",
                if s.is_repo {
                    format!("{} / 30", s.active_days_30d)
                } else {
                    unknown.clone()
                },
                if s.is_repo {
                    format!("{} of last 7 days", s.active_days_7d)
                } else {
                    "no git repo yet".into()
                },
                "ACTIVE DAYS",
                GREEN,
            ))
            .child(tile(
                "st-uncommitted",
                if !s.is_repo {
                    unknown.clone()
                } else if git.dirty_files > 0 {
                    git.dirty_files.to_string()
                } else {
                    "Clean".into()
                },
                if !s.is_repo {
                    "no git repo yet".into()
                } else if git.dirty_files > 0 {
                    "files to commit".into()
                } else {
                    "all changes saved".into()
                },
                "UNCOMMITTED",
                YELLOW,
            ))
            .child(tile(
                "st-live",
                live.to_string(),
                "live now in this folder".into(),
                "LIVE CHATS",
                PURPLE,
            ));

        let visit_keys = [
            "Visits",
            "Last opened",
            "First seen",
            "Last seen",
            "Time spent",
        ];
        let git_keys = ["Commits", "Active days", "Branch", "Uncommitted"];
        let mut visit_card = card()
            .child(label_dot(ACCENT, "VISITS AND TIME"))
            .child(mono_line(
                "Opens counted by ProjMap only. Nothing here is estimated.".into(),
                DIM,
            ));
        for (k, v, c) in &rows {
            if visit_keys.contains(k) {
                visit_card = visit_card.child(detail_row(k, v.clone(), *c));
            }
        }
        let mut git_card = card()
            .child(label_dot(GREEN, "GIT AND ACTIVITY"))
            .child(mono_line(
                "From local git commands in this folder.".into(),
                DIM,
            ));
        for (k, v, c) in &rows {
            if git_keys.contains(k) {
                git_card = git_card.child(detail_row(k, v.clone(), *c));
            }
        }

        let mut token_card =
            card().child(label_dot(ORANGE, "TOKENS AND CHATS · FREEBUFF CLI LOGS"));
        match t.filter(|t| t.has_tokens()) {
            Some(t) => {
                token_card = token_card
                    .child(detail_row(
                        "Total",
                        format!(
                            "{} tokens (input + output) · summary calls only",
                            human_tokens(t.total())
                        ),
                        ACCENT,
                    ))
                    .child(detail_row(
                        "Input",
                        format!(
                            "{} ({} cached)",
                            human_tokens(t.input_tokens),
                            human_tokens(t.cached_input_tokens)
                        ),
                        TEXT,
                    ))
                    .child(detail_row("Output", human_tokens(t.output_tokens), TEXT))
                    .child(detail_row(
                        "Summary calls",
                        format!("{} recorded in Freebuff CLI logs", plural(t.calls, "call")),
                        TEXT,
                    ))
                    .child(detail_row(
                        "Newest chat log",
                        if t.last_ts > 0 {
                            format!("{} ({})", relative_time(t.last_ts), date_text(t.last_ts))
                        } else {
                            "Not known".to_string()
                        },
                        TEXT,
                    ));
            }
            None => {
                token_card = token_card.child(detail_row(
                    "Tokens",
                    "Not known — no Conversation summary events in Freebuff CLI logs for this folder. Freebuff Desktop stores no token totals.".into(),
                    DIM,
                ));
            }
        }
        match t.filter(|t| t.chats > 0) {
            Some(t) => {
                token_card = token_card.child(detail_row(
                    "Chats",
                    format!(
                        "{} · {} sent in Freebuff CLI",
                        plural(t.chats, "chat"),
                        plural(t.messages, "message")
                    ),
                    TEXT,
                ));
            }
            None => {
                token_card = token_card.child(detail_row(
                    "Chats",
                    "Not known — no Freebuff CLI chat logs matched this folder by name or project id.".into(),
                    DIM,
                ));
            }
        }
        token_card = token_card.child(div().text_xs().text_color(rgb(DIM)).child(
            "Tokens cover summary calls only, not all chat use. Missing numbers are not estimated.",
        ));

        let mut sources = card().child(label_dot(DIM, "WHERE THESE NUMBERS COME FROM"));
        for (k, v) in [
            (
                "Visits, first seen",
                "The local map file (~/.projmap.json in the projects root). Visits count opens from ProjMap only, not terminal or other app launches.",
            ),
            (
                "Commits, branch",
                "Local git commands in this folder. Recent windows read the last 400 commits for activity; the total commit count is full.",
            ),
            (
                "Chats and messages",
                "Freebuff CLI chat logs (manicode projects folder), matched by folder name or project id. Messages are send-message events.",
            ),
            (
                "Tokens",
                "Only Conversation summary events with token fields. Freebuff Desktop stores no token totals and no chat logs here.",
            ),
            (
                "Time spent",
                "Not tracked by ProjMap, so it is always Not known. Latest log file time is shown as chat log activity only.",
            ),
            (
                "Estimated values",
                "None. Every unknown number says Not known instead.",
            ),
        ] {
            sources = sources.child(detail_row(k, v.to_string(), DIM));
        }

        let mut out = div()
            .flex()
            .flex_col()
            .gap_4()
            .w_full()
            .child(tiles.flex_none())
            .child(visit_card.flex_none())
            .child(git_card.flex_none())
            .child(token_card.flex_none())
            .child(activity_card(s).flex_none())
            .child(sources.flex_none());
        out = out.child(div().flex().flex_row().gap_2().child(
            action_plain("stats-overview", "← Back to overview").on_click(cx.listener(
                |this, _: &ClickEvent, _w, cx| {
                    this.stats_tab = false;
                    cx.notify();
                },
            )),
        ));
        out
    }

    fn repair(&mut self, path: String, name: String, cx: &mut Context<Self>) {
        match ensure_structure(Path::new(&path), &name) {
            Ok(added) if added.is_empty() => {
                self.set_status("Structure is already complete.".into(), false, cx)
            }
            Ok(added) => {
                self.refresh_stats(&path);
                let msg = format!("Structure fixed: {}.", added.join(", "));
                self.celebrate = Some(format!("{} looks sharp now!", name));
                self.set_status(msg, false, cx)
            }
            Err(e) => self.set_status(e, true, cx),
        }
    }

    fn first_commit(&mut self, path: String, name: String, cx: &mut Context<Self>) {
        match make_first_commit(Path::new(&path)) {
            Ok(msg) => {
                self.refresh_stats(&path);
                if msg.starts_with("Initial commit") {
                    self.celebrate = Some(format!("{} has its first commit!", name));
                }
                self.set_status(msg, false, cx);
            }
            Err(e) => self.set_status(e, true, cx),
        }
    }

    fn remove_from_map(&mut self, path: String, name: String, cx: &mut Context<Self>) {
        if self.registry.remove_project(&path) {
            self.stats.remove(&path);
            self.stats_mtime.remove(&path);
            self.reindex();
            self.selected = None;
            self.help = false;
            self.celebrate = None;
            self.set_status(
                format!("Removed {name} from the map. Its folder was not touched."),
                false,
                cx,
            );
        } else {
            self.set_status(format!("{name} is not in the map."), true, cx);
        }
    }

    fn apply_moved_path(&mut self, old_path: String, new_path: String, cx: &mut Context<Self>) {
        match self.registry.update_project_path(&old_path, &new_path) {
            Ok(p) => {
                self.stats.remove(&old_path);
                self.stats_mtime.remove(&old_path);
                self.registry = Registry::load_from(self.registry.root.clone());
                self.reindex();
                self.tiled = None;
                self.selected = Some(p.path.clone());
                self.refresh_stats(&p.path);
                self.rebuild_links();
                self.set_status(
                    format!(
                        "Updated {} to {}. The folder stayed where it is.",
                        p.name,
                        short_path(&p.path)
                    ),
                    false,
                    cx,
                );
            }
            Err(e) => self.set_status(e, true, cx),
        }
    }

    fn add_desk_to_map(&mut self, path: String, name: String, cx: &mut Context<Self>) {
        let already = self.registry.projects.iter().any(|p| p.path == path);
        if already {
            self.set_status("That folder is already in the map.".into(), false, cx);
            return;
        }
        match self.registry.add_existing_named(&path, Some(&name)) {
            Ok(p) => {
                self.registry = Registry::load_from(self.registry.root.clone());
                self.reindex();
                self.refresh_stats(&p.path);
                self.set_status(
                    format!("Added {} to the map. Nothing moved or changed.", p.name),
                    false,
                    cx,
                );
            }
            Err(e) => self.set_status(e, true, cx),
        }
    }

    /// Bring a live Freebuff CLI session's terminal window to the front.
    fn focus_hud(&mut self, h: HudSession, cx: &mut Context<Self>) {
        match projects::focus_hud_session(&h) {
            Ok(msg) => self.set_status(msg, false, cx),
            Err(e) => {
                // Pull a chat no matter what: if the window is gone, launch a
                // fresh Freebuff chat in that folder (tmux attach when possible).
                self.poll_live(cx);
                let label = if !h.title.trim().is_empty() {
                    h.title.trim().to_string()
                } else if !h.project.trim().is_empty() {
                    h.project.trim().to_string()
                } else {
                    "Freebuff".to_string()
                };
                let launched = if !h.tmux_session.trim().is_empty() {
                    Command::new("foot")
                        .arg("-D")
                        .arg(&h.cwd)
                        .arg("-e")
                        .arg("tmux")
                        .arg("attach-session")
                        .arg("-t")
                        .arg(&h.tmux_session)
                        .spawn()
                        .is_ok()
                } else {
                    Command::new("foot")
                        .arg("-D")
                        .arg(&h.cwd)
                        .arg("-e")
                        .arg("freebuff")
                        .spawn()
                        .is_ok()
                };
                if launched {
                    self.set_status(
                        format!("Launched Freebuff chat: {label} (previous window was closed)"),
                        false,
                        cx,
                    );
                } else {
                    self.set_status(
                        format!("{e} (could not launch a replacement chat)"),
                        true,
                        cx,
                    );
                }
            }
        }
    }

    fn panel_hud(&mut self, sessions: Vec<HudSession>, cx: &mut Context<Self>) {
        match projects::panel_hud_sessions(&sessions) {
            Ok(msg) => self.set_status(msg, false, cx),
            Err(e) => self.set_status(e, true, cx),
        }
    }

    fn launch_chat(&mut self, path: String, cx: &mut Context<Self>) {
        self.registry.touch(&path);
        // Hand the folder to BuffDeck only when it is running and its helper
        // supports `open-folder`. If the handoff fails (BuffDeck closed or a
        // stale ctl.env), fall back to foot + freebuff so the folder opens.
        self.buffdeck_open = buffdeck_supports_open_folder();
        if self.buffdeck_open {
            if let Some(helper) = buffdeck_helper() {
                let handed_off = Command::new(&helper)
                    .arg("open-folder")
                    .arg(&path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if handed_off {
                    let shown = short_path(&path);
                    self.set_status(format!("Opened {shown} in BuffDeck"), false, cx);
                    return;
                }
            }
        }
        self.spawn_detached(
            "foot",
            vec!["-D".into(), path, "-e".into(), "freebuff".into()],
            cx,
        );
    }

    fn launch_terminal(&mut self, path: String, cx: &mut Context<Self>) {
        self.registry.touch(&path);
        self.spawn_detached("foot", vec!["-D".into(), path], cx);
    }

    fn open_link(&mut self, target: String, cx: &mut Context<Self>) {
        self.spawn_detached("xdg-open", vec![target], cx);
    }

    fn spawn_detached(&mut self, program: &str, args: Vec<String>, cx: &mut Context<Self>) {
        let res = Command::new("setsid")
            .arg("-f")
            .arg(program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let shown = Path::new(program)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(program);
        match res {
            Ok(_) => self.set_status(format!("Launched {shown}"), false, cx),
            Err(e) => self.set_status(format!("Could not run {shown}: {e}"), true, cx),
        }
    }
}

impl Render for ProjMapApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render_start = Instant::now();
        let selected = self.selected.clone();
        let vw = window.viewport_size().width.as_f32();
        let vh = window.viewport_size().height.as_f32();
        // Layout that adapts to the real window size.
        let sidebar_w = if vw < 900.0 {
            208.0
        } else if vw < 1120.0 {
            240.0
        } else {
            280.0
        };
        let side_pad = if vw < 900.0 { 12.0 } else { 16.0 };
        let main_pad = if vw < 900.0 {
            16.0
        } else if vw < 1120.0 {
            20.0
        } else {
            24.0
        };
        let content_w = (vw - sidebar_w - 2.0 * main_pad).max(240.0);
        let stacked = content_w < 640.0;
        let show_big_health = content_w >= 520.0;
        let card_gap = 16.0;
        let grid_cols: usize = if content_w >= 1280.0 {
            4
        } else if content_w >= 930.0 {
            3
        } else if content_w >= 560.0 {
            2
        } else {
            1
        };
        let card_w = ((content_w - card_gap * (grid_cols as f32 - 1.0)) / grid_cols as f32).floor();
        let col_item = move |d: Div| -> Div {
            if stacked {
                div().w_full().min_w_0().child(d)
            } else {
                div().flex().flex_1().min_w_0().child(d)
            }
        };
        let two_col = move |a: Div, b: Div| -> Div {
            let row = div().flex().gap_4();
            let row = if stacked {
                row.flex_col()
            } else {
                row.flex_row()
            };
            row.child(col_item(a)).child(col_item(b))
        };
        let visible = self.visible_indices();
        let palette_results = if self.palette {
            self.palette_indices()
        } else {
            Vec::new()
        };
        let projects = &self.registry.projects;
        let root_short = short_path(&self.registry.root.to_string_lossy());
        let map_short = short_path(&self.registry.map_file.to_string_lossy());
        let desk_dir_short = self.desk_dir_short.clone();
        let avg_health = if projects.is_empty() {
            0
        } else {
            let sum: u32 = projects
                .iter()
                .map(|p| self.stats.get(&p.path).map(|s| s.health).unwrap_or(0))
                .sum();
            (sum as f32 / projects.len() as f32).round() as u32
        };
        let need_count = projects
            .iter()
            .filter(|p| self.stats.get(&p.path).map(needs_hand).unwrap_or(false))
            .count();
        let roll_count = projects
            .iter()
            .filter(|p| {
                self.stats
                    .get(&p.path)
                    .map(|s| s.recent_commits > 0)
                    .unwrap_or(false)
            })
            .count();
        let nav_counts = [
            projects.len(),
            need_count,
            roll_count,
            projects
                .iter()
                .filter(|p| {
                    self.stats
                        .get(&p.path)
                        .map(|s| matches_view(ViewKind::Resting, s))
                        .unwrap_or(false)
                })
                .count(),
        ];

        // ---------- Sidebar ----------
        let mut sidebar = div()
            .id("sidebar")
            .flex()
            .flex_col()
            .w(px(sidebar_w))
            .h_full()
            .flex_none()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(BORDER))
            .p(px(side_pad))
            .gap_3()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_end()
                                    .gap_1()
                                    .h(px(18.))
                                    .child(div().w(px(5.)).h(px(10.)).rounded_sm().bg(rgb(ACCENT)))
                                    .child(div().w(px(5.)).h(px(18.)).rounded_sm().bg(rgb(ORANGE)))
                                    .child(div().w(px(5.)).h(px(13.)).rounded_sm().bg(rgb(PURPLE))),
                            )
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(ACCENT))
                                    .child("PROJMAP"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .truncate()
                            .child(format!("your projects · one map · {root_short}")),
                    ),
            )
            .child({
                let search_text = if self.query.is_empty() && !self.searching {
                    "Search projects…".to_string()
                } else {
                    format!("{}{}", self.query, if self.searching { "|" } else { "" })
                };
                let empty = self.query.is_empty() && !self.searching;
                div()
                    .id("search-box")
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(BG))
                    .border_1()
                    .border_color(rgb(if self.searching { ACCENT } else { BORDER }))
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgb(ACCENT)))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.start_search(window, cx)
                        }),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_xs()
                            .text_color(rgb(if empty { DIM } else { TEXT }))
                            .truncate()
                            .child(search_text),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .flex_none()
                            .child(if self.searching { "Esc" } else { "/" }),
                    )
            })
            .child(
                side_button("new-project-btn", "+ New project", "Ctrl+N", true).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.start_create(window, cx)),
                ),
            )
            .child(side_row("add-folder-btn", "Add folder", "Ctrl+O").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.start_add(window, cx)),
            ))
            .child(side_row("jump-btn", "Quick jump", "Ctrl+K").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.open_palette(window, cx)),
            ))
            .child(div().pt_1().child(label("VIEWS")));

        // Human views instead of a folder tree.
        let views = [
            ViewKind::All,
            ViewKind::NeedsHelp,
            ViewKind::OnRoll,
            ViewKind::Resting,
        ];
        let mut nav = div().flex().flex_col().gap_1();
        for (idx, v) in views.iter().enumerate() {
            let v = *v;
            let active = self.view == v && selected.is_none();
            nav = nav.child(
                div()
                    .id(("nav", idx))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(if active { rgb(SELECTED) } else { rgb(SIDEBAR) })
                    .hover(|s| s.bg(rgb(HOVER)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| this.set_view(v, cx)))
                    .child(
                        div()
                            .size(px(7.))
                            .rounded_full()
                            .flex_none()
                            .bg(rgb(v.color())),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgb(if active { ACCENT } else { TEXT }))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(v.label()),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_xs()
                            .text_color(rgb(DIM))
                            .child(format!("{}", nav_counts[idx])),
                    ),
            );
        }
        sidebar = sidebar
            .child(nav)
            .child(
                side_row("refresh-btn", "Refresh", "Ctrl+R")
                    .mt_1()
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.refresh(cx))),
            )
            .child(
                side_row("help-btn", "Keyboard shortcuts", "?").on_click(cx.listener(
                    |this, _: &ClickEvent, _w, cx| {
                        this.help = true;
                        this.reset_overlays();
                        cx.notify();
                    },
                )),
            );

        sidebar = sidebar.child(div().flex_1()).child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .border_t_1()
                .border_color(rgb(BORDER))
                .pt_3()
                .child(div().text_xs().text_color(rgb(DIM)).child(format!(
                    "{} project{} · avg health {}%",
                    projects.len(),
                    if projects.len() == 1 { "" } else { "s" },
                    avg_health
                )))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(rgb(DIM))
                        .truncate()
                        .child(format!("map: {map_short}")),
                ),
        );

        // ---------- Main ----------
        let mut main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(rgb(BG))
            .p(px(main_pad))
            .gap_4();
        let mut modal: Option<Div> = None;

        if self.creating {
            let input_line = if self.new_name.is_empty() {
                div()
                    .font_family(MONO_FONT)
                    .text_sm()
                    .text_color(rgb(DIM))
                    .child("type a name…")
            } else {
                div()
                    .font_family(MONO_FONT)
                    .text_sm()
                    .text_color(rgb(TEXT))
                    .child(format!("{}|", self.new_name))
            };
            let mut panel = modal_panel(520.0, ACCENT)
                .child(modal_title("New project", "Enter create · Esc cancel"))
                .child(div().text_sm().text_color(rgb(DIM)).child(format!(
                    "Creates {root_short}/<name> with git, README.md, AGENTS.md and TODO.md. The map file updates too."
                )))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(BG))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_sm()
                                .text_color(rgb(DIM))
                                .flex_none()
                                .child(format!("{root_short} /")),
                        )
                        .child(input_line),
                );
            if let Some(err) = self.create_error.clone() {
                panel = panel.child(div().text_sm().text_color(rgb(RED)).child(err));
            }
            let panel = panel
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(action_primary("create-go", "Create").on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.submit_create(cx)),
                        ))
                        .child(action_plain("create-cancel", "Cancel").on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.cancel_create(cx)),
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child("Allowed: letters, digits, '-', '_', '.'"),
                );
            modal = Some(modal_backdrop().child(panel));
        }

        if self.adding {
            let input_line = if self.add_path.is_empty() {
                div()
                    .font_family(MONO_FONT)
                    .text_sm()
                    .text_color(rgb(DIM))
                    .child("type a folder path…")
            } else {
                div()
                    .font_family(MONO_FONT)
                    .text_sm()
                    .text_color(rgb(TEXT))
                    .child(format!("{}|", self.add_path))
            };
            let mut panel = modal_panel(520.0, ACCENT)
                .child(modal_title("Add existing folder", "Enter add · Esc cancel"))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(DIM))
                        .child("Links a folder that already exists into the map. Nothing is moved, copied or changed."),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(BG))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .child(input_line),
                );
            if let Some(err) = self.add_error.clone() {
                panel = panel.child(div().text_sm().text_color(rgb(RED)).child(err));
            }
            let panel = panel
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(action_primary("add-go", "Add to map").on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.submit_add(cx)),
                        ))
                        .child(action_plain("add-cancel", "Cancel").on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.cancel_add(cx)),
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child("Use a full path, or ~/… for a folder in your home."),
                );
            modal = Some(modal_backdrop().child(panel));
        }

        if self.palette {
            let results = palette_results;
            let input_display = if self.palette_query.is_empty() {
                if self.palette_tile {
                    "pick a second project…".to_string()
                } else {
                    "jump to a project…".to_string()
                }
            } else {
                format!("{}|", self.palette_query)
            };
            let mut rows = div().flex().flex_col().gap_1();
            if results.is_empty() {
                rows = rows.child(div().text_sm().text_color(rgb(DIM)).p_2().child(
                    if self.palette_tile {
                        "No other project to show beside this one."
                    } else {
                        "No project matches that jump."
                    },
                ));
            }
            let max_rows = if vh < 620.0 { 4 } else { 7 };
            for (idx, &pi) in results.iter().take(max_rows).enumerate() {
                let p = &self.registry.projects[pi];
                let active = idx == self.palette_idx;
                let sub = match self.stats.get(&p.path) {
                    Some(s) => format!(
                        "{} · {}% health · {}",
                        short_path(&p.path),
                        s.health,
                        status_info(s).0
                    ),
                    None => short_path(&p.path),
                };
                rows = rows.child(
                    div()
                        .id(("pal", idx))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(if active { rgb(SELECTED) } else { rgb(SIDEBAR) })
                        .hover(|s| s.bg(rgb(HOVER)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.palette_idx = idx;
                            this.palette_accept(cx);
                        }))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(if active {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(rgb(if active { ACCENT } else { TEXT }))
                                .flex_none()
                                .child(p.name.clone()),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(DIM))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(sub),
                        )
                        .when(p.visits > 0, |this| {
                            this.child(div().text_xs().text_color(rgb(DIM)).flex_none().child(
                                format!(
                                    "{} open{}",
                                    p.visits,
                                    if p.visits == 1 { "" } else { "s" }
                                ),
                            ))
                        }),
                );
            }
            let panel = modal_panel(640.0, ACCENT)
                .child(modal_title(
                    if self.palette_tile {
                        "Tile 2 projects"
                    } else {
                        "Quick jump"
                    },
                    "Enter open · ↑↓ pick · Esc close",
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(BG))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_sm()
                                .text_color(rgb(if self.palette_query.is_empty() {
                                    DIM
                                } else {
                                    TEXT
                                }))
                                .child(input_display),
                        ),
                )
                .child(rows)
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child(if self.palette_tile {
                            "Shows the chosen project next to this one, side by side."
                        } else {
                            "Sorted by how often and how recently you open each project."
                        }),
                );
            modal = Some(modal_backdrop().child(panel));
        }

        if self.help {
            let rows = [
                ("/", "Search cards (spaces work)"),
                ("Ctrl+K / Ctrl+P", "Quick jump"),
                ("Ctrl+N", "New project"),
                ("Ctrl+O", "Add existing folder"),
                ("Ctrl+R", "Reload projects and the Freebuff list"),
                (
                    "Up / Down / Left / Right",
                    "Move between cards, or pick in quick jump",
                ),
                (
                    "Tab / Shift+Tab",
                    "Move between cards on home; move between buttons on a project page or dialog",
                ),
                (
                    "Enter",
                    "Open details for the highlighted card, create or add",
                ),
                ("Esc", "Back to cards, close, or clear search"),
                ("?", "Show this help"),
            ];
            let mut list = div().flex().flex_col().gap_1();
            for (keys, text) in rows {
                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .py_1()
                        .child(
                            div()
                                .w(px(120.))
                                .flex_none()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(ACCENT))
                                .child(keys),
                        )
                        .child(div().text_sm().text_color(rgb(TEXT)).child(text)),
                );
            }
            let panel = modal_panel(580.0, ACCENT)
                .child(modal_title("Keyboard shortcuts", "Esc or ? closes"))
                .child(list)
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child("Home sorts most worked on first; use the sort pills for Name, Health or Recent. Pinned apps show in a compact grid at the top of the All projects view. Each project page has two tabs. Overview shows a short statistics summary and the full details. Statistics shows visits, opens, chats, messages, tokens, commits, active days, branch, uncommitted state, and first and last seen. Unknown numbers say Not known; nothing is estimated."),
                )
                .child(
                    div()
                        .flex()
                        .child(action_plain("help-close", "Close").on_click(cx.listener(
                            |this, _: &ClickEvent, _w, cx| {
                                this.help = false;
                                cx.notify();
                            },
                        ))),
                );
            modal = Some(modal_backdrop().child(panel));
        }

        if let Some(msg) = self.celebrate.clone() {
            main = main.child(
                div()
                    .flex()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded_lg()
                    .bg(rgb(0x1b2a36))
                    .border_1()
                    .border_color(rgb(ACCENT))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_1()
                            .h(px(16.))
                            .flex_none()
                            .child(div().w(px(4.)).h(px(8.)).rounded_sm().bg(rgb(ACCENT)))
                            .child(div().w(px(4.)).h(px(16.)).rounded_sm().bg(rgb(ORANGE)))
                            .child(div().w(px(4.)).h(px(12.)).rounded_sm().bg(rgb(YELLOW)))
                            .child(div().w(px(4.)).h(px(16.)).rounded_sm().bg(rgb(GREEN)))
                            .child(div().w(px(4.)).h(px(10.)).rounded_sm().bg(rgb(PURPLE))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child(msg),
                    ),
            );
        }

        // Home and each project page keep their own scroll position, so a
        // new page always starts at the top.
        let scroll_key: u64 = match selected.as_deref() {
            None => 0,
            Some(path) => {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                path.hash(&mut h);
                h.finish() | 1
            }
        };
        let mut detail = div()
            .id(("detail-scroll", scroll_key))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_4()
            .overflow_y_scroll()
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _w, cx| {
                if perf_enabled() {
                    this.scroll_at = Some(Instant::now());
                }
                cx.notify();
            }));
        let mut detail_top: Option<Div> = None;

        if let Some(sel) = selected.as_deref() {
            if let Some(p) = projects.iter().find(|p| p.path == sel) {
                let path_str = p.path.clone();
                let name_str = p.name.clone();
                let empty_st = empty_stats();
                let s = self.stats.get(&path_str).unwrap_or(empty_st);
                let moved_to = self.moved_links.get(&path_str).cloned();
                let detail_git = self
                    .detail_git
                    .as_ref()
                    .filter(|(gp, _)| gp == &path_str)
                    .map(|(_, g)| g.clone())
                    .unwrap_or_default();
                let detail_disk = self
                    .detail_disk
                    .as_ref()
                    .filter(|(dp, _, _)| dp == &path_str)
                    .map(|(_, bytes, complete)| (*bytes, *complete));

                let tiled_p = self
                    .tiled
                    .as_deref()
                    .filter(|t| *t != path_str)
                    .and_then(|t| projects.iter().find(|q| q.path == t))
                    .cloned();
                if let Some(tp) = tiled_p {
                    let empty_st = empty_stats();
                    let ts = self.stats.get(&tp.path).unwrap_or(empty_st);
                    let back = div().flex().flex_row().items_center().child(
                        div()
                            .id("back-btn-tile")
                            .text_xs()
                            .text_color(rgb(DIM))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(ACCENT)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                this.set_selection(None, cx)
                            }))
                            .child(format!("← {}", self.view.label())),
                    );
                    let tile_top = if stacked {
                        div().flex().flex_col().items_start().gap_2()
                    } else {
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_3()
                    };
                    detail_top = Some(
                        tile_top
                            .pb_3()
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .child(back)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_3()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(DIM))
                                            .child("Two projects side by side"),
                                    )
                                    .child(action_plain("single-view", "Single view").on_click(
                                        cx.listener(|this, _: &ClickEvent, _w, cx| {
                                            this.tiled = None;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    );
                    let hud0 = hud_sessions_for(&self.hud, &p.path);
                    let hud1 = hud_sessions_for(&self.hud, &tp.path);
                    let tile_row = div().flex().items_start().gap_4().flex_none();
                    let tile_row = if stacked {
                        tile_row.flex_col()
                    } else {
                        tile_row.flex_row()
                    };
                    let mut pane0 =
                        div()
                            .flex()
                            .min_w_0()
                            .child(tile_pane(0, p.clone(), s, hud0, cx));
                    let mut pane1 = div().flex().min_w_0().child(tile_pane(1, tp, ts, hud1, cx));
                    if stacked {
                        pane0 = pane0.w_full();
                        pane1 = pane1.w_full();
                    } else {
                        pane0 = pane0.flex_1();
                        pane1 = pane1.flex_1();
                    }
                    detail = detail.child(tile_row.child(pane0).child(pane1));
                } else {
                    let health_color = rank_color(s.health);
                    let health_parts = health_parts(s.health);
                    let born_line = if s.born_ts > 0 {
                        format!("born {}", relative_time(s.born_ts))
                    } else {
                        "no commits yet".to_string()
                    };

                    // Back link.
                    let back = div().flex().flex_row().items_center().gap_2().child(
                        div()
                            .id("back-btn")
                            .text_xs()
                            .text_color(rgb(DIM))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(ACCENT)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                this.set_selection(None, cx)
                            }))
                            .child(format!("← Back to cards · Esc ({})", self.view.label())),
                    );

                    // Read-only project id and one BuffDeck session line.
                    let mut meta_row = div().flex().flex_row().items_center().gap_3().flex_wrap();
                    let mut has_meta = false;
                    if let Some(id) = self.ids.get(&path_str) {
                        meta_row = meta_row.child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(DIM))
                                .child(format!("project-id {id}")),
                        );
                        has_meta = true;
                    }
                    if let Some(line) = buffdeck_line_for(&self.deck_sessions, &path_str) {
                        meta_row = meta_row.child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(ACCENT))
                                .child(line),
                        );
                        has_meta = true;
                    }
                    if let Some(line) = fbx_line_for(
                        &self.fbx,
                        self.ids.get(&path_str).map(String::as_str),
                        &path_str,
                    ) {
                        meta_row = meta_row.child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(PURPLE))
                                .child(line),
                        );
                        has_meta = true;
                    }

                    // Compact health chip for narrow windows.
                    let health_chip = div()
                        .px_2()
                        .py_1()
                        .rounded_full()
                        .bg(rgb(SELECTED))
                        .font_family(MONO_FONT)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(health_color))
                        .flex_none()
                        .child(format!("{}% health", s.health));

                    // Header row: name, rank, health ring.
                    let header = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .flex_wrap()
                                        .gap_3()
                                        .child(
                                            div()
                                                .text_2xl()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(TEXT))
                                                .min_w_0()
                                                .child(name_str.clone()),
                                        )
                                        .when(!show_big_health, |this| this.child(health_chip)),
                                )
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_sm()
                                        .text_color(rgb(DIM))
                                        .truncate()
                                        .child(path_str.clone()),
                                )
                                .when(has_meta, |this| this.child(meta_row)),
                        )
                        .when(show_big_health, |this| {
                            this.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_3()
                                    .flex_none()
                                    .child(donut(84.0, 10.0, health_parts))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_2xl()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(health_color))
                                                    .child(format!("{}%", s.health)),
                                            )
                                            .child(label("HEALTH"))
                                            .child(div().text_xs().text_color(rgb(DIM)).child(
                                                format!(
                                                    "{} · {}d streak",
                                                    born_line,
                                                    s.best_streak()
                                                ),
                                            )),
                                    ),
                            )
                        });

                    // Stat tiles: 4 across on wide pages, 2 or 1 on narrow ones.
                    let tile_cols: usize = if content_w >= 760.0 {
                        4
                    } else if content_w >= 400.0 {
                        2
                    } else {
                        1
                    };
                    let tile_gap = 12.0;
                    let tile_w = ((content_w - tile_gap * (tile_cols as f32 - 1.0))
                        / tile_cols as f32)
                        .floor()
                        .max(150.0);
                    let tiles = div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(tile_gap))
                        .child(stat_tile(
                            "tile-files",
                            tile_w,
                            human_count(s.files),
                            format!("{} folder{}", s.dirs, if s.dirs == 1 { "" } else { "s" }),
                            "FILES",
                            ACCENT,
                        ))
                        .child(stat_tile(
                            "tile-lines",
                            tile_w,
                            human_count(s.lines),
                            format!(
                                "{} language{}",
                                s.languages.len(),
                                if s.languages.len() == 1 { "" } else { "s" }
                            ),
                            "LINES",
                            GREEN,
                        ))
                        .child(stat_tile(
                            "tile-commits",
                            tile_w,
                            human_count(s.commits),
                            format!("{} in last 14 days", s.recent_commits),
                            "COMMITS",
                            ORANGE,
                        ))
                        .child(stat_tile(
                            "tile-size",
                            tile_w,
                            human_bytes(s.bytes),
                            if s.dirty {
                                "uncommitted changes".into()
                            } else if s.is_repo {
                                "all changes saved".into()
                            } else {
                                "no git repo yet".into()
                            },
                            "DISK SIZE",
                            PURPLE,
                        ));

                    // Language + activity charts.
                    let total_lang = s.language_total();
                    let charts_row = two_col(
                        language_card(
                            &s.languages,
                            format!(
                                "{} counted (skips .git, target, node_modules, binaries)",
                                plural(total_lang, "line")
                            ),
                        ),
                        activity_card(s),
                    );

                    // Structure + TODO card.
                    let tasks = s.todo_done + s.todo_open;
                    let todo_frac = if tasks > 0 {
                        s.todo_done as f32 / tasks as f32
                    } else {
                        0.0
                    };
                    let mut structure_card = card()
                        .child(label_dot(ORANGE, "SETUP FILES"))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .child(pill(
                                    format!("{} README.md", if s.setup.readme { "✓" } else { "✕" }),
                                    s.setup.readme,
                                ))
                                .child(pill(
                                    format!("{} AGENTS.md", if s.setup.agents { "✓" } else { "✕" }),
                                    s.setup.agents,
                                ))
                                .child(pill(
                                    format!("{} TODO.md", if s.setup.todo { "✓" } else { "✕" }),
                                    s.setup.todo,
                                ))
                                .child(pill(
                                    format!("{} .git", if s.setup.git { "✓" } else { "✕" }),
                                    s.setup.git,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(label("TODO PROGRESS"))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(MONO_FONT)
                                                .text_color(rgb(if tasks > 0 && s.todo_open == 0 {
                                                    GREEN
                                                } else {
                                                    DIM
                                                }))
                                                .child(if tasks > 0 {
                                                    format!("{} / {} done", s.todo_done, tasks)
                                                } else {
                                                    "no tasks".into()
                                                }),
                                        ),
                                )
                                .child(progress_track(
                                    todo_frac,
                                    if todo_frac >= 1.0 { GREEN } else { ACCENT },
                                )),
                        );
                    if !s.all_ok && !p.missing {
                        let p_repair = path_str.clone();
                        let n_repair = name_str.clone();
                        structure_card = structure_card.child(
                            action_plain("fix-structure", "Fix structure").on_click(cx.listener(
                                move |this, _: &ClickEvent, _w, cx| {
                                    this.repair(p_repair.clone(), n_repair.clone(), cx)
                                },
                            )),
                        );
                    }

                    // Git + GitHub card.
                    let is_repo = s.is_repo;
                    let git_line = if s.is_repo {
                        format!(
                            "saved on branch {}",
                            if s.branch.is_empty() {
                                "(detached)".to_string()
                            } else {
                                s.branch.clone()
                            }
                        )
                    } else {
                        "not a git repo yet".to_string()
                    };
                    let gh_line = if s.github.is_empty() {
                        "no remote yet".to_string()
                    } else {
                        s.github.clone()
                    };
                    let dirty_badge = if !s.is_repo {
                        pill("no repo".into(), false)
                    } else if s.dirty {
                        pill("uncommitted changes".into(), false)
                    } else {
                        pill("clean".into(), true)
                    };
                    let git_card = card()
                        .child(label_dot(PURPLE, "HISTORY"))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(div().text_sm().text_color(rgb(TEXT)).child(git_line))
                                .child(dirty_badge),
                        )
                        .when(!s.last_commit.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .truncate()
                                    .child(format!("last commit: {}", s.last_commit)),
                            )
                        })
                        .child(label_dot(ACCENT, "GITHUB"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(if s.github.is_empty() { DIM } else { ACCENT }))
                                .child(gh_line),
                        )
                        .when(s.github.is_empty() && !p.missing, |this| {
                            this.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(10.))
                                    .text_color(rgb(DIM))
                                    .child(format!(
                                        "gh repo create {} --private --source=. --push",
                                        name_str
                                    )),
                            )
                        })
                        .when(!is_repo && !p.missing, |this| {
                            let p_git = path_str.clone();
                            let n_git = name_str.clone();
                            this.child(action_plain("init-git", "Make a git repo").on_click(
                                cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.repair(p_git.clone(), n_git.clone(), cx)
                                }),
                            ))
                        })
                        .when(is_repo && s.commits == 0 && !p.missing, |this| {
                            let p_fc = path_str.clone();
                            let n_fc = name_str.clone();
                            this.child(action_plain("first-commit", "Make first commit").on_click(
                                cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.first_commit(p_fc.clone(), n_fc.clone(), cx)
                                }),
                            ))
                        });

                    let info_row = two_col(structure_card, git_card);

                    // Recent commits card.
                    let mut commits_card = card().child(label_dot(YELLOW, "RECENT COMMITS"));
                    if s.recent_log.is_empty() {
                        commits_card = commits_card.child(
                            div()
                                .text_sm()
                                .text_color(rgb(DIM))
                                .child("No commits yet. Make the first one!"),
                        );
                    } else {
                        for c in &s.recent_log {
                            commits_card = commits_card.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(rgb(ACCENT))
                                            .flex_none()
                                            .child(c.short.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(TEXT))
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .child(c.subject.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(DIM))
                                            .flex_none()
                                            .child(relative_time(c.ts)),
                                    ),
                            );
                        }
                    }

                    // Largest files card.
                    let mut files_card = card().child(label_dot(PINK, "LARGEST FILES"));
                    if s.largest_files.is_empty() {
                        files_card = files_card
                            .child(div().text_sm().text_color(rgb(DIM)).child("No files yet."));
                    } else {
                        let max_size = s
                            .largest_files
                            .iter()
                            .map(|f| f.1)
                            .max()
                            .unwrap_or(1)
                            .max(1);
                        for (f_path, f_size) in &s.largest_files {
                            let frac = *f_size as f32 / max_size as f32;
                            files_card = files_card.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_xs()
                                                    .text_color(rgb(TEXT))
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .child(f_path.clone()),
                                            )
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_xs()
                                                    .text_color(rgb(DIM))
                                                    .flex_none()
                                                    .child(human_bytes(*f_size)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(4.))
                                            .rounded_full()
                                            .bg(rgb(BORDER))
                                            .child(
                                                div()
                                                    .h_full()
                                                    .rounded_full()
                                                    .bg(rgb(PINK))
                                                    .w(relative(frac.clamp(0.04, 1.0))),
                                            ),
                                    ),
                            );
                        }
                    }

                    let extra_row = two_col(commits_card, files_card);

                    // Actions.
                    let actions = if p.missing {
                        let rp = path_str.clone();
                        let rn = name_str.clone();
                        div().flex().flex_wrap().gap_2().child(
                            action_plain("missing-remove-top", "Remove from map").on_click(
                                cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.remove_from_map(rp.clone(), rn.clone(), cx)
                                }),
                            ),
                        )
                    } else {
                        let p_chat = path_str.clone();
                        let p_term = path_str.clone();
                        let p_open = path_str.clone();
                        let p_copy = path_str.clone();
                        let p_pin = path_str.clone();
                        let is_pinned = p.pinned;
                        let gh_url = s.github.clone();
                        let gh_btn = if gh_url.is_empty() {
                            action_disabled("open-github", "GitHub")
                        } else {
                            action_plain("open-github", "GitHub").on_click(cx.listener(
                                move |this, _: &ClickEvent, _w, cx| {
                                    this.open_link(gh_url.clone(), cx)
                                },
                            ))
                        };
                        let chat_label = if self.buffdeck_open {
                            "Chat in BuffDeck"
                        } else {
                            "New chat"
                        };
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(action_primary("new-chat", chat_label).on_click(cx.listener(
                                move |this, _: &ClickEvent, _w, cx| {
                                    this.launch_chat(p_chat.clone(), cx)
                                },
                            )))
                            .child(action_plain("open-term", "Terminal").on_click(cx.listener(
                                move |this, _: &ClickEvent, _w, cx| {
                                    this.launch_terminal(p_term.clone(), cx)
                                },
                            )))
                            .child(action_plain("open-folder", "Folder").on_click(cx.listener(
                                move |this, _: &ClickEvent, _w, cx| {
                                    this.open_link(p_open.clone(), cx)
                                },
                            )))
                            .child(action_plain("copy-path", "Copy path").on_click(cx.listener(
                                move |this, _: &ClickEvent, _w, cx| {
                                    this.copy_path(p_copy.clone(), cx)
                                },
                            )))
                            .child(gh_btn)
                            .child(action_plain("tile-btn", "Tile 2").on_click(cx.listener(
                                |this, _: &ClickEvent, window, cx| {
                                    this.open_tile_picker(window, cx)
                                },
                            )))
                            .child(
                                action_plain(
                                    "pin-btn",
                                    if is_pinned { "★ Unpin" } else { "☆ Pin" },
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _w, cx| {
                                        this.toggle_pin(p_pin.clone(), cx)
                                    },
                                )),
                            )
                    };

                    // One quiet human line at the end of the page.
                    let fun = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(YELLOW))
                                .flex_none()
                                .child("★"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(DIM))
                                .child(fun_line(&name_str, s)),
                        );

                    // Fixed top area: back link + actions on one line, then the
                    // title and health ring. The rest of the page scrolls below.
                    detail_top = Some(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap_3()
                            .pb_3()
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .child({
                                // Narrow pages put the back link on its own line.
                                let row = if stacked {
                                    div().flex().flex_col().items_start().gap_2()
                                } else {
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                };
                                let actions_wrap = if stacked {
                                    div().flex().w_full().min_w_0().child(actions)
                                } else {
                                    div().flex().flex_1().min_w_0().justify_end().child(actions)
                                };
                                row.child(div().flex_none().child(back)).child(actions_wrap)
                            })
                            .child(header)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(tab_button(
                                        "tab-overview",
                                        "Overview",
                                        !self.stats_tab,
                                        cx,
                                        |this, cx| {
                                            this.stats_tab = false;
                                            cx.notify();
                                        },
                                    ))
                                    .child(tab_button(
                                        "tab-stats",
                                        "Statistics",
                                        self.stats_tab,
                                        cx,
                                        |this, cx| {
                                            this.stats_tab = true;
                                            cx.notify();
                                        },
                                    )),
                            ),
                    );
                    if self.stats_tab {
                        let token_use = self.tokens.get(&path_str);
                        detail = detail.child(self.stats_view(
                            p,
                            s,
                            token_use,
                            &detail_git,
                            content_w,
                            cx,
                        ));
                    } else {
                        if p.missing {
                            let mut missing_card = card()
                        .flex_none()
                        .border_color(rgb(RED))
                        .child(label_dot(RED, "FOLDER MISSING"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT))
                                .child("This folder is not on disk right now. The map keeps its entry. Bring the folder back and press Ctrl+R, or use Remove from map above."),
                        );
                            if let Some(np) = moved_to.clone() {
                                let p_old = path_str.clone();
                                missing_card = missing_card
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .child(format!(
                                        "Same project id found at {}. Update the path? Nothing on disk moves.",
                                        short_path(&np)
                                    )),
                            )
                            .child(
                                action_primary("missing-update-path", "Update path").on_click(
                                    cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        this.apply_moved_path(p_old.clone(), np.clone(), cx)
                                    }),
                                ),
                            );
                            }
                            detail = detail.child(missing_card);
                        }
                        // Short per-project statistics summary; the Statistics tab has the full detail.
                        let summary_rows =
                            self.stat_summary(p, s, self.tokens.get(&path_str), &detail_git);
                        let mut summary_card = card()
                            .flex_none()
                            .child(label_dot(ACCENT, "STATISTICS · SHORT SUMMARY"))
                            .child(div().text_xs().text_color(rgb(DIM)).child(
                                "Short version. Open the Statistics tab for the full detail.",
                            ));
                        for (k, v, c) in summary_rows.iter().filter(|(k, _, _)| {
                            matches!(
                                *k,
                                "Visits"
                                    | "Chats and messages"
                                    | "Tokens"
                                    | "Commits"
                                    | "Active days"
                                    | "Branch"
                                    | "Uncommitted"
                                    | "Time spent"
                            )
                        }) {
                            summary_card = summary_card.child(detail_row(k, v.clone(), *c));
                        }
                        summary_card = summary_card.child(div().flex().flex_row().gap_2().child(
                            action_plain("open-stats", "Full statistics →").on_click(cx.listener(
                                |this, _: &ClickEvent, _w, cx| {
                                    this.stats_tab = true;
                                    cx.notify();
                                },
                            )),
                        ));

                        // Plain-words details card: the full picture in one place.
                        let mut present: Vec<&str> = Vec::new();
                        let mut missing: Vec<&str> = Vec::new();
                        for (ok, name) in [
                            (s.setup.readme, "README.md"),
                            (s.setup.agents, "AGENTS.md"),
                            (s.setup.todo, "TODO.md"),
                            (s.setup.git, ".git"),
                        ] {
                            if ok {
                                present.push(name);
                            } else {
                                missing.push(name);
                            }
                        }
                        let setup_line = match (present.is_empty(), missing.is_empty()) {
                            (true, true) => "No setup files yet".to_string(),
                            (true, false) => format!("Missing: {}", missing.join(", ")),
                            (false, true) => format!("All present: {}", present.join(", ")),
                            (false, false) => format!(
                                "Present: {} · Missing: {}",
                                present.join(", "),
                                missing.join(", ")
                            ),
                        };
                        let branch_line = if !s.is_repo {
                            "No git repo yet".to_string()
                        } else {
                            let br = if s.branch.is_empty() {
                                "Detached HEAD".to_string()
                            } else {
                                s.branch.clone()
                            };
                            format!(
                                "{} · {} local branch{}",
                                br,
                                s.branches,
                                if s.branches == 1 { "" } else { "es" }
                            )
                        };
                        let upstream_line = if !s.is_repo {
                            "No git repo yet".to_string()
                        } else {
                            ahead_behind_text(
                                detail_git.has_upstream,
                                detail_git.ahead,
                                detail_git.behind,
                            )
                        };
                        let uncommitted_line = if !s.is_repo {
                            "No git repo yet".to_string()
                        } else if detail_git.dirty_files > 0 {
                            format!(
                                "{} uncommitted file{} changed",
                                detail_git.dirty_files,
                                if detail_git.dirty_files == 1 { "" } else { "s" }
                            )
                        } else {
                            "Clean · no uncommitted changes".to_string()
                        };
                        let last_commit_line = if s.last_commit.is_empty() {
                            "No commits yet".to_string()
                        } else {
                            let mut bits = vec![s.last_commit.clone()];
                            if !detail_git.last_commit_date.is_empty() {
                                bits.push(detail_git.last_commit_date.clone());
                            }
                            if detail_git.last_commit_ts > 0 {
                                bits.push(relative_time(detail_git.last_commit_ts));
                            }
                            bits.join(" · ")
                        };
                        let todo_line = if tasks > 0 {
                            format!("{} of {} done · {} open", s.todo_done, tasks, s.todo_open)
                        } else {
                            "No tasks in TODO.md".to_string()
                        };
                        let files_line = format!(
                            "{} file{} · {} folder{} · {} line{}",
                            human_count(s.files),
                            if s.files == 1 { "" } else { "s" },
                            s.dirs,
                            if s.dirs == 1 { "" } else { "s" },
                            human_count(s.lines),
                            if s.lines == 1 { "" } else { "s" }
                        );
                        let lang_line = if s.languages.is_empty() {
                            "No counted languages yet".to_string()
                        } else {
                            s.languages
                                .iter()
                                .take(6)
                                .map(|l| format!("{} {}", l.name, plural(l.lines, "line")))
                                .collect::<Vec<_>>()
                                .join(" · ")
                        };
                        let disk_line = match detail_disk {
                            Some((bytes, complete)) => format!(
                                "{} full folder{}",
                                human_bytes(bytes),
                                if complete {
                                    ""
                                } else {
                                    " (stopped after 250,000 entries)"
                                }
                            ),
                            None => human_bytes(s.bytes),
                        };
                        let live_hud = hud_sessions_for(&self.hud, &path_str);
                        let recent_work_line = format!(
                            "{} and {} in the last 7 days · {} and {} in the last 30 days",
                            plural(s.commits_7d, "commit"),
                            plural(s.active_days_7d, "active day"),
                            plural(s.commits_30d, "commit"),
                            plural(s.active_days_30d, "active day"),
                        );
                        let signal_line = format!(
                            "{} visit{} · opened {} · {} live Freebuff chat{} · {} in 7d",
                            p.visits,
                            if p.visits == 1 { "" } else { "s" },
                            if p.last_opened_unix > 0 {
                                relative_time(p.last_opened_unix)
                            } else {
                                "never".to_string()
                            },
                            live_hud.len(),
                            if live_hud.len() == 1 { "" } else { "s" },
                            plural(s.commits_7d, "commit")
                        );
                        let gh_row = if s.github.is_empty() {
                            detail_row("GitHub link", "No GitHub or web link yet".into(), DIM)
                        } else {
                            let gh_url = s.github.clone();
                            div()
                                .flex()
                                .flex_row()
                                .items_start()
                                .gap_3()
                                .w_full()
                                .child(
                                    div()
                                        .w(px(140.))
                                        .flex_none()
                                        .font_family(MONO_FONT)
                                        .text_xs()
                                        .text_color(rgb(DIM))
                                        .child("GitHub link"),
                                )
                                .child(
                                    div()
                                        .id("detail-gh-link")
                                        .text_sm()
                                        .text_color(rgb(ACCENT))
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(rgb(ACCENT_HOVER)))
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _w, cx| {
                                                this.open_link(gh_url.clone(), cx)
                                            },
                                        ))
                                        .child(s.github.clone()),
                                )
                        };
                        let (token_row, token_row_color) = match self.tokens.get(&path_str) {
                        Some(t) if t.has_tokens() => (
                            format!(
                                "{} tokens (input + output) · {} input ({} cached) · {} output · {} summary call{} in {} chat{} · Freebuff CLI chat logs · summary calls only",
                                human_tokens(t.total()),
                                human_tokens(t.input_tokens),
                                human_tokens(t.cached_input_tokens),
                                human_tokens(t.output_tokens),
                                t.calls,
                                if t.calls == 1 { "" } else { "s" },
                                t.chats,
                                if t.chats == 1 { "" } else { "s" }
                            ),
                            ACCENT,
                        ),
                        _ => (
                            "No token counts in Freebuff CLI logs for this project. Freebuff Desktop stores no token totals. Showing visits, live chats and recent activity instead.".to_string(),
                            DIM,
                        ),
                    };
                        let mut details_card = card()
                            .child(label_dot(ACCENT, "DETAILS · FULL PICTURE"))
                            .child(detail_row("Full path", path_str.clone(), TEXT))
                            .child(detail_row(
                                "Remote",
                                if s.remote.is_empty() {
                                    "No remote yet".to_string()
                                } else {
                                    s.remote.clone()
                                },
                                if s.remote.is_empty() { DIM } else { TEXT },
                            ))
                            .child(gh_row)
                            .child(detail_row("Branch", branch_line, TEXT))
                            .child(detail_row("Upstream", upstream_line, TEXT))
                            .child(detail_row(
                                "Uncommitted",
                                uncommitted_line,
                                if detail_git.dirty_files > 0 {
                                    YELLOW
                                } else {
                                    TEXT
                                },
                            ))
                            .child(detail_row("Last commit", last_commit_line, TEXT))
                            .child(detail_row("Setup files", setup_line, TEXT))
                            .child(detail_row("TODO progress", todo_line, TEXT))
                            .child(detail_row("Recent work", recent_work_line, TEXT))
                            .child(detail_row(
                                "Health score",
                                format!("{} / 100 · see the breakdown below", s.health),
                                rank_color(s.health),
                            ))
                            .child(detail_row("Files and lines", files_line, TEXT))
                            .child(detail_row("Languages", lang_line, TEXT))
                            .child(detail_row("Disk size", disk_line, TEXT))
                            .child(detail_row("Token use", token_row, token_row_color))
                            .child(detail_row("Real signal", signal_line, PURPLE));
                        if let Some(status) = freebuff_desktop_status(&self.desk, &path_str) {
                            details_card =
                                details_card.child(detail_row("Freebuff Desktop", status, PURPLE));
                        }

                        // Health score breakdown: each rule and its points.
                        let parts = health_breakdown(
                            &s.setup,
                            s.has_github,
                            s.commits,
                            s.recent_commits,
                            s.todo_done,
                            s.todo_open,
                            s.readme_bytes,
                        );
                        let mut health_card = card()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(label_dot(GREEN, "HEALTH SCORE DETAILS"))
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(rgb(rank_color(s.health)))
                                            .child(format!("{} / 100 points", s.health)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .child("How the score adds up. Missing items show 0 points."),
                            );
                        for (part_label, points, max) in parts {
                            let (mark, color) = if points == max {
                                ("✓", GREEN)
                            } else if points == 0 {
                                ("✕", DIM)
                            } else {
                                ("•", YELLOW)
                            };
                            health_card = health_card.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(14.))
                                            .flex_none()
                                            .text_xs()
                                            .text_color(rgb(color))
                                            .child(mark),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(TEXT))
                                            .flex_1()
                                            .min_w_0()
                                            .child(part_label.to_string()),
                                    )
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(rgb(color))
                                            .flex_none()
                                            .child(format!("{} / {}", points, max)),
                                    ),
                            );
                        }

                        if !live_hud.is_empty() {
                            let groups = group_hud_sessions(&live_hud);
                            let mut rows = div().flex().flex_col().gap_2().w_full();
                            for (i, g) in groups.iter().enumerate() {
                                rows = rows.child(live_session_row(
                                    "page-live",
                                    i,
                                    g.sessions[0].clone(),
                                    false,
                                    false,
                                    g.sessions.len(),
                                    cx,
                                ));
                            }
                            let live_card = card()
                        .flex_none()
                        .border_color(rgb(ACCENT))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .flex_wrap()
                                .child(label_dot(ACCENT, "FREEBUFF SESSIONS NOW"))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(DIM))
                                        .child(format!(
                                            "{} live in this folder · click a row to bring its window to front",
                                            live_hud.len()
                                        )),
                                )
                                .child(
                                    action_plain("panel-page", "Panel all")
                                        .on_click(cx.listener({
                                            let s = live_hud.clone();
                                            move |this, _: &ClickEvent, _w, cx| this.panel_hud(s.clone(), cx)
                                        })),
                                ),
                        )
                        .child(rows);
                            detail = detail.child(live_card);
                        }
                        detail = detail
                            .child(summary_card.flex_none())
                            .child(details_card.flex_none())
                            .child(tiles.flex_none())
                            .child(charts_row.flex_none())
                            .child(info_row.flex_none())
                            .child(health_card.flex_none())
                            .child(extra_row.flex_none())
                            .child(fun.flex_none());
                    }
                }
            }
        } else {
            // ---------- Card view (human home) ----------
            let title = if self.query.trim().is_empty() {
                self.view.label().to_string()
            } else {
                format!("Search: \"{}\"", self.query.trim())
            };
            let need_word = if need_count == 1 { "needs" } else { "need" };
            let live_suffix = if self.hud.is_empty() {
                String::new()
            } else {
                format!(" · {} live Freebuff", self.hud.len())
            };
            let summary = if self.query.trim().is_empty() {
                format!(
                    "{} project{} under {root_short} · {} {need_word} work · {} active{}",
                    projects.len(),
                    if projects.len() == 1 { "" } else { "s" },
                    need_count,
                    roll_count,
                    live_suffix
                )
            } else {
                format!(
                    "{} of {} project{} match \"{}\".",
                    visible.len(),
                    projects.len(),
                    if projects.len() == 1 { "" } else { "s" },
                    self.query.trim()
                )
            };

            let all_stats: Vec<&ProjectStats> = projects
                .iter()
                .filter_map(|p| self.stats.get(&p.path))
                .collect();
            let total_files: u64 = all_stats.iter().map(|s| s.files).sum();
            let total_lines: u64 = all_stats.iter().map(|s| s.lines).sum();
            let total_commits: u64 = all_stats.iter().map(|s| s.commits).sum();
            let total_bytes: u64 = all_stats.iter().map(|s| s.bytes).sum();
            let now = now_secs();
            let work = work_summary(&all_stats, now);
            let avg_color = rank_color(avg_health);
            let avg_parts = health_parts(avg_health);

            let header = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_2xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(TEXT))
                                        .truncate()
                                        .child(title),
                                )
                                .when(!show_big_health, |this| {
                                    this.child(
                                        div()
                                            .px_2()
                                            .py_1()
                                            .rounded_full()
                                            .bg(rgb(SELECTED))
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(avg_color))
                                            .flex_none()
                                            .child(format!("{}% health", avg_health)),
                                    )
                                }),
                        )
                        .child(div().text_sm().text_color(rgb(DIM)).child(summary))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(DIM))
                                .child(format!(
                                    "{} · {} · {} · {}",
                                    plural(total_files, "file"),
                                    plural(total_lines, "line"),
                                    plural(total_commits, "commit"),
                                    human_bytes(total_bytes)
                                )),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(ACCENT))
                                .child(format!(
                                    "Last 7 days: {} · {} · {} · Last 30 days: {} · {} · {}",
                                    plural(work.commits_7d, "commit"),
                                    plural(work.active_days_7d, "active day"),
                                    plural(work.projects_7d, "project touched"),
                                    plural(work.commits_30d, "commit"),
                                    plural(work.active_days_30d, "active day"),
                                    plural(work.projects_30d, "project touched"),
                                )),
                        )
                        .child({
                            let mut total_tokens = TokenUsage::default();
                            for t in self.tokens.values() {
                                total_tokens.merge(t);
                            }
                            if !total_tokens.has_tokens() {
                                div()
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .child("Token use: no Freebuff CLI chat logs with token counts on this PC. Freebuff Desktop stores no token totals. Showing visits, chats and recent activity instead.")
                            } else {
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(rgb(ACCENT))
                                    .child(format!(
                                        "Token use: {} tokens (input + output) from {} Freebuff CLI summary call{} in {} chat{}. Summary calls only, not all chat use.",
                                        human_tokens(total_tokens.total()),
                                        total_tokens.calls,
                                        if total_tokens.calls == 1 { "" } else { "s" },
                                        total_tokens.chats,
                                        if total_tokens.chats == 1 { "" } else { "s" }
                                    ))
                            }
                        }),
                )
                .when(show_big_health, |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .flex_none()
                            .child(donut(76.0, 9.0, avg_parts))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_2xl()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(avg_color))
                                            .child(format!("{}%", avg_health)),
                                    )
                                    .child(label("AVG HEALTH")),
                            ),
                    )
                });

            // Sort row.
            let mut sort_row = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(label("SORT"));
            for (id, mode) in [
                ("sort-worked", SortMode::MostWorked),
                ("sort-name", SortMode::Name),
                ("sort-health", SortMode::Health),
                ("sort-recent", SortMode::Recent),
            ] {
                let active = self.sort == mode;
                sort_row = sort_row.child(
                    div()
                        .id(id)
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(if active { rgb(SELECTED) } else { rgb(SIDEBAR) })
                        .text_xs()
                        .font_weight(if active {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgb(if active { ACCENT } else { DIM }))
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgb(TEXT)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.sort = mode;
                            cx.notify();
                        }))
                        .child(mode.label()),
                );
            }
            let shown = div()
                .text_xs()
                .text_color(rgb(DIM))
                .child(format!("{} shown", visible.len()));
            sort_row = if content_w < 560.0 {
                sort_row.child(shown)
            } else {
                sort_row.child(div().flex_1()).child(shown)
            };

            // Card grid: columns and card width follow the window size.
            let mut grid = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_start()
                .gap(px(card_gap))
                .w_full();

            if visible.is_empty() {
                let (empty_title, empty_body) = if projects.is_empty() {
                    (
                        "No projects yet".to_string(),
                        "Make your first project. ProjMap adds the folder, git repo, README, AGENTS and TODO in one step.".to_string(),
                    )
                } else if !self.query.trim().is_empty() {
                    (
                        "No matching projects".to_string(),
                        format!(
                            "Nothing matches \"{}\". Try fewer letters or clear the search.",
                            self.query.trim()
                        ),
                    )
                } else {
                    let title = match self.view {
                        ViewKind::All => "No projects yet",
                        ViewKind::NeedsHelp => "Nothing needs work",
                        ViewKind::OnRoll => "No active projects",
                        ViewKind::Resting => "No resting projects",
                    };
                    (title.to_string(), self.view.empty_line().to_string())
                };
                grid = grid.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .w_full()
                        .py_8()
                        .px_4()
                        .rounded_lg()
                        .bg(rgb(CARD))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_end()
                                .gap_2()
                                .h(px(28.))
                                .child(div().w(px(8.)).h(px(14.)).rounded_md().bg(rgb(ACCENT)))
                                .child(div().w(px(8.)).h(px(28.)).rounded_md().bg(rgb(ORANGE)))
                                .child(div().w(px(8.)).h(px(20.)).rounded_md().bg(rgb(PURPLE)))
                                .child(div().w(px(8.)).h(px(10.)).rounded_md().bg(rgb(GREEN))),
                        )
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT))
                                .child(empty_title),
                        )
                        .child(
                            div()
                                .max_w(px(440.))
                                .text_sm()
                                .text_color(rgb(DIM))
                                .child(empty_body),
                        )
                        .when(projects.is_empty(), |this| {
                            this.child(action_primary("empty-new", "+ New Project").on_click(
                                cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.start_create(window, cx)
                                }),
                            ))
                        })
                        .when(
                            !projects.is_empty() && !self.query.trim().is_empty(),
                            |this| {
                                this.child(
                                    action_plain("empty-clear-search", "Clear search").on_click(
                                        cx.listener(|this, _: &ClickEvent, _w, cx| {
                                            this.query.clear();
                                            this.searching = false;
                                            cx.notify();
                                        }),
                                    ),
                                )
                            },
                        )
                        .when(
                            !projects.is_empty()
                                && self.query.trim().is_empty()
                                && self.view != ViewKind::All,
                            |this| {
                                this.child(
                                    action_plain("empty-show-all", "Show all projects").on_click(
                                        cx.listener(|this, _: &ClickEvent, _w, cx| {
                                            this.set_view(ViewKind::All, cx)
                                        }),
                                    ),
                                )
                            },
                        ),
                );
            }

            let card_idx = self.card_idx.min(visible.len().saturating_sub(1));
            let empty_st = empty_stats();
            for (idx, &pi) in visible.iter().enumerate() {
                let p = &projects[pi];
                let highlighted = idx == card_idx;
                let st = self.stats.get(&p.path).unwrap_or(empty_st);
                let (headline, scolor, next_step) = project_status(p.missing, st);
                let hc = rank_color(st.health);
                let parts = health_parts(st.health);
                let click_path = p.path.clone();
                let details_path = p.path.clone();
                let pin_path = p.path.clone();
                let is_pinned = p.pinned;
                let name = p.name.clone();
                let short = short_path(&p.path);
                let live_here = hud_sessions_for(&self.hud, &p.path);
                let live_color = live_here.first().map(hud_status_color).unwrap_or(DIM);
                let live_note = live_here.first().map(|h| {
                    format!(
                        "{} live Freebuff · {}",
                        live_here.len(),
                        hud_status_label(h)
                    )
                });
                let git_state = card_git_state(st);
                let stale = !p.missing && is_stale(st, now);
                let token_use = self.tokens.get(&p.path);
                let chats_known = token_use.is_some_and(|t| t.chats > 0);
                let tokens_known = token_use.is_some_and(|t| t.has_tokens());
                let chats_val = token_use
                    .filter(|t| t.chats > 0)
                    .map(|t| human_count(t.chats))
                    .unwrap_or_else(|| "Not known".to_string());
                let messages_val = token_use
                    .filter(|t| t.chats > 0)
                    .map(|t| human_count(t.messages))
                    .unwrap_or_else(|| "Not known".to_string());
                let tokens_val = token_use
                    .filter(|t| t.has_tokens())
                    .map(|t| human_tokens(t.total()))
                    .unwrap_or_else(|| "Not known".to_string());
                let show_rank = self.sort == SortMode::MostWorked;
                let rank_color_now = if idx == 0 {
                    ACCENT
                } else if idx < 3 {
                    PURPLE
                } else {
                    DIM
                };
                grid = grid.child(
                    div()
                        .id(("card", idx))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .w(px(card_w))
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(if highlighted { CARD_HI } else { CARD }))
                        .border_1()
                        .border_color(rgb(if highlighted { ACCENT } else { BORDER }))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(CARD_HI)).border_color(rgb(0x3a5261)))
                        .shadow_sm()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.set_selection(Some(click_path.clone()), cx)
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap_1()
                                                .min_w_0()
                                                .when(show_rank, |this| {
                                                    this.child(
                                                        div()
                                                            .px_1()
                                                            .py(px(1.))
                                                            .rounded_md()
                                                            .bg(rgb(if idx == 0 {
                                                                ACCENT
                                                            } else if idx < 3 {
                                                                SELECTED
                                                            } else {
                                                                SIDEBAR
                                                            }))
                                                            .font_family(MONO_FONT)
                                                            .text_xs()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(rgb(if idx == 0 {
                                                                BG
                                                            } else {
                                                                rank_color_now
                                                            }))
                                                            .flex_none()
                                                            .child(format!("#{}", idx + 1)),
                                                    )
                                                })
                                                .when(is_pinned, |this| {
                                                    this.child(
                                                        div()
                                                            .text_lg()
                                                            .text_color(rgb(YELLOW))
                                                            .flex_none()
                                                            .child("★"),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xl()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(rgb(TEXT))
                                                        .child(name.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_xs()
                                                .text_color(rgb(DIM))
                                                .truncate()
                                                .child(short),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap_1()
                                        .flex_none()
                                        .child(donut(46.0, 7.0, parts))
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(hc))
                                                .child(format!("{}%", st.health)),
                                        ),
                                ),
                        )
                        .child(status_line(headline, scolor))
                        .child(div().text_xs().text_color(rgb(DIM)).child(next_step))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(ACCENT))
                                .child(git_state),
                        )
                        .when(stale, |this| {
                            this.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(rgb(ORANGE))
                                    .child(format!(
                                        "Stale · last commit {}",
                                        relative_time(st.last_commit_ts)
                                    )),
                            )
                        })
                        .when(!stale && st.last_commit_ts > 0, |this| {
                            this.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .child(format!(
                                        "Last commit {}",
                                        relative_time(st.last_commit_ts)
                                    )),
                            )
                        })
                        .when(live_note.is_some(), |this| {
                            this.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(6.))
                                            .rounded_full()
                                            .flex_none()
                                            .bg(rgb(live_color)),
                                    )
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(rgb(live_color))
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .child(live_note.unwrap_or_default()),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .w_full()
                                .pt_2()
                                .border_t_1()
                                .border_color(rgb(BORDER))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_2()
                                        .w_full()
                                        .child(stat_cell("VISITS", human_count(p.visits), TEXT))
                                        .child(stat_cell(
                                            "CLI CHATS",
                                            chats_val,
                                            if chats_known { GREEN } else { DIM },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_2()
                                        .w_full()
                                        .child(stat_cell(
                                            "CLI MESSAGES",
                                            messages_val,
                                            if chats_known { GREEN } else { DIM },
                                        ))
                                        .child(stat_cell(
                                            "TOKENS",
                                            tokens_val,
                                            if tokens_known { ACCENT } else { DIM },
                                        )),
                                ),
                        )
                        .child(mini_activity(st, 26.))
                        .child({
                            let row = if card_w < 310.0 {
                                div().flex().flex_col().items_start().gap_1().w_full()
                            } else {
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .w_full()
                            };
                            row.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(format!(
                                        "{} · {} · {}",
                                        plural(st.files, "file"),
                                        plural(st.lines, "line"),
                                        plural(st.commits, "commit")
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_1()
                                    .flex_none()
                                    .child(
                                        div()
                                            .id(("card-details", idx))
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible(focus_ring)
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .text_xs()
                                            .flex_none()
                                            .text_color(rgb(ACCENT))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(HOVER)))
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _w, cx| {
                                                    cx.stop_propagation();
                                                    this.set_selection(
                                                        Some(details_path.clone()),
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .child("Details"),
                                    )
                                    .child(
                                        div()
                                            .id(("card-pin", idx))
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible(focus_ring)
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .text_xs()
                                            .flex_none()
                                            .text_color(rgb(if is_pinned { YELLOW } else { DIM }))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(HOVER)).text_color(rgb(ACCENT)))
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _w, cx| {
                                                    cx.stop_propagation();
                                                    this.toggle_pin(pin_path.clone(), cx);
                                                },
                                            ))
                                            .child(if is_pinned { "★ Unpin" } else { "☆ Pin" }),
                                    ),
                            )
                        }),
                );
            }

            let show_pins = self.query.trim().is_empty() && self.view == ViewKind::All;
            let pinned: Vec<&projects::Project> = if show_pins {
                projects.iter().filter(|p| p.pinned).collect()
            } else {
                Vec::new()
            };
            let pinned_count = pinned.len();
            let mut pinned_section = div().flex().flex_col().flex_none().gap_2().w_full();
            if pinned_count > 0 {
                let pin_cols: usize = if content_w >= 1080.0 {
                    3
                } else if content_w >= 760.0 {
                    2
                } else {
                    1
                };
                let pin_gap = 16.0;
                let pin_w =
                    ((content_w - pin_gap * (pin_cols as f32 - 1.0)) / pin_cols as f32).floor();
                let mut rows = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_stretch()
                    .gap(px(pin_gap))
                    .w_full();
                let empty_st = empty_stats();
                for (idx, pp) in pinned.iter().enumerate() {
                    let pst = self.stats.get(&pp.path).unwrap_or(empty_st);
                    let hud = hud_sessions_for(&self.hud, &pp.path);
                    let deck_line = buffdeck_line_for(&self.deck_sessions, &pp.path);
                    let token_use = self.tokens.get(&pp.path);
                    rows = rows.child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(pin_w))
                            .child(pinned_card(idx, pp, pst, hud, deck_line, token_use, cx)),
                    );
                }
                pinned_section = pinned_section
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(label_dot(YELLOW, "PINNED APPS"))
                                    .child(div().text_xs().text_color(rgb(DIM)).child(format!(
                                        "{} / {MAX_PINNED} · detailed status per project",
                                        pinned_count
                                    ))),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .child("Use ☆ Pin on any card to add an app"),
                            ),
                    )
                    .child(rows);
            } else if show_pins {
                pinned_section = pinned_section.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .px_4()
                        .py_3()
                        .rounded_lg()
                        .bg(rgb(CARD))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .child(div().text_sm().text_color(rgb(YELLOW)).flex_none().child("☆"))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT))
                                .flex_none()
                                .child(format!("Pin up to {MAX_PINNED} apps")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(DIM))
                                .flex_1()
                                .min_w_0()
                                .child("Click ☆ Pin on a card or project page. Pinned apps show here with detailed status and whether they are being developed."),
                        ),
                );
            }

            let show_live = !self.hud.is_empty() && self.query.trim().is_empty();
            let mut live_section = div().flex().flex_col().flex_none().gap_2().w_full();
            if show_live {
                let groups = group_hud_sessions(&self.hud);
                let mut rows = div().flex().flex_col().gap_1().w_full();
                for (i, g) in groups.iter().enumerate() {
                    rows = rows.child(live_session_row(
                        "live-row",
                        i,
                        g.sessions[0].clone(),
                        true,
                        false,
                        g.sessions.len(),
                        cx,
                    ));
                }
                let working_now = self.hud.iter().filter(|h| h.status == "working").count();
                let mut note = format!(
                    "{} live Freebuff CLI session{} · read-only from the HUD snapshot · click a row to bring its window to front",
                    self.hud.len(),
                    if self.hud.len() == 1 { "" } else { "s" }
                );
                if working_now > 0 {
                    note.push_str(&format!(" · {working_now} working"));
                }
                let panel_sessions = self.hud.clone();
                live_section = live_section
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .flex_wrap()
                            .child(label_dot(GREEN, "LIVE FREEBUFF"))
                            .child(div().text_xs().text_color(rgb(DIM)).child(note))
                            .child(action_plain("panel-all-home", "Panel all").on_click(
                                cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.panel_hud(panel_sessions.clone(), cx)
                                }),
                            )),
                    )
                    .child(card().flex_none().border_color(rgb(GREEN)).child(rows));
            }
            detail = detail
                .child(header.flex_none())
                .child(pinned_section)
                .when(show_live, |this| this.child(live_section))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap_2()
                        .child(sort_row)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .w_full()
                                .child(label_dot(ACCENT, self.sort.heading()))
                                .when(content_w >= 560.0, |this| {
                                    this.child(div().flex_1()).child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(DIM))
                                            .child("Click a card or press Enter for details"),
                                    )
                                }),
                        )
                        .child(grid),
                );

            // Read-only list of all Freebuff Desktop projects (local folders and cloud projects).
            if !self.desk.is_empty() {
                let local_count = self.desk.iter().filter(|d| d.location == "local").count();
                let cloud_count = self.desk.len() - local_count;
                let show_sizes = !self.desk_sizes.is_empty();
                let total_desk: u64 = self.desk_sizes.values().sum();
                let mut head = div().flex().flex_col().flex_none().gap_2().child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(label_dot(PURPLE, "FREEBUFF DESKTOP"))
                                .child(div().text_xs().text_color(rgb(DIM)).child(format!(
                                    "{} local · {} cloud · read-only",
                                    local_count, cloud_count
                                ))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .when(show_sizes, |this| {
                                    this.child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(rgb(DIM))
                                            .child(format!("{} total", human_bytes(total_desk))),
                                    )
                                })
                                .child(
                                    action_ghost(
                                        "desk-sizes",
                                        if show_sizes {
                                            "Hide sizes"
                                        } else {
                                            "Show sizes"
                                        },
                                    )
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, _w, cx| this.toggle_desk_sizes(cx),
                                    )),
                                ),
                        ),
                );
                let mut rows = div().flex().flex_col().flex_none().gap_1();
                for (idx, d) in self
                    .desk
                    .iter()
                    .filter(|d| d.location == "local")
                    .enumerate()
                {
                    let size_text = match self.desk_sizes.get(&d.path) {
                        Some(b) => human_bytes(*b),
                        None => String::new(),
                    };
                    let in_map = self.registry.projects.iter().any(|p| p.path == d.path);
                    let open_path = d.path.clone();
                    let chat_path = d.path.clone();
                    let copy_path = d.path.clone();
                    let add_map_path = d.path.clone();
                    let add_map_name = d.name.clone();
                    let add_wrap = div();
                    let add_btn = if in_map {
                        add_wrap.child(
                            div()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .text_color(rgb(GREEN))
                                .child("In map"),
                        )
                    } else {
                        add_wrap.child(
                            action_ghost_accent(("desk-add", idx), "Add to map").on_click(
                                cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.add_desk_to_map(
                                        add_map_path.clone(),
                                        add_map_name.clone(),
                                        cx,
                                    )
                                }),
                            ),
                        )
                    };
                    let name_div = div()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT))
                        .child(d.name.clone());
                    let path_div = div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(rgb(DIM))
                        .min_w_0()
                        .truncate()
                        .child(short_path(&d.path));
                    let size_div = div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(rgb(PURPLE))
                        .flex_none()
                        .child(size_text.clone());
                    let open_btn = action_ghost(("desk-open", idx), "Open folder").on_click(
                        cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.open_link(open_path.clone(), cx)
                        }),
                    );
                    let copy_btn = action_ghost(("desk-copy", idx), "Copy path").on_click(
                        cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.copy_path(copy_path.clone(), cx)
                        }),
                    );
                    let chat_btn = action_ghost(("desk-chat", idx), "New chat").on_click(
                        cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.launch_chat(chat_path.clone(), cx)
                        }),
                    );
                    if content_w < 760.0 {
                        // Narrow layout: name, path and actions stack.
                        rows = rows.child(
                            div()
                                .id(("desk-row", idx))
                                .flex()
                                .flex_col()
                                .items_start()
                                .gap_1()
                                .w_full()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(SIDEBAR))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .w_full()
                                        .child(name_div.flex_1().min_w_0())
                                        .when(!size_text.is_empty(), |this| this.child(size_div))
                                        .child(add_btn),
                                )
                                .child(path_div.w_full())
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .flex_wrap()
                                        .gap_1()
                                        .child(open_btn)
                                        .child(copy_btn)
                                        .child(chat_btn),
                                ),
                        );
                    } else {
                        rows = rows.child(
                            div()
                                .id(("desk-row", idx))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .w_full()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(SIDEBAR))
                                .child(name_div.w(px(130.)).flex_none())
                                .child(path_div.flex_1())
                                .when(!size_text.is_empty(), |this| this.child(size_div))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .flex_none()
                                        .gap_1()
                                        .child(open_btn)
                                        .child(copy_btn)
                                        .child(chat_btn)
                                        .child(add_btn),
                                ),
                        );
                    }
                }
                if cloud_count > 0 {
                    let mut cloud_row = div().flex().flex_row().flex_wrap().gap_2().w_full();
                    for (idx, d) in self
                        .desk
                        .iter()
                        .filter(|d| d.location != "local")
                        .enumerate()
                    {
                        cloud_row = cloud_row.child(
                            div()
                                .id(("desk-cloud", idx))
                                .px_2()
                                .py_1()
                                .rounded_full()
                                .bg(rgb(SIDEBAR))
                                .text_xs()
                                .text_color(rgb(DIM))
                                .child(d.name.clone()),
                        );
                    }
                    rows = rows.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .pt_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .child(format!(
                                        "CLOUD · {cloud_count} · code lives on codebuff.com, not on this disk"
                                    )),
                            )
                            .child(cloud_row),
                    );
                }
                head = head
                    .child(rows)
                    .child(div().text_xs().text_color(rgb(DIM)).child(format!(
                        "Read-only list from {desk_dir_short}. ProjMap never moves these folders."
                    )));
                detail = detail.child(card().flex_none().child(head));
            }
        }

        if let Some(top) = detail_top {
            main = main.child(top);
        }
        main = main.child(detail);

        // Fixed-height status line so the page does not jump when it changes.
        let (status_text, status_color) = if self.status.is_empty() {
            (
                "Ready · local map, nothing leaves this machine".to_string(),
                DIM,
            )
        } else {
            (
                self.status.clone(),
                if self.status_bad { RED } else { GREEN },
            )
        };
        main = main.child(
            div()
                .flex_none()
                .h(px(28.))
                .flex()
                .items_center()
                .border_t_1()
                .border_color(rgb(BORDER))
                .text_sm()
                .text_color(rgb(status_color))
                .truncate()
                .child(status_text),
        );

        let mut root = div()
            .id("root")
            .relative()
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_row()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family(UI_FONT)
            .child(sidebar)
            .child(main);
        if let Some(m) = modal {
            root = root.child(m);
        }
        if perf_enabled() {
            let render_ms = render_start.elapsed().as_secs_f64() * 1000.0;
            if !self.first_render_done {
                self.first_render_done = true;
                perf_log(format!(
                    "first_render process_ms={:.1} since_new_ms={:.1} render_ms={:.2}",
                    PROCESS_START
                        .get()
                        .map(|s| s.elapsed().as_secs_f64() * 1000.0)
                        .unwrap_or(0.0),
                    self.started.elapsed().as_secs_f64() * 1000.0,
                    render_ms
                ));
            }
            if let Some(t) = self.key_at.take() {
                perf_log(format!(
                    "key_to_render_ms={:.2} render_ms={:.2}",
                    t.elapsed().as_secs_f64() * 1000.0,
                    render_ms
                ));
            }
            if let Some(t) = self.scroll_at.take() {
                perf_log(format!(
                    "scroll_to_render_ms={:.2} render_ms={:.2}",
                    t.elapsed().as_secs_f64() * 1000.0,
                    render_ms
                ));
            }
        }
        root
    }
}

fn main() {
    let _ = PROCESS_START.set(Instant::now());
    application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1000.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(620.), px(480.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("ProjMap".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| ProjMapApp::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::{ahead_behind_text, card_git_state, card_matches_search};
    use crate::stats::empty_project_stats;

    #[test]
    fn card_search_matches_name_and_path() {
        let q = |s: &str| s.chars().collect::<Vec<char>>();
        let name = "projmap";
        let path = "/home/nick/projects/clients/acme";
        assert!(card_matches_search(&q(""), name, path));
        assert!(card_matches_search(&q("prj"), name, path));
        assert!(card_matches_search(&q("acme"), name, path));
        assert!(card_matches_search(&q("clients"), name, path));
        assert!(!card_matches_search(&q("zzz"), name, path));
    }

    #[test]
    fn card_git_state_shows_branch_ahead_behind_and_changes() {
        let mut s = empty_project_stats();
        assert_eq!(card_git_state(&s), "No git repo yet");
        s.is_repo = true;
        assert_eq!(card_git_state(&s), "No commits yet");
        s.commits = 3;
        s.branch = "main".into();
        assert_eq!(card_git_state(&s), "main");
        s.has_upstream = true;
        s.ahead = 2;
        s.behind = 1;
        s.dirty = true;
        assert_eq!(
            card_git_state(&s),
            "main · 2 ahead · 1 behind · uncommitted changes"
        );
        s.branch.clear();
        s.ahead = 0;
        s.behind = 0;
        s.dirty = false;
        assert_eq!(card_git_state(&s), "detached");
    }

    #[test]
    fn ahead_behind_reads_in_plain_words() {
        assert_eq!(ahead_behind_text(false, 0, 0), "No upstream branch set");
        assert_eq!(ahead_behind_text(true, 0, 0), "Up to date with upstream");
        assert_eq!(ahead_behind_text(true, 1, 0), "1 commit ahead");
        assert_eq!(ahead_behind_text(true, 0, 2), "2 commits behind");
        assert_eq!(
            ahead_behind_text(true, 3, 1),
            "3 commits ahead · 1 commit behind"
        );
    }
}
