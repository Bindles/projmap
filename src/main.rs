//! ProjMap - a light GPUI app for the simple project system:
//! one folder = one project = one git repo, with a local map file in the root.

mod projects;

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;
use projects::{checks, ensure_structure, git_info, Registry};
use std::path::Path;
use std::process::{Command, Stdio};

const BG: u32 = 0x11131a;
const SIDEBAR: u32 = 0x181b24;
const CARD: u32 = 0x1f2330;
const HOVER: u32 = 0x262b3a;
const BORDER: u32 = 0x2c3140;
const TEXT: u32 = 0xe6e6e6;
const DIM: u32 = 0x8b93a7;
const ACCENT: u32 = 0x5cc8c8;
const ACCENT_HOVER: u32 = 0x7fdada;
const SELECTED: u32 = 0x22383d;
const GREEN: u32 = 0x7bd88f;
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
        .gap_2()
        .p_4()
        .rounded_lg()
        .bg(rgb(CARD))
        .border_1()
        .border_color(rgb(BORDER))
}

struct ProjMapApp {
    registry: Registry,
    selected: Option<String>,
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
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            registry,
            selected,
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
        if let Some(sel) = &self.selected {
            if !self.registry.projects.iter().any(|p| &p.path == sel) {
                self.selected = self.registry.projects.first().map(|p| p.path.clone());
            }
        } else {
            self.selected = self.registry.projects.first().map(|p| p.path.clone());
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
            Ok(added) => self.set_status(format!("Added: {}", added.join(", ")), false, cx),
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
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(ACCENT))
                            .child("PROJMAP"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .truncate()
                            .child(format!("local project map · {root_short}")),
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
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .child("Ctrl+R"),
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
            let click_path = p.path.clone();
            let dot_color = if !info.is_repo {
                RED
            } else if chk_housekeeping(&p.path) {
                DIM
            } else {
                GREEN
            };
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
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(DIM))
                                    .truncate()
                                    .child(sub),
                            ),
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

                let git_line = if info.is_repo {
                    format!(
                        "git repo · branch {}",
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
                let status_parts = format!(
                    "README.md {}   AGENTS.md {}   TODO.md {}   .git {}",
                    if chk.readme { "ok" } else { "missing" },
                    if chk.agents { "ok" } else { "missing" },
                    if chk.todo { "ok" } else { "missing" },
                    if chk.git { "ok" } else { "missing" },
                );

                let p_chat = path_str.clone();
                let p_term = path_str.clone();
                let p_open = path_str.clone();
                let p_repair = path_str.clone();
                let n_repair = name_str.clone();
                let gh_url = info.github.clone();

                let gh_btn = if gh_url.is_empty() {
                    action_disabled("open-github", "Open GitHub")
                } else {
                    action_plain("open-github", "Open GitHub").on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| this.open_link(gh_url.clone(), cx),
                    ))
                };

                let mut git_card = card()
                    .child(label("GIT"))
                    .child(div().text_sm().text_color(rgb(TEXT)).child(git_line));
                if info.is_repo && !info.last_commit.is_empty() {
                    git_card = git_card.child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .truncate()
                            .child(format!("last commit: {}", info.last_commit)),
                    );
                }
                git_card = git_card
                    .child(label("GITHUB"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(if info.github.is_empty() { DIM } else { ACCENT }))
                            .child(gh_line),
                    );

                detail = detail
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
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
                                    .font_family(MONO_FONT)
                                    .text_sm()
                                    .text_color(rgb(DIM))
                                    .truncate()
                                    .child(path_str.clone()),
                            ),
                    )
                    .child(git_card)
                    .child(
                        card()
                            .child(label("STRUCTURE"))
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_sm()
                                    .text_color(rgb(if chk.all_ok() { GREEN } else { RED }))
                                    .child(status_parts),
                            )
                            .when(!chk.all_ok(), |this| {
                                this.child(
                                    action_plain("fix-structure", "Fix structure").on_click(
                                        cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                            this.repair(p_repair.clone(), n_repair.clone(), cx)
                                        }),
                                    ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                action_primary("new-chat", "New Freebuff chat").on_click(
                                    cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        this.launch_chat(p_chat.clone(), cx)
                                    }),
                                ),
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
                                    move |this, _: &ClickEvent, _w, cx| {
                                        this.open_link(p_open.clone(), cx)
                                    },
                                )),
                            )
                            .child(gh_btn),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(DIM))
                            .child("Folder path, git branch and GitHub link are read fresh from disk each time."),
                    );
            }
        } else if !self.creating {
            detail = detail.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .flex_1()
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

fn chk_housekeeping(path: &str) -> bool {
    checks(Path::new(path)).all_ok()
}

fn main() {
    application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1060.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(840.), px(560.))),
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
