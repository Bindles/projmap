//! Project stats for the dashboard: files, lines, language mix, git
//! activity, recent commits, TODO progress and a health score.

use crate::projects::{checks, git_info, Checks};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400;
pub const ACTIVITY_DAYS: usize = 14;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    ".venv",
    "venv",
    "dist",
    "build",
    ".cache",
    "__pycache__",
    ".next",
    ".idea",
    ".vscode",
    "vendor",
];

const BINARY_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "pdf", "zip", "gz", "xz", "zst", "bz2",
    "tar", "so", "a", "o", "bin", "exe", "dll", "dylib", "wasm", "mp3", "mp4", "mov", "avi", "wav",
    "ogg", "ttf", "otf", "woff", "woff2", "rlib", "rmeta", "svg",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LangSlice {
    pub name: String,
    pub lines: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DayBar {
    pub label: String,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommitInfo {
    pub short: String,
    pub subject: String,
    pub ts: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectStats {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub lines: u64,
    pub languages: Vec<LangSlice>,
    pub commits: u64,
    pub dirty: bool,
    pub activity: Vec<DayBar>,
    pub recent_commits: u64,
    /// Cached: commits in the last 7 and 30 days.
    pub commits_7d: u64,
    pub commits_30d: u64,
    /// Cached: active days in the last 7 and 30 days.
    pub active_days_7d: u64,
    pub active_days_30d: u64,
    /// Cached: unique day numbers (unix days) with commits in the last 30 days.
    pub active_day_nums: Vec<u64>,
    /// Cached: newest commit timestamp (0 when none).
    pub last_commit_ts: u64,
    /// Cached: upstream branch state.
    pub has_upstream: bool,
    pub ahead: u64,
    pub behind: u64,
    pub todo_done: u64,
    pub todo_open: u64,
    pub health: u32,
    pub is_repo: bool,
    pub branches: u64,
    pub born_ts: u64,
    pub recent_log: Vec<CommitInfo>,
    pub largest_files: Vec<(String, u64)>,
    /// Cached: README.md, AGENTS.md, TODO.md and .git all exist.
    pub all_ok: bool,
    /// Cached: the repo has a remote link (GitHub or other).
    pub has_github: bool,
    /// Cached: current git branch (empty when detached or no repo).
    pub branch: String,
    /// Cached: last commit subject.
    pub last_commit: String,
    /// Cached: README.md byte size (for the health breakdown).
    pub readme_bytes: u64,
    /// Cached: raw origin remote URL.
    pub remote: String,
    /// Cached: remote web link.
    pub github: String,
    /// Cached: setup file checks.
    pub setup: Checks,
}

pub fn empty_project_stats() -> ProjectStats {
    ProjectStats {
        files: 0,
        dirs: 0,
        bytes: 0,
        lines: 0,
        languages: vec![],
        commits: 0,
        dirty: false,
        activity: vec![],
        recent_commits: 0,
        commits_7d: 0,
        commits_30d: 0,
        active_days_7d: 0,
        active_days_30d: 0,
        active_day_nums: vec![],
        last_commit_ts: 0,
        has_upstream: false,
        ahead: 0,
        behind: 0,
        todo_done: 0,
        todo_open: 0,
        health: 0,
        is_repo: false,
        branches: 0,
        born_ts: 0,
        recent_log: vec![],
        largest_files: vec![],
        all_ok: false,
        has_github: false,
        branch: String::new(),
        last_commit: String::new(),
        readme_bytes: 0,
        remote: String::new(),
        github: String::new(),
        setup: Checks {
            readme: false,
            agents: false,
            todo: false,
            git: false,
        },
    }
}

/// How much work happened across all projects in the last 7 and 30 days.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkSummary {
    pub commits_7d: u64,
    pub commits_30d: u64,
    pub active_days_7d: u64,
    pub active_days_30d: u64,
    pub projects_7d: u64,
    pub projects_30d: u64,
}

pub fn work_summary(stats: &[&ProjectStats], now: u64) -> WorkSummary {
    let today = now / DAY;
    let mut days_7: HashSet<u64> = HashSet::new();
    let mut days_30: HashSet<u64> = HashSet::new();
    let mut out = WorkSummary::default();
    for s in stats {
        out.commits_7d += s.commits_7d;
        out.commits_30d += s.commits_30d;
        if s.commits_7d > 0 {
            out.projects_7d += 1;
        }
        if s.commits_30d > 0 {
            out.projects_30d += 1;
        }
        for d in &s.active_day_nums {
            if *d <= today && today - *d < 30 {
                days_30.insert(*d);
                if today - *d < 7 {
                    days_7.insert(*d);
                }
            }
        }
    }
    out.active_days_7d = days_7.len() as u64;
    out.active_days_30d = days_30.len() as u64;
    out
}

/// Sort score for "Most worked on": recent commits, active days and visits.
pub fn most_worked_score(s: &ProjectStats, visits: u64, last_opened_unix: u64, now: u64) -> f64 {
    let activity =
        s.commits_30d as f64 * 2.0 + s.commits_7d as f64 * 3.0 + s.active_days_30d as f64 * 2.0;
    let visit_score = visits as f64 * 2.0;
    let recency = if last_opened_unix == 0 || last_opened_unix > now {
        0.0
    } else if now - last_opened_unix < DAY {
        3.0
    } else if now - last_opened_unix < 7 * DAY {
        1.5
    } else {
        0.0
    };
    activity + visit_score + recency
}

/// True when a repo has commits but none in the last 30 days.
pub fn is_stale(s: &ProjectStats, now: u64) -> bool {
    s.is_repo
        && s.commits > 0
        && s.last_commit_ts > 0
        && now.saturating_sub(s.last_commit_ts) > 30 * DAY
}

impl ProjectStats {
    pub fn language_total(&self) -> u64 {
        self.languages.iter().map(|l| l.lines).sum()
    }

    pub fn best_streak(&self) -> u64 {
        let mut best = 0;
        let mut cur = 0;
        for d in &self.activity {
            if d.count > 0 {
                cur += 1;
                if cur > best {
                    best = cur;
                }
            } else {
                cur = 0;
            }
        }
        best
    }
}

pub fn parse_todo(text: &str) -> (u64, u64) {
    let mut done = 0;
    let mut open = 0;
    for line in text.lines() {
        let l = line.trim_start();
        let l = l
            .strip_prefix("- ")
            .or_else(|| l.strip_prefix("* "))
            .unwrap_or(l);
        if l.starts_with("[x]") || l.starts_with("[X]") {
            done += 1;
        } else if l.starts_with("[ ]") {
            open += 1;
        }
    }
    (done, open)
}

pub fn language_for_ext(ext: &str) -> &'static str {
    match ext {
        "rs" => "Rust",
        "md" | "markdown" => "Markdown",
        "toml" | "lock" => "TOML",
        "json" => "JSON",
        "js" | "mjs" | "cjs" | "jsx" => "JavaScript",
        "ts" | "tsx" => "TypeScript",
        "py" => "Python",
        "c" | "h" => "C",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "C++",
        "go" => "Go",
        "sh" | "bash" | "zsh" => "Shell",
        "html" | "htm" => "HTML",
        "css" | "scss" => "CSS",
        "yml" | "yaml" => "YAML",
        "nix" => "Nix",
        "txt" => "Text",
        "sql" => "SQL",
        "lua" | "qml" => "Lua/QML",
        "java" => "Java",
        "rb" => "Ruby",
        "php" => "PHP",
        "swift" => "Swift",
        "xml" | "ini" | "conf" | "cfg" | "desktop" => "Config",
        _ => "Other",
    }
}

pub fn lang_color(name: &str) -> u32 {
    match name {
        "Rust" => 0xe8833a,
        "Markdown" => 0x5cc8c8,
        "TOML" => 0x7bd88f,
        "JSON" => 0xf2c14e,
        "JavaScript" => 0xf7df6f,
        "TypeScript" => 0x4f9cf0,
        "Python" => 0x4b8bbe,
        "C" => 0xa97bdb,
        "C++" => 0xf06292,
        "Go" => 0x4dd0e1,
        "Shell" => 0x9ccc65,
        "HTML" => 0xe06c75,
        "CSS" => 0x64b5f6,
        "YAML" => 0xc678dd,
        "Nix" => 0x7fdbff,
        "Config" => 0xb0bec5,
        "Text" => 0x8b93a7,
        _ => 0x8b93a7,
    }
}

#[cfg(test)]
fn count_lines(bytes: &[u8]) -> u64 {
    if bytes.is_empty() {
        return 0;
    }
    let nl = bytes.iter().filter(|b| **b == b'\n').count() as u64;
    if bytes.last() == Some(&b'\n') {
        nl
    } else {
        nl + 1
    }
}

/// Count lines in a file in 64 KB chunks (no full-file allocation).
/// Returns None for binary files or files above 1.5 MB.
fn count_file_lines(path: &Path, size: u64) -> Option<u64> {
    use std::io::Read;
    if size > 1_500_000 {
        return None;
    }
    if size == 0 {
        return Some(0);
    }
    let mut f = fs::File::open(path).ok()?;
    let mut buf = [0u8; 64 * 1024];
    let mut first = true;
    let mut nl = 0u64;
    let mut last = 0u8;
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        if first {
            if chunk[..n.min(1024)].contains(&0) {
                return None;
            }
            first = false;
        }
        nl += chunk.iter().filter(|b| **b == b'\n').count() as u64;
        last = chunk[n - 1];
    }
    Some(if last == b'\n' { nl } else { nl + 1 })
}

