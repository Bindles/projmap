//! ProjMap - a light GPUI app for the simple project system:
//! one folder = one project = one git repo, with a local map file in the root.

mod projects;
mod stats;

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;
use projects::{checks, ensure_structure, git_info, Registry};
use stats::{
    fun_line, human_bytes, human_count, lang_color, merge_languages, project_stats, rank_color,
    relative_time, LangSlice, ProjectStats,
};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

const BG: u32 = 0x11131a;
const SIDEBAR: u32 = 0x181b24;
const CARD: u32 = 0x1f2330;
const CARD_HI: u32 = 0x252b3c;
const HOVER: u32 = 0x262b3a;
const BORDER: u32 = 0x2c3140;
const TEXT: u32 = 0xe6e6e6;
const DIM: u32 = 0x8b93a7;
const ACCENT: u32 = 0x5cc8c8;
const ACCENT_HOVER: u32 = 0x7fdada;
const SELECTED: u32 = 0x22383d;
const GREEN: u32 = 0x7bd88f;
const YELLOW: u32 = 0xf2c14e;
const ORANGE: u32 = 0xe8833a;
const PURPLE: u32 = 0xb48ef0;
const PINK: u32 = 0xf06292;
const RED: u32 = 0xe06c75;
const UI_FONT: &str = "Adwaita Sans";
const MONO_FONT: &str = "Adwaita Mono";

#[derive(Clone, Copy, PartialEq)]
enum SortMode {
    Name,
    Health,
    Recent,
}

impl SortMode {
    fn label(self) -> &'static str {
        match self {
            SortMode::Name => "Name",
            SortMode::Health => "Health",
            SortMode::Recent => "Recent",
        }
    }
    fn next(self) -> Self {
        match self {
            SortMode::Name => SortMode::Health,
            SortMode::Health => SortMode::Recent,
            SortMode::Recent => SortMode::Name,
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

fn label(text: &'static str) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(DIM))
        .child(text)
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

fn action_primary(id: &'static str, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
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

fn action_plain(id: &'static str, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(BORDER))
        .text_color(rgb(TEXT))
        .text_sm()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(HOVER)))
        .active(|s| s.opacity(0.82))
        .child(text)
}

fn action_disabled(id: &'static str, text: &'static str) -> Stateful<Div> {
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

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(BORDER))
}

fn stat_tile(
    id: &'static str,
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
        .flex_1()
        .min_w_0()
        .p_4()
        .rounded_lg()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(BORDER))
        .hover(|s| s.border_color(rgb(color)).bg(rgb(CARD_HI)))
        .child(div().w(px(24.)).h(px(3.)).rounded_full().bg(rgb(color)))
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT))
                .truncate()
                .child(value),
        )
        .child(div().text_xs().text_color(rgb(DIM)).truncate().child(sub))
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

fn rank_badge(rank: &str, health: u32) -> Div {
    let c = rank_color(health);
    div()
        .px_2()
        .py_1()
        .rounded_full()
        .bg(rgb(CARD_HI))
        .border_1()
        .border_color(rgb(c))
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(c))
        .flex_none()
        .child(rank.to_string())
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
                        .w(px(54.))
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
                .child(donut(132.0, 30.0, parts))
                .child(legend),
        )
        .child(div().text_xs().text_color(rgb(DIM)).child(caption))
}

fn activity_card(s: &ProjectStats) -> Div {
    let max_day = s.activity.iter().map(|d| d.count).max().unwrap_or(0).max(1);
    let mut bars = div().flex().flex_row().items_end().gap_1().h(px(110.)).w_full();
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
                        .child(day.label),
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
                        .child(format!("{} commits", s.recent_commits)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child(format!(
                            "{} total · {} branch{}",
                            s.commits,
                            s.branches,
                            if s.branches == 1 { "" } else { "es" }
                        )),
                ),
        )
        .child(bars)
        .child(
            div()
                .text_xs()
                .text_color(rgb(DIM))
                .child(format!(
                    "Best streak: {} day{} · {}",
                    s.best_streak(),
                    if s.best_streak() == 1 { "" } else { "s" },
                    if s.recent_commits > 0 {
                        "Keep the green bars coming!"
                    } else {
                        "No commits in 2 weeks. Time to code?"
                    }
                )),
        )
}

