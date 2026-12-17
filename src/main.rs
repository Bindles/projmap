//! ProjMap - a light GPUI app for the simple project system:
//! one folder = one project = one git repo, with a local map file in the root.

mod projects;
mod stats;

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;
use projects::{checks, ensure_structure, git_info, Registry};
use stats::{
    fun_line, human_bytes, human_count, lang_color, project_stats, rank_color, ProjectStats,
};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

const BG: u32 = 0x11131a;
const SIDEBAR: u32 = 0x181b24;
const CARD: u32 = 0x1f2330;
const CARD_HI: u32 = 0x232838;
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
const RED: u32 = 0xe06c75;
const UI_FONT: &str = "Adwaita Sans";
const MONO_FONT: &str = "Adwaita Mono";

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

fn stat_tile(id: &'static str, value: String, sub: String, label_text: &'static str, color: u32) -> Stateful<Div> {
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

struct ProjMapApp {
    registry: Registry,
    selected: Option<String>,
    stats: HashMap<String, ProjectStats>,
    creating: bool,
    new_name: String,
    focus_handle: FocusHandle,
    status: String,
    status_bad: bool,
}

impl ProjMapApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let registry = Registry::load();
        let selected = registry.projects.first().map(|p| p.path.clone());
        let mut stats = HashMap::new();
        if let Some(sel) = &selected {
            stats.insert(sel.clone(), project_stats(Path::new(sel)));
        }
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            registry,
            selected,
            stats,
            creating: false,
            new_name: String::new(),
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

    fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.creating = true;
        self.new_name.clear();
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

    fn submit_create(&mut self, cx: &mut Context<Self>) {
        match self.registry.create_project(&self.new_name) {
            Ok(p) => {
                let root = self.registry.root.clone();
                self.registry = Registry::load_from(root);
                self.selected = Some(p.path.clone());
                self.refresh_stats(&p.path);
                self.creating = false;
                self.new_name.clear();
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
        if !self.creating {
            return;
        }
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
    }

    fn select(&mut self, path: String, cx: &mut Context<Self>) {
        self.refresh_stats(&path);
        self.selected = Some(path);
        self.creating = false;
        self.new_name.clear();
        self.status.clear();
        self.status_bad = false;
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let root = self.registry.root.clone();
        self.registry = Registry::load_from(root);
        self.stats.clear();
        if let Some(sel) = &self.selected {
            if !self.registry.projects.iter().any(|p| &p.path == sel) {
                self.selected = self.registry.projects.first().map(|p| p.path.clone());
            }
        } else {
            self.selected = self.registry.projects.first().map(|p| p.path.clone());
        }
        if let Some(sel) = self.selected.clone() {
            self.refresh_stats(&sel);
        }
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
                self.set_status(format!("Added: {}", added.join(", ")), false, cx)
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

        // Make sure stats exist for the selected project.
        if let Some(sel) = &selected {
            if !self.stats.contains_key(sel) {
                self.refresh_stats(sel);
            }
        }

        // ---------- Sidebar ----------
        let mut sidebar = div()
            .flex()
            .flex_col()
            .w(px(300.))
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
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.start_create(window, cx)
                    }))
                    .child("+ New Project"),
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
                    .child(div().text_xs().text_color(rgb(DIM)).child("Ctrl+R")),
            );

        let mut list = div()
            .id("project-list")
            .flex()
            .flex_col()
            .gap_1()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if projects.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(DIM))
                    .p_2()
                    .child("No projects yet. Click '+ New Project' to make the first one."),
            );
        }
        for (idx, p) in projects.iter().enumerate() {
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
            list = list.child(
                div()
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
                        this.select(click_path.clone(), cx)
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
                    ),
            );
        }
        sidebar = sidebar.child(list).child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .border_t_1()
                .border_color(rgb(BORDER))
                .pt_3()
                .child(div().text_xs().text_color(rgb(DIM)).child(format!(
                    "{} project{} in map",
                    projects.len(),
                    if projects.len() == 1 { "" } else { "s" }
                )))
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
                                    .child(
                                        div()
                                            .px_2()
                                            .py_1()
                                            .rounded_full()
                                            .bg(rgb(CARD))
                                            .border_1()
                                            .border_color(rgb(health_color))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(health_color))
                                            .child(s.rank),
                                    ),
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
                                            .child(format!("{} commit streak", s.best_streak())),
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
                        format!("{} folder{}", s.dirs, if s.dirs == 1 { "" } else { "s" }),
                        "FILES",
                        ACCENT,
                    ))
                    .child(stat_tile(
                        "tile-lines",
                        human_count(s.lines),
                        format!("{} language{}", s.languages.len(), if s.languages.len() == 1 { "" } else { "s" }),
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

                // Language pie card.
                let total_lang = s.language_total();
                let pie_parts: Vec<(u32, f32)> = if total_lang == 0 {
                    vec![(BORDER, 1.0)]
                } else {
                    s.languages
                        .iter()
                        .map(|l| {
                            (
                                lang_color(&l.name),
                                l.lines as f32 / total_lang as f32,
                            )
                        })
                        .collect()
                };
                let mut legend = div().flex().flex_col().flex_1().min_w_0().gap_2();
                if s.languages.is_empty() {
                    legend = legend.child(
                        div()
                            .text_sm()
                            .text_color(rgb(DIM))
                            .child("No code yet. Start writing!"),
                    );
                }
                for l in &s.languages {
                    let pct = if total_lang > 0 {
                        (l.lines as f64 / total_lang as f64 * 100.0).round() as u32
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
                                    .w(px(58.))
                                    .child(human_count(l.lines)),
                            ),
                    );
                }
                let lang_card = card()
                    .child(label("LANGUAGE MIX"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_4()
                            .child(donut(132.0, 30.0, pie_parts))
                            .child(legend),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .child(format!(
                                "{} lines counted (skips .git, target, node_modules, binaries)",
                                human_count(total_lang)
                            )),
                    );

                // Activity bar chart card.
                let max_day = s.activity.iter().map(|d| d.count).max().unwrap_or(0).max(1);
                let mut bars = div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap_1()
                    .h(px(110.))
                    .w_full();
                for (i, day) in s.activity.iter().enumerate() {
                    let h = if day.count == 0 {
                        4.0
                    } else {
                        10.0 + 78.0 * (day.count as f32 / max_day as f32)
                    };
                    let bar_color = if day.count == 0 {
                        BORDER
                    } else if i == s.activity.len() - 1 {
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
                            .child(
                                div()
                                    .w_full()
                                    .h(px(h))
                                    .rounded_sm()
                                    .bg(rgb(bar_color)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(if day.count > 0 { TEXT } else { DIM }))
                                    .child(day.label),
                            ),
                    );
                }
                let activity_card = card()
                    .child(label("ACTIVITY · LAST 14 DAYS"))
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
                                    .child(format!("{} total", s.commits)),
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
                    );

                let charts_row = div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .child(div().flex().flex_1().min_w_0().child(lang_card))
                    .child(div().flex().flex_1().min_w_0().child(activity_card));

                // Structure + TODO card.
                let tasks = s.todo_done + s.todo_open;
                let todo_frac = if tasks > 0 {
                    s.todo_done as f32 / tasks as f32
                } else {
                    0.0
                };
                let mut structure_card = card()
                    .child(label("STRUCTURE"))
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
                            .gap_1()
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
                            .child(
                                div()
                                    .w(px(240.))
                                    .max_w_full()
                                    .h(px(8.))
                                    .rounded_full()
                                    .bg(rgb(BORDER))
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(rgb(if todo_frac >= 1.0 { GREEN } else { ACCENT }))
                                            .w(px((240.0 * todo_frac)
                                                .max(if todo_frac > 0.0 { 8.0 } else { 0.0 })
                                                .min(240.0))),
                                    ),
                            ),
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
                    .child(label("GIT"))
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
                    .child(label("GITHUB"))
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
                            move |this, _: &ClickEvent, _w, cx| this.launch_chat(p_chat.clone(), cx),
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
                    .child(actions)
                    .child(fun)
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .child("Folder path, git branch and GitHub link are read fresh from disk each time. Stats update on select and refresh."),
                    );
            }
        } else if !self.creating {
            detail = detail.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .flex_1()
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
                            .child("No project selected"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(DIM))
                            .child("Select a project on the left, or click '+ New Project'."),
                    ),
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
                window_min_size: Some(size(px(980.), px(660.))),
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