/// Health score parts in plain words: (label, points, max points).
pub fn health_breakdown(
    chk: &Checks,
    has_github: bool,
    commits: u64,
    recent_commits: u64,
    todo_done: u64,
    todo_open: u64,
    readme_bytes: u64,
) -> Vec<(&'static str, u32, u32)> {
    let tasks = todo_done + todo_open;
    let todo_points = if tasks > 0 {
        (todo_done * 10).checked_div(tasks).unwrap_or(0) as u32
    } else {
        0
    };
    vec![
        ("README.md present", if chk.readme { 10 } else { 0 }, 10),
        ("AGENTS.md present", if chk.agents { 10 } else { 0 }, 10),
        ("TODO.md present", if chk.todo { 10 } else { 0 }, 10),
        ("Git repo", if chk.git { 10 } else { 0 }, 10),
        ("Remote link", if has_github { 15 } else { 0 }, 15),
        ("First commit", if commits >= 1 { 5 } else { 0 }, 5),
        ("5 commits", if commits >= 5 { 5 } else { 0 }, 5),
        ("20 commits", if commits >= 20 { 10 } else { 0 }, 10),
        (
            "Commit in last 14 days",
            if recent_commits >= 1 { 10 } else { 0 },
            10,
        ),
        ("TODO progress", todo_points, 10),
        (
            "README at least 80 bytes",
            if readme_bytes >= 80 { 5 } else { 0 },
            5,
        ),
    ]
}