fn sparkline(s: &ProjectStats) -> Div {
    let last7: Vec<u64> = s.activity.iter().rev().take(7).rev().map(|d| d.count).collect();
    let max = last7.iter().copied().max().unwrap_or(0).max(1);
    let mut row = div().flex().flex_row().items_end().gap(px(2.)).h(px(14.));
    for c in last7 {
        let h = if c == 0 {
            2.0
        } else {
            4.0 + 10.0 * c as f32 / max as f32
        };
        row = row.child(
            div()
                .w(px(3.))
                .h(px(h))
                .rounded_sm()
                .bg(rgb(if c > 0 { ACCENT } else { BORDER })),
        );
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

struct ProjMapApp {
    registry: Registry,
    selected: Option<String>,
    stats: HashMap<String, ProjectStats>,
    creating: bool,
    new_name: String,
    searching: bool,
    query: String,
    sort: SortMode,
    celebrate: Option<String>,
    focus_handle: FocusHandle,
    status: String,
    status_bad: bool,
}

impl ProjMapApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let registry = Registry::load();
        let mut stats = HashMap::new();
        for p in &registry.projects {
            stats.insert(p.path.clone(), project_stats(Path::new(&p.path)));
        }
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            registry,
            selected: None,
            stats,
            creating: false,
            new_name: String::new(),
            searching: false,
            query: String::new(),
            sort: SortMode::Name,
            celebrate: None,
            focus_handle,
            status: String::new(),
            status_bad: false,
        }
    }

    fn set_status(&mut self, msg: String, bad: bool, cx: &mut Context<Self>) {
        self.status = msg;
        self.status_bad = bad;
        cx.notify();
    }

    fn refresh_stats(&mut self, path: &str) {
        self.stats
            .insert(path.to_string(), project_stats(Path::new(path)));
    }

    fn recompute_stats(&mut self) {
        self.stats.clear();
        for p in &self.registry.projects {
            self.stats
                .insert(p.path.clone(), project_stats(Path::new(&p.path)));
        }
    }

    fn visible_projects(&self) -> Vec<projects::Project> {
        let q = self.query.trim().to_lowercase();
        let mut list: Vec<projects::Project> = self
            .registry
            .projects
            .iter()
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
            .cloned()
            .collect();
        match self.sort {
            SortMode::Name => {
                list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }
            SortMode::Health => list.sort_by(|a, b| {
                let ha = self.stats.get(&a.path).map(|s| s.health).unwrap_or(0);
                let hb = self.stats.get(&b.path).map(|s| s.health).unwrap_or(0);
                hb.cmp(&ha)
                    .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
            SortMode::Recent => list.sort_by(|a, b| {
                let ta = self.stats.get(&a.path).map(|s| s.last_ts).unwrap_or(0);
                let tb = self.stats.get(&b.path).map(|s| s.last_ts).unwrap_or(0);
                tb.cmp(&ta)
                    .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
        }
        list
    }

    fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.creating = true;
        self.searching = false;
        self.new_name.clear();
        self.celebrate = None;
        self.status.clear();
        self.status_bad = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn cancel_create(&mut self, cx: &mut Context<Self>) {
        self.creating = false;
        self.new_name.clear();
        cx.notify();
    }

    fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = true;
        self.creating = false;
        self.celebrate = None;
        self.status.clear();
        self.status_bad = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn set_selection(&mut self, target: Option<String>, cx: &mut Context<Self>) {
        if let Some(p) = &target {
            self.refresh_stats(p);
        }
        self.selected = target;
        self.creating = false;
        self.searching = false;
        self.celebrate = None;
        self.status.clear();
        self.status_bad = false;
        cx.notify();
    }

    fn move_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        let visible = self.visible_projects();
        let mut order: Vec<Option<String>> = vec![None];
        order.extend(visible.iter().map(|p| Some(p.path.clone())));
        let cur = order
            .iter()
            .position(|o| *o == self.selected)
            .unwrap_or(0) as i32;
        let next = (cur + delta).clamp(0, order.len() as i32 - 1) as usize;
        if next as i32 != cur {
            let target = order[next].clone();
            self.set_selection(target, cx);
        }
    }

    fn submit_create(&mut self, cx: &mut Context<Self>) {
        match self.registry.create_project(&self.new_name) {
            Ok(p) => {
                let root = self.registry.root.clone();
                self.registry = Registry::load_from(root);
                self.selected = Some(p.path.clone());
                self.refresh_stats(&p.path);
                self.creating = false;
                self.searching = false;
                self.new_name.clear();
                self.query.clear();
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
            Err(e) => self.set_status(e, true, cx),
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        if mods.control && !mods.shift && !mods.alt {
            match key {
                "n" => {
                    self.start_create(window, cx);
                    return;
                }
                "r" => {
                    self.refresh(cx);
                    return;
                }
                _ => {}
            }
        }
        if self.searching {
            match key {
                "escape" => {
                    self.searching = false;
                    self.query.clear();
                    cx.notify();
                }
                "enter" => {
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
                            if (c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                                && self.query.len() < 32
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
        if self.creating {
            match key {
                "escape" => {
                    self.cancel_create(cx);
                }
                "enter" => {
                    self.submit_create(cx);
                }
                "backspace" => {
                    if self.new_name.pop().is_some() {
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
                            cx.notify();
                        }
                    }
                }
            }
            return;
        }
        match key {
            "escape" => {
                if !self.query.is_empty() {
                    self.query.clear();
                    cx.notify();
                }
            }
            "up" => self.move_selection(-1, cx),
            "down" => self.move_selection(1, cx),
            _ => {
                if !mods.control && !mods.alt && !mods.platform {
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        if ch == "/" {
                            self.start_search(window, cx);
                        }
                    }
                }
            }
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let root = self.registry.root.clone();
        self.registry = Registry::load_from(root);
        self.recompute_stats();
        if let Some(sel) = &self.selected {
            if !self.registry.projects.iter().any(|p| &p.path == sel) {
                self.selected = None;
            }
        }
        self.celebrate = None;
        let count = self.registry.projects.len();
        self.set_status(
            format!(
                "Map refreshed · {count} project{}",
                if count == 1 { "" } else { "s" }
            ),
            false,
            cx,
        );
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

    fn launch_chat(&mut self, path: String, cx: &mut Context<Self>) {
        self.spawn_detached(
            "foot",
            vec!["-D".into(), path, "-e".into(), "freebuff".into()],
            cx,
        );
    }

    fn launch_terminal(&mut self, path: String, cx: &mut Context<Self>) {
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
        match res {
            Ok(_) => self.set_status(format!("Launched {program}"), false, cx),
            Err(e) => self.set_status(format!("Could not run {program}: {e}"), true, cx),
        }
    }
}

impl Render for ProjMapApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected.clone();
        let projects = self.registry.projects.clone();
        let root_short = short_path(&self.registry.root.to_string_lossy());
        let map_short = short_path(&self.registry.map_file.to_string_lossy());

        // Make sure stats exist for every project in the map.
        let missing: Vec<String> = projects
            .iter()
            .map(|p| p.path.clone())
            .filter(|p| !self.stats.contains_key(p))
            .collect();
        for p in missing {
            self.refresh_stats(&p);
        }

        let visible = self.visible_projects();
        let avg_health = if projects.is_empty() {
            0
        } else {
            let sum: u32 = projects
                .iter()
                .map(|p| self.stats.get(&p.path).map(|s| s.health).unwrap_or(0))
                .sum();
            (sum as f32 / projects.len() as f32).round() as u32
        };

        // ---------- Sidebar ----------
        let mut sidebar = div()
            .flex()
            .flex_col()
            .w(px(310.))
            .h_full()
            .flex_none()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(BORDER))
            .p_4()
            .gap_3()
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
            .child(
                div()
                    .id("new-project-btn")
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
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
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.start_create(window, cx)
                    }))
                    .child("+ New Project"),
            )
            .child(
                {
                    let search_text = if self.query.is_empty() && !self.searching {
                        "Search projects…".to_string()
                    } else {
                        format!(
                            "{}{}",
                            self.query,
                            if self.searching { "|" } else { "" }
                        )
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
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.start_search(window, cx)
                        }))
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
                                .child(if self.query.is_empty() { "/" } else { "Esc" }),
                        )
                },
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("refresh-btn")
                            .text_xs()
                            .text_color(rgb(DIM))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(ACCENT)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.refresh(cx)))
                            .child("Refresh from disk"),
                    )
                    .child(
                        div()
                            .id("sort-btn")
                            .text_xs()
                            .text_color(rgb(DIM))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(ACCENT)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                                this.sort = this.sort.next();
                                cx.notify();
                            }))
                            .child(format!("Sort: {}", self.sort.label())),
                    ),
            );

        let mut list = div()
            .id("project-list")
            .flex()
            .flex_col()
            .gap_1()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();

        // Overview item.
        let overview_sel = selected.is_none();
        list = list.child(
            div()
                .id("nav-overview")
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .bg(if overview_sel { rgb(SELECTED) } else { rgb(SIDEBAR) })
                .hover(|s| s.bg(rgb(HOVER)))
                .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| {
                    this.set_selection(None, cx)
                }))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(2.))
                        .h(px(12.))
                        .flex_none()
                        .child(div().w(px(3.)).h(px(6.)).rounded_sm().bg(rgb(ACCENT)))
                        .child(div().w(px(3.)).h(px(12.)).rounded_sm().bg(rgb(ORANGE)))
                        .child(div().w(px(3.)).h(px(9.)).rounded_sm().bg(rgb(PURPLE)))
                        .child(div().w(px(3.)).h(px(4.)).rounded_sm().bg(rgb(GREEN))),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if overview_sel { ACCENT } else { TEXT }))
                        .child("Overview"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_xs()
                        .font_family(MONO_FONT)
                        .text_color(rgb(DIM))
                        .child(format!("{}", projects.len())),
                ),
        );

        list = list.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_2()
                .pt_2()
                .child(label("PROJECTS"))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child(if self.query.is_empty() {
                            "↑↓ move".to_string()
                        } else {
                            format!("{} of {}", visible.len(), projects.len())
                        }),
                ),
        );

        if projects.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(DIM))
                    .p_2()
                    .child("No projects yet. Click '+ New Project' to make the first one."),
            );
        } else if visible.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(DIM))
                    .p_2()
                    .child(format!("No projects match \"{}\".", self.query)),
            );
        }

        for (idx, p) in visible.iter().enumerate() {
            let is_sel = selected.as_deref() == Some(p.path.as_str());
            let info = git_info(Path::new(&p.path));
            let chk = checks(Path::new(&p.path));
            let branch = if info.branch.is_empty() {
                "detached".to_string()
            } else {
                info.branch.clone()
            };
            let sub = if !info.is_repo {
                "not a git repo".to_string()
            } else if info.github.is_empty() {
                format!("git · {branch}")
            } else {
                format!("git · {branch} · GitHub")
            };
            let dot_color = if !info.is_repo || !chk.all_ok() {
                RED
            } else if !info.github.is_empty() {
                GREEN
            } else {
                YELLOW
            };
            let click_path = p.path.clone();
            let empty_stats = ProjectStats {
                files: 0,
                dirs: 0,
                bytes: 0,
                lines: 0,
                languages: vec![],
                commits: 0,
                dirty: false,
                activity: vec![],
                recent_commits: 0,
                todo_done: 0,
                todo_open: 0,
                health: 0,
                rank: "",
                is_repo: false,
                branches: 0,
                born_ts: 0,
                last_ts: 0,
                recent_log: vec![],
                largest_files: vec![],
            };
            let st = self.stats.get(&p.path).unwrap_or(&empty_stats);
            let health = st.health;

            let mut item = div()
                .id(("proj", idx))
                .flex()
                .flex_row()
                .items_start()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .bg(if is_sel { rgb(SELECTED) } else { rgb(SIDEBAR) })
                .hover(|s| s.bg(rgb(HOVER)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.set_selection(Some(click_path.clone()), cx)
                }))
                .child(
                    div()
                        .mt(px(5.))
                        .size(px(7.))
                        .rounded_full()
                        .flex_none()
                        .bg(rgb(dot_color)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(if is_sel { ACCENT } else { TEXT }))
                                .truncate()
                                .child(p.name.clone()),
                        )
                        .child(div().text_xs().text_color(rgb(DIM)).truncate().child(sub)),
                );
            if !st.activity.is_empty() {
                let spark = sparkline(st);
                item = item.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap_1()
                        .flex_none()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(rank_color(health)))
                                .child(format!("{}%", health)),
                        )
                        .child(spark),
                );
            }
            list = list.child(item);
        }

        sidebar = sidebar.child(list).child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .border_t_1()
                .border_color(rgb(BORDER))
                .pt_3()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child(format!(
                            "{} project{} · avg health {}%",
                            projects.len(),
                            if projects.len() == 1 { "" } else { "s" },
                            avg_health
                        )),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(rgb(DIM))
                        .truncate()
                        .child(format!("map: {map_short}")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child("local file, not tied to an account"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child("/ search · Ctrl+N new · Ctrl+R refresh"),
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
            .p_6()
            .gap_4();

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
            main = main.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .rounded_lg()
                    .bg(rgb(CARD))
                    .border_1()
                    .border_color(rgb(ACCENT))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("New project"),
                    )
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
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(action_primary("create-go", "Create (Enter)").on_click(
                                cx.listener(|this, _: &ClickEvent, _w, cx| this.submit_create(cx)),
                            ))
                            .child(action_plain("create-cancel", "Cancel (Esc)").on_click(
                                cx.listener(|this, _: &ClickEvent, _w, cx| {
                                    this.cancel_create(cx)
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .child("Allowed: letters, digits, '-', '_', '.'"),
                    ),
            );
        }

        if let Some(msg) = self.celebrate.clone() {
            main = main.child(
                div()
                    .flex()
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

        let mut detail = div()
            .id("detail-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_4()
            .overflow_y_scroll();

        if let Some(sel) = selected.as_deref() {
            if let Some(p) = projects.iter().find(|p| p.path == sel) {
                let path = Path::new(&p.path);
                let info = git_info(path);
                let chk = checks(path);
                let path_str = p.path.clone();
                let name_str = p.name.clone();
                let s = self
                    .stats
                    .get(&path_str)
                    .cloned()
                    .unwrap_or_else(|| project_stats(path));

                let health_color = rank_color(s.health);
                let health_parts = vec![
                    (health_color, s.health as f32 / 100.0),
                    (BORDER, 1.0 - s.health as f32 / 100.0),
                ];
                let born_line = if s.born_ts > 0 {
                    format!("born {}", relative_time(s.born_ts))
                } else {
                    "no commits yet".to_string()
                };

                // Header row: name, rank, health ring.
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
                                    .child(
                                        div()
                                            .text_2xl()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(TEXT))
                                            .truncate()
                                            .child(name_str.clone()),
                                    )
                                    .child(rank_badge(s.rank, s.health)),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_sm()
                                    .text_color(rgb(DIM))
                                    .truncate()
                                    .child(path_str.clone()),
                            ),
                    )
                    .child(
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
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(DIM))
                                            .child(format!(
                                                "{} · {}d streak",
                                                born_line,
                                                s.best_streak()
                                            )),
                                    ),
                            ),
                    );

                // Stat tiles.
                let tiles = div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(stat_tile(
                        "tile-files",
                        human_count(s.files),
                        format!(
                            "{} folder{}",
                            s.dirs,
                            if s.dirs == 1 { "" } else { "s" }
                        ),
                        "FILES",
                        ACCENT,
                    ))
                    .child(stat_tile(
                        "tile-lines",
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
                        human_count(s.commits),
                        format!("{} in last 14 days", s.recent_commits),
                        "COMMITS",
                        ORANGE,
                    ))
                    .child(stat_tile(
                        "tile-size",
                        human_bytes(s.bytes),
                        if s.dirty {
                            "uncommitted changes".into()
                        } else if s.is_repo {
                            "working tree clean".into()
                        } else {
                            "no git repo yet".into()
                        },
                        "DISK SIZE",
                        PURPLE,
                    ));

                // Language + activity charts.
                let total_lang = s.language_total();
                let charts_row = div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .child(language_card(
                                &s.languages,
                                format!(
                                    "{} lines counted (skips .git, target, node_modules, binaries)",
                                    human_count(total_lang)
                                ),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .child(activity_card(&s)),
                    );

                // Structure + TODO card.
                let tasks = s.todo_done + s.todo_open;
                let todo_frac = if tasks > 0 {
                    s.todo_done as f32 / tasks as f32
                } else {
                    0.0
                };
                let mut structure_card = card()
                    .child(label_dot(ORANGE, "STRUCTURE"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(pill(
                                format!("{} README.md", if chk.readme { "✓" } else { "✕" }),
                                chk.readme,
                            ))
                            .child(pill(
                                format!("{} AGENTS.md", if chk.agents { "✓" } else { "✕" }),
                                chk.agents,
                            ))
                            .child(pill(
                                format!("{} TODO.md", if chk.todo { "✓" } else { "✕" }),
                                chk.todo,
                            ))
                            .child(pill(
                                format!("{} .git", if chk.git { "✓" } else { "✕" }),
                                chk.git,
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
                if !chk.all_ok() {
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
                let git_line = if info.is_repo {
                    format!(
                        "branch {}",
                        if info.branch.is_empty() {
                            "(detached)".to_string()
                        } else {
                            info.branch.clone()
                        }
                    )
                } else {
                    "not a git repo yet".to_string()
                };
                let gh_line = if info.github.is_empty() {
                    format!(
                        "no remote yet — run in the folder: gh repo create {} --private --source=. --push",
                        name_str
                    )
                } else {
                    info.github.clone()
                };
                let dirty_badge = if !info.is_repo {
                    pill("no repo".into(), false)
                } else if s.dirty {
                    pill("uncommitted changes".into(), false)
                } else {
                    pill("clean".into(), true)
                };
                let git_card = card()
                    .child(label_dot(PURPLE, "GIT"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(rgb(TEXT)).child(git_line))
                            .child(dirty_badge),
                    )
                    .when(!info.last_commit.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(rgb(DIM))
                                .truncate()
                                .child(format!("last commit: {}", info.last_commit)),
                        )
                    })
                    .child(label_dot(ACCENT, "GITHUB"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(if info.github.is_empty() { DIM } else { ACCENT }))
                            .child(gh_line),
                    );

                let info_row = div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .child(div().flex().flex_1().min_w_0().child(structure_card))
                    .child(div().flex().flex_1().min_w_0().child(git_card));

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
                    files_card = files_card.child(
                        div()
                            .text_sm()
                            .text_color(rgb(DIM))
                            .child("No files yet."),
                    );
                } else {
                    let max_size = s.largest_files.iter().map(|f| f.1).max().unwrap_or(1).max(1);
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

                let extra_row = div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .child(div().flex().flex_1().min_w_0().child(commits_card))
                    .child(div().flex().flex_1().min_w_0().child(files_card));

                // Actions.
                let p_chat = path_str.clone();
                let p_term = path_str.clone();
                let p_open = path_str.clone();
                let gh_url = info.github.clone();
                let gh_btn = if gh_url.is_empty() {
                    action_disabled("open-github", "Open GitHub")
                } else {
                    action_plain("open-github", "Open GitHub").on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| this.open_link(gh_url.clone(), cx),
                    ))
                };
                let actions = div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        action_primary("new-chat", "New Freebuff chat").on_click(cx.listener(
                            move |this, _: &ClickEvent, _w, cx| {
                                this.launch_chat(p_chat.clone(), cx)
                            },
                        )),
                    )
                    .child(
                        action_plain("open-term", "Terminal here").on_click(cx.listener(
                            move |this, _: &ClickEvent, _w, cx| {
                                this.launch_terminal(p_term.clone(), cx)
                            },
                        )),
                    )
                    .child(
                        action_plain("open-folder", "Open folder").on_click(cx.listener(
                            move |this, _: &ClickEvent, _w, cx| this.open_link(p_open.clone(), cx),
                        )),
                    )
                    .child(gh_btn);

                // Fun line.
                let fun = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(CARD))
                    .border_1()
                    .border_color(rgb(BORDER))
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
                            .text_color(rgb(TEXT))
                            .child(fun_line(&name_str, &s)),
                    );

                detail = detail
                    .child(header)
                    .child(tiles)
                    .child(charts_row)
                    .child(info_row)
                    .child(extra_row)
                    .child(actions)
                    .child(fun)
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .child("Folder path, git branch and GitHub link are read fresh from disk each time. Stats update on select and refresh."),
                    );
            }
        } else if projects.is_empty() {
            // Overview with no projects yet.
            detail = detail.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_end()
                            .gap_2()
                            .h(px(34.))
                            .child(div().w(px(10.)).h(px(18.)).rounded_md().bg(rgb(ACCENT)))
                            .child(div().w(px(10.)).h(px(34.)).rounded_md().bg(rgb(ORANGE)))
                            .child(div().w(px(10.)).h(px(26.)).rounded_md().bg(rgb(PURPLE)))
                            .child(div().w(px(10.)).h(px(14.)).rounded_md().bg(rgb(GREEN))),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("Welcome to ProjMap"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(DIM))
                            .child("No projects yet. Make the first one and watch the charts light up."),
                    )
                    .child(
                        action_primary("empty-new", "+ New Project").on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.start_create(window, cx),
                        )),
                    ),
            );
        } else {
            // Overview dashboard for all projects.
            let all_stats: Vec<&ProjectStats> = projects
                .iter()
                .filter_map(|p| self.stats.get(&p.path))
                .collect();
            let total_files: u64 = all_stats.iter().map(|s| s.files).sum();
            let total_lines: u64 = all_stats.iter().map(|s| s.lines).sum();
            let total_commits: u64 = all_stats.iter().map(|s| s.commits).sum();
            let total_bytes: u64 = all_stats.iter().map(|s| s.bytes).sum();
            let merged = merge_languages(all_stats.iter().copied());
            let fleet_line = if avg_health >= 75 {
                "The fleet is in great shape. Ship something today!"
            } else if avg_health >= 50 {
                "Solid progress. A commit or two will push the fleet higher."
            } else {
                "The fleet needs some love. Fix structure or add a GitHub link."
            };
            let avg_color = rank_color(avg_health);
            let avg_parts = vec![
                (avg_color, avg_health as f32 / 100.0),
                (BORDER, 1.0 - avg_health as f32 / 100.0),
            ];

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
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT))
                                .child("Project Overview"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(DIM))
                                .child(format!(
                                    "{} project{} under {} · {}",
                                    projects.len(),
                                    if projects.len() == 1 { "" } else { "s" },
                                    root_short,
                                    fleet_line
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .flex_none()
                        .child(donut(84.0, 10.0, avg_parts))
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
                                .child(label("AVG HEALTH"))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(DIM))
                                        .child(format!("{} files · {} commits", human_count(total_files), human_count(total_commits))),
                                ),
                        ),
                );

            let tiles = div()
                .flex()
                .flex_row()
                .gap_3()
                .child(stat_tile(
                    "ov-projects",
                    projects.len().to_string(),
                    "in the map".into(),
                    "PROJECTS",
                    ACCENT,
                ))
                .child(stat_tile(
                    "ov-lines",
                    human_count(total_lines),
                    format!("{} language{}", merged.len(), if merged.len() == 1 { "" } else { "s" }),
                    "LINES",
                    GREEN,
                ))
                .child(stat_tile(
                    "ov-commits",
                    human_count(total_commits),
                    "across all repos".into(),
                    "COMMITS",
                    ORANGE,
                ))
                .child(stat_tile(
                    "ov-size",
                    human_bytes(total_bytes),
                    format!("{} files", human_count(total_files)),
                    "TOTAL SIZE",
                    PURPLE,
                ));

            // Project size bars.
            let mut sizes: Vec<(String, String, u64, u32)> = projects
                .iter()
                .map(|p| {
                    let st = self.stats.get(&p.path);
                    (
                        p.name.clone(),
                        p.path.clone(),
                        st.map(|s| s.lines).unwrap_or(0),
                        st.map(|s| s.health).unwrap_or(0),
                    )
                })
                .collect();
            sizes.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
            sizes.truncate(6);
            let max_lines = sizes.iter().map(|s| s.2).max().unwrap_or(0).max(1);
            let mut size_rows = div().flex().flex_col().gap_3();
            for (name, _path, lines, health) in &sizes {
                let frac = *lines as f32 / max_lines as f32;
                size_rows = size_rows.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(TEXT))
                                        .truncate()
                                        .child(name.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_xs()
                                        .text_color(rgb(DIM))
                                        .flex_none()
                                        .child(format!("{} lines", human_count(*lines))),
                                ),
                        )
                        .child(progress_track(frac, rank_color(*health))),
                );
            }
            let size_card = card()
                .child(label_dot(PURPLE, "PROJECT SIZE · LINES"))
                .child(size_rows)
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child("Bar color shows project health."),
                );

            let charts_row = div()
                .flex()
                .flex_row()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .child(language_card(
                            &merged,
                            format!("{} lines across all projects", human_count(total_lines)),
                        )),
                )
                .child(div().flex().flex_1().min_w_0().child(size_card));

            // Leaderboard.
            let mut board: Vec<(String, String, u32, String, u64, u64, u64)> = projects
                .iter()
                .map(|p| {
                    let st = self.stats.get(&p.path);
                    (
                        p.name.clone(),
                        p.path.clone(),
                        st.map(|s| s.health).unwrap_or(0),
                        st.map(|s| s.rank.to_string()).unwrap_or_default(),
                        st.map(|s| s.lines).unwrap_or(0),
                        st.map(|s| s.commits).unwrap_or(0),
                        st.map(|s| s.files).unwrap_or(0),
                    )
                })
                .collect();
            board.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
            let mut board_card = card().child(label_dot(ACCENT, "LEADERBOARD · HEALTH"));
            for (i, (name, path, health, rank, lines, commits, files)) in
                board.iter().enumerate()
            {
                let click_path = path.clone();
                let hc = rank_color(*health);
                let hfrac = *health as f32 / 100.0;
                board_card = board_card.child(
                    div()
                        .id(("lead", i))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_2()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(HOVER)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.set_selection(Some(click_path.clone()), cx)
                        }))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(rgb(DIM))
                                .w(px(24.))
                                .flex_none()
                                .child(format!("#{}", i + 1)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(TEXT))
                                        .truncate()
                                        .child(name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(DIM))
                                        .truncate()
                                        .child(format!(
                                            "{} files · {} lines · {} commits",
                                            human_count(*files),
                                            human_count(*lines),
                                            human_count(*commits)
                                        )),
                                ),
                        )
                        .child(rank_badge(rank, *health))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .gap_1()
                                .w(px(84.))
                                .flex_none()
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(hc))
                                        .child(format!("{}%", health)),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(rgb(BORDER))
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .bg(rgb(hc))
                                                .w(relative(if *health > 0 {
                                                    hfrac.max(0.04)
                                                } else {
                                                    0.0
                                                })),
                                        ),
                                ),
                        ),
                );
            }
            board_card = board_card.child(
                div()
                    .text_xs()
                    .text_color(rgb(DIM))
                    .child("Click a project to open its full dashboard."),
            );

            detail = detail
                .child(header)
                .child(tiles)
                .child(charts_row)
                .child(board_card)
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(DIM))
                        .child("Pick a project on the left or in the leaderboard. Stats update on select and refresh."),
                );
        }

        main = main.child(detail);

        if !self.status.is_empty() {
            main = main.child(
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .pt_3()
                    .text_sm()
                    .text_color(rgb(if self.status_bad { RED } else { GREEN }))
                    .child(self.status.clone()),
            );
        }

        div()
            .id("root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_row()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family(UI_FONT)
            .child(sidebar)
            .child(main)
    }
}

fn main() {
    application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1240.), px(860.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.), px(680.))),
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