pub fn health_score(
    chk: &Checks,
    has_github: bool,
    commits: u64,
    recent_commits: u64,
    todo_done: u64,
    todo_open: u64,
    readme_bytes: u64,
) -> u32 {
    let h: u32 = health_breakdown(
        chk,
        has_github,
        commits,
        recent_commits,
        todo_done,
        todo_open,
        readme_bytes,
    )
    .iter()
    .map(|(_, points, _)| *points)
    .sum();
    h.min(100)
}

pub fn rank_color(health: u32) -> u32 {
    match health {
        75..=100 => 0x7bd88f,
        50..=74 => 0x5cc8c8,
        30..=49 => 0xf2c14e,
        _ => 0xe06c75,
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn relative(ts: u64, now: u64) -> String {
    if ts == 0 {
        return "never".into();
    }
    if ts >= now {
        return "just now".into();
    }
    let d = now - ts;
    if d < 60 {
        "just now".into()
    } else if d < 3600 {
        format!("{}m ago", d / 60)
    } else if d < DAY {
        format!("{}h ago", d / 3600)
    } else if d < DAY * 30 {
        format!("{}d ago", d / DAY)
    } else if d < DAY * 365 {
        format!("{}mo ago", d / (DAY * 30))
    } else {
        format!("{}y ago", d / (DAY * 365))
    }
}

pub fn relative_time(ts: u64) -> String {
    relative(ts, now_secs())
}

struct Scanned {
    files: u64,
    dirs: u64,
    bytes: u64,
    lines: u64,
    languages: Vec<LangSlice>,
    largest: Vec<(String, u64)>,
}

fn scan_tree(path: &Path) -> Scanned {
    let mut files = 0u64;
    let mut dirs = 0u64;
    let mut bytes_total = 0u64;
    let mut lines_total = 0u64;
    let mut by_lang: HashMap<&'static str, u64> = HashMap::new();
    let mut all_files: Vec<(String, u64)> = Vec::new();
    let mut stack = vec![path.to_path_buf()];
    let mut budget = 4000usize;

    while let Some(dir) = stack.pop() {
        if budget == 0 {
            break;
        }
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for ent in rd.flatten() {
            let p = ent.path();
            let name = match p.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            if name.starts_with('.') {
                continue;
            }
            let ft = match ent.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_dir() {
                if SKIP_DIRS.contains(&name.as_str()) {
                    continue;
                }
                dirs += 1;
                stack.push(p);
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            if budget == 0 {
                break;
            }
            budget -= 1;
            let meta = match ent.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            files += 1;
            bytes_total += meta.len();
            let rel = p
                .strip_prefix(path)
                .unwrap_or(&p)
                .to_string_lossy()
                .to_string();
            all_files.push((rel, meta.len()));
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if BINARY_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let lines = match count_file_lines(&p, meta.len()) {
                Some(l) => l,
                None => continue,
            };
            if lines == 0 {
                continue;
            }
            lines_total += lines;
            let lang = language_for_ext(&ext);
            *by_lang.entry(lang).or_insert(0) += lines;
        }
    }

    let mut langs: Vec<LangSlice> = by_lang
        .into_iter()
        .map(|(name, lines)| LangSlice {
            name: name.to_string(),
            lines,
        })
        .collect();
    langs.sort_by(|a, b| b.lines.cmp(&a.lines).then(a.name.cmp(&b.name)));
    if langs.len() > 6 {
        let rest: u64 = langs[6..].iter().map(|l| l.lines).sum();
        langs.truncate(6);
        langs.push(LangSlice {
            name: "Other".into(),
            lines: rest,
        });
    }

    all_files.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    all_files.truncate(4);

    Scanned {
        files,
        dirs,
        bytes: bytes_total,
        lines: lines_total,
        languages: langs,
        largest: all_files,
    }
}

fn git_count(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn project_stats(path: &Path) -> ProjectStats {
    let chk = checks(path);
    let info = git_info(path);
    let is_repo = info.is_repo;
    let branches = info.branches;
    let branch = info.branch;
    let last_commit = info.last_commit;
    let github = info.github;
    let has_github = is_repo && !github.is_empty();
    let all_ok = chk.all_ok();
    let scanned = scan_tree(path);

    let mut commits = 0u64;
    let mut dirty = false;
    let mut born_ts = 0u64;
    let mut has_upstream = false;
    let mut ahead = 0u64;
    let mut behind = 0u64;
    let mut stamps: Vec<u64> = Vec::new();
    let mut recent_log: Vec<CommitInfo> = Vec::new();
    if is_repo {
        dirty = git_count(path, &["status", "--porcelain"])
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        // One git log gives recent commit dates, the recent log, the total
        // count (when under 400 commits) and the first commit date.
        let log =
            git_count(path, &["log", "-n", "400", "--format=%at%x1f%h%x1f%s"]).unwrap_or_default();
        let mut total_lines = 0u64;
        for line in log.lines() {
            let mut it = line.splitn(3, '\u{1f}');
            let ts = it
                .next()
                .and_then(|t| t.trim().parse::<u64>().ok())
                .unwrap_or(0);
            let short = it.next().unwrap_or("").trim().to_string();
            let subject = it.next().unwrap_or("").trim().to_string();
            if ts > 0 {
                stamps.push(ts);
            }
            if recent_log.len() < 5 && !short.is_empty() {
                recent_log.push(CommitInfo { short, subject, ts });
            }
            total_lines += 1;
        }
        if total_lines >= 400 {
            commits = git_count(path, &["rev-list", "--count", "HEAD"])
                .and_then(|s| s.parse().ok())
                .unwrap_or(total_lines);
            born_ts = git_count(path, &["log", "--max-parents=0", "--format=%at"])
                .and_then(|s| s.lines().filter_map(|l| l.trim().parse::<u64>().ok()).min())
                .unwrap_or(0);
        } else {
            commits = total_lines;
            born_ts = stamps.last().copied().unwrap_or(0);
        }
        if let Some(out) = git_count(
            path,
            &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
        ) {
            let mut parts = out.split_whitespace();
            ahead = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            behind = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            has_upstream = true;
        }
    }

    let now = now_secs();
    let today = (now / DAY) as i64;
    let mut activity: Vec<DayBar> = Vec::with_capacity(ACTIVITY_DAYS);
    let weekdays = ["S", "M", "T", "W", "T", "F", "S"];
    for i in 0..ACTIVITY_DAYS {
        let days_ago = (ACTIVITY_DAYS - 1 - i) as i64;
        let day_num = today - days_ago;
        let wd = ((day_num + 4).rem_euclid(7)) as usize;
        activity.push(DayBar {
            label: weekdays[wd].to_string(),
            count: 0,
        });
    }
    let mut recent_commits = 0u64;
    let mut commits_7d = 0u64;
    let mut commits_30d = 0u64;
    for ts in &stamps {
        let day = (*ts / DAY) as i64;
        let days_ago = today - day;
        if (0..ACTIVITY_DAYS as i64).contains(&days_ago) {
            let idx = (ACTIVITY_DAYS - 1 - days_ago as usize).min(ACTIVITY_DAYS - 1);
            activity[idx].count += 1;
            recent_commits += 1;
        }
        if (0..7).contains(&days_ago) {
            commits_7d += 1;
        }
        if (0..30).contains(&days_ago) {
            commits_30d += 1;
        }
    }
    let today_u = today as u64;
    let mut active_day_nums: Vec<u64> = stamps
        .iter()
        .map(|ts| ts / DAY)
        .filter(|d| *d <= today_u && today_u - *d < 30)
        .collect();
    active_day_nums.sort_unstable();
    active_day_nums.dedup();
    let active_days_7d = active_day_nums.iter().filter(|d| today_u - **d < 7).count() as u64;
    let active_days_30d = active_day_nums.len() as u64;
    let last_commit_ts = stamps.iter().copied().max().unwrap_or(0);

    let todo_text = fs::read_to_string(path.join("TODO.md")).unwrap_or_default();
    let (todo_done, todo_open) = parse_todo(&todo_text);
    let readme_bytes = fs::metadata(path.join("README.md"))
        .map(|m| m.len())
        .unwrap_or(0);

    let health = health_score(
        &chk,
        has_github,
        commits,
        recent_commits,
        todo_done,
        todo_open,
        readme_bytes,
    );

    ProjectStats {
        files: scanned.files,
        dirs: scanned.dirs,
        bytes: scanned.bytes,
        lines: scanned.lines,
        languages: scanned.languages,
        commits,
        dirty,
        activity,
        recent_commits,
        commits_7d,
        commits_30d,
        active_days_7d,
        active_days_30d,
        active_day_nums,
        last_commit_ts,
        has_upstream,
        ahead,
        behind,
        todo_done,
        todo_open,
        health,
        is_repo,
        branches,
        born_ts,
        recent_log,
        largest_files: scanned.largest,
        all_ok,
        has_github,
        branch,
        last_commit,
        readme_bytes,
        remote: info.remote,
        github,
        setup: chk,
    }
}

/// Run `f` over `items` on one worker per core, keeping input order.
pub fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.is_empty() {
        return Vec::new();
    }
    let workers = std::thread::available_parallelism()
        .map(|p| p.get())
        .unwrap_or(4)
        .min(items.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut slots: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut local: Vec<(usize, R)> = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= items.len() {
                            break;
                        }
                        local.push((i, f(&items[i])));
                    }
                    local
                })
            })
            .collect();
        for h in handles {
            if let Ok(local) = h.join() {
                for (i, v) in local {
                    slots[i] = Some(v);
                }
            }
        }
    });
    slots.into_iter().flatten().collect()
}

/// Last changed time of a project folder (unix seconds, 0 when unknown).
/// Used with a short TTL to skip a folder scan when nothing changed.
pub fn dir_mtime(path: &Path) -> u64 {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Run `project_stats` for many paths in parallel (one worker per core).
pub fn project_stats_many(paths: &[String]) -> HashMap<String, ProjectStats> {
    parallel_map(paths, |p| project_stats(Path::new(p)))
        .into_iter()
        .zip(paths.iter().cloned())
        .map(|(v, k)| (k, v))
        .collect()
}

/// Measure many folders in parallel (used by "Show sizes").
pub fn measure_dirs_many(paths: &[String], max_entries: usize) -> HashMap<String, u64> {
    parallel_map(paths, |p| dir_size(Path::new(p), max_entries).0)
        .into_iter()
        .zip(paths.iter().cloned())
        .map(|(v, k)| (k, v))
        .collect()
}

pub fn human_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }
    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{mb:.1} MB");
    }
    format!("{:.2} GB", mb / 1024.0)
}

/// Sum file sizes on disk, reading folder entries only (no file contents).
/// Stops after `max_entries` so huge trees stay fast. Returns (bytes, complete).
pub fn dir_size(path: &Path, max_entries: usize) -> (u64, bool) {
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for ent in rd.flatten() {
            if seen >= max_entries {
                return (total, false);
            }
            seen += 1;
            let ft = match ent.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_dir() {
                stack.push(ent.path());
            } else if ft.is_file() {
                if let Ok(m) = ent.metadata() {
                    total += m.len();
                }
            }
        }
    }
    (total, true)
}

pub fn human_count(n: u64) -> String {
    human_tokens(n)
}

/// Short count for cards and headers: 950, 243.5k, 17.2M.
pub fn human_tokens(n: u64) -> String {
    let raw = if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        return n.to_string();
    };
    raw.replace(".0k", "k").replace(".0M", "M")
}

/// Calendar date for a unix time, like 2026-12-25 (UTC). "unknown" for 0.
pub fn date_text(ts: u64) -> String {
    if ts == 0 {
        return "unknown".into();
    }
    let days = (ts / DAY) as i64;
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn fun_line(name: &str, stats: &ProjectStats) -> String {
    if !stats.is_repo {
        return "No git repo yet. Press Fix structure to start one.".into();
    }
    if stats.dirty {
        return "Uncommitted changes are waiting. Commit them and ship!".into();
    }
    if stats.recent_commits == 0 && stats.commits > 0 {
        return format!("{} has been quiet for 14 days. Give it a commit!", name);
    }
    if stats.todo_open > 0 && stats.todo_done >= stats.todo_open {
        return format!(
            "On a roll: {} done, {} left in TODO.md.",
            stats.todo_done, stats.todo_open
        );
    }
    if stats.recent_commits >= 5 {
        return "Hot streak! Lots of commits in the last 14 days.".into();
    }
    if stats.health >= 90 {
        return "This project is in top shape. Keep it shiny!".into();
    }
    "Nice and tidy. Keep the map clean and the commits small.".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::Registry;

    #[test]
    fn date_text_prints_calendar_dates() {
        assert_eq!(date_text(0), "unknown");
        assert_eq!(date_text(86_400), "1970-01-02");
        assert_eq!(date_text(1_798_156_800), "2026-12-25");
    }

    fn temp_root(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "projmap-stats-{}-{}-{}",
            tag,
            std::process::id(),
            now_secs()
        ))
    }

    #[test]
    fn todo_is_counted() {
        let (d, o) = parse_todo("# TODO\n- [x] one\n- [ ] two\n* [X] three\n- [ ] four\n");
        assert_eq!(d, 2);
        assert_eq!(o, 2);
    }

    #[test]
    fn language_map_and_lines_work() {
        assert_eq!(language_for_ext("rs"), "Rust");
        assert_eq!(language_for_ext("md"), "Markdown");
        assert_eq!(count_lines(b"a\nb\n"), 2);
        assert_eq!(count_lines(b"a\nb"), 2);
        assert_eq!(count_lines(b""), 0);
    }

    #[test]
    fn human_tokens_is_short_and_plain() {
        assert_eq!(human_tokens(0), "0");
        assert_eq!(human_tokens(950), "950");
        assert_eq!(human_tokens(2_492), "2.5k");
        assert_eq!(human_tokens(241_040), "241k");
        assert_eq!(human_tokens(243_532), "243.5k");
        assert_eq!(human_tokens(1_000_000), "1M");
        assert_eq!(human_tokens(17_176_974), "17.2M");
        assert_eq!(human_count(0), "0");
        assert_eq!(human_count(950), "950");
        assert_eq!(human_count(2_500), "2.5k");
        assert_eq!(human_count(1_000_000), "1M");
    }

    #[test]
    fn relative_time_reads_nice() {
        let now = 1_700_000_000;
        assert_eq!(relative(0, now), "never");
        assert_eq!(relative(now - 10, now), "just now");
        assert_eq!(relative(now - 90, now), "1m ago");
        assert_eq!(relative(now - 7200, now), "2h ago");
        assert_eq!(relative(now - 3 * DAY, now), "3d ago");
        assert_eq!(relative(now - 70 * DAY, now), "2mo ago");
        assert_eq!(relative(now - 400 * DAY, now), "1y ago");
    }

    #[test]
    fn health_and_rank_rise_with_structure() {
        let empty = Checks {
            readme: false,
            agents: false,
            todo: false,
            git: false,
        };
        assert_eq!(health_score(&empty, false, 0, 0, 0, 0, 0), 0);
        let full = Checks {
            readme: true,
            agents: true,
            todo: true,
            git: true,
        };
        assert_eq!(health_score(&full, true, 25, 3, 4, 1, 200), 98);
        let h = health_score(&full, true, 25, 3, 5, 0, 200);
        assert_eq!(h, 100);
        let parts = health_breakdown(&full, true, 25, 3, 5, 0, 200);
        assert_eq!(parts.len(), 11);
        let sum: u32 = parts.iter().map(|(_, points, _)| *points).sum();
        assert_eq!(sum, 100);
        assert!(parts.iter().any(|(label, points, max)| {
            *label == "Remote link" && *points == 15 && *max == 15
        }));
        let partial = health_breakdown(&empty, false, 1, 0, 1, 1, 0);
        let sum_partial: u32 = partial.iter().map(|(_, points, _)| *points).sum();
        assert_eq!(sum_partial, 10);
        assert_eq!(health_score(&empty, false, 1, 0, 1, 1, 0), 10);
    }

    #[test]
    fn work_summary_and_sort_score_use_recent_activity_and_visits() {
        let now = 100 * DAY + 3600;
        let mut a = empty_project_stats();
        a.commits_7d = 2;
        a.commits_30d = 4;
        a.active_days_30d = 3;
        a.active_day_nums = vec![98, 99, 100];
        let mut b = empty_project_stats();
        b.commits_7d = 1;
        b.commits_30d = 2;
        b.active_days_30d = 2;
        b.active_day_nums = vec![95, 99];
        let mut old = empty_project_stats();
        old.commits_7d = 0;
        old.commits_30d = 1;
        old.active_days_30d = 1;
        old.active_day_nums = vec![80];
        let list = [&a, &b, &old];
        let w = work_summary(&list, now);
        assert_eq!(w.commits_7d, 3);
        assert_eq!(w.commits_30d, 7);
        assert_eq!(w.projects_7d, 2);
        assert_eq!(w.projects_30d, 3);
        assert_eq!(w.active_days_7d, 4);
        assert_eq!(w.active_days_30d, 5);
        let score_a = most_worked_score(&a, 1, now - 60, now);
        let score_b = most_worked_score(&b, 1, now - 60, now);
        let score_idle = most_worked_score(&empty_project_stats(), 0, 0, now);
        assert!(score_a > score_b);
        assert!(score_b > score_idle);
        assert_eq!(
            most_worked_score(&a, 0, 0, now),
            4.0 * 2.0 + 2.0 * 3.0 + 3.0 * 2.0
        );
    }

    #[test]
    fn stale_projects_have_no_commits_in_30_days() {
        let now = 100 * DAY;
        let mut s = empty_project_stats();
        s.is_repo = true;
        s.commits = 3;
        s.last_commit_ts = now - 10 * DAY;
        assert!(!is_stale(&s, now));
        s.last_commit_ts = now - 31 * DAY;
        assert!(is_stale(&s, now));
        s.commits = 0;
        assert!(!is_stale(&s, now));
        s.is_repo = false;
        assert!(!is_stale(&s, now));
    }

    #[test]
    fn stats_scan_a_real_project() {
        let root = temp_root("scan");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("demo").unwrap();
        let dir = Path::new(&p.path);
        fs::write(
            dir.join("main.rs"),
            "fn main() {\n    println!(\"hi\");\n}\n",
        )
        .unwrap();
        fs::write(dir.join("TODO.md"), "# TODO\n- [x] done\n- [ ] open\n").unwrap();
        let s = project_stats(dir);
        assert!(s.is_repo);
        assert!(s.files >= 4);
        assert!(s.lines >= 3);
        let rust = s
            .languages
            .iter()
            .find(|l| l.name == "Rust")
            .expect("Rust slice");
        assert_eq!(rust.lines, 3);
        assert_eq!(s.todo_done, 1);
        assert_eq!(s.todo_open, 1);
        assert_eq!(s.activity.len(), ACTIVITY_DAYS);
        assert!(s.health > 0);
        assert!(s.branches >= 1);
        assert!(!s.largest_files.is_empty());
        assert!(s.commits >= 1);
        assert!(!s.recent_log.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dir_size_sums_nested_files() {
        let root = temp_root("size");
        fs::create_dir_all(root.join("a").join("b")).unwrap();
        fs::write(root.join("one.txt"), b"12345").unwrap();
        fs::write(root.join("a").join("b").join("two.txt"), b"123").unwrap();
        let (bytes, complete) = dir_size(&root, 100);
        assert_eq!(bytes, 8);
        assert!(complete);
        let (_, complete_small) = dir_size(&root, 1);
        assert!(!complete_small);
        let _ = fs::remove_dir_all(&root);
    }
}
