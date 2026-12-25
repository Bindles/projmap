//! Local project registry ("the map"), project creation, git info and checks.
//! The map file lives inside the projects root (`<root>/.projmap.json`), so it
//! does not depend on any login, account or tool config.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAP_FILE_NAME: &str = ".projmap.json";
/// At most this many apps can be pinned to the top of the home view.
pub const MAX_PINNED: usize = 4;

pub const AGENTS_STUB: &str = "# Rules for AI agents\n\n\
- One project = this folder = one git repo.\n\
- Update README.md when the setup or run steps change.\n\
- Keep open tasks in TODO.md.\n\
- Commit small changes with clear messages.\n\
- Never move this folder without asking.\n";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Project {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub created_unix: u64,
    /// How many times the project was opened or launched (for quick jump).
    #[serde(default)]
    pub visits: u64,
    /// Last time the project was opened or launched (unix seconds).
    #[serde(default)]
    pub last_opened_unix: u64,
    /// Stable Freebuff project id from `.freebuff/project-id` (read-only).
    #[serde(default)]
    pub project_id: String,
    /// Pinned apps show at the top of the home view with detailed info (max 4).
    #[serde(default)]
    pub pinned: bool,
    /// True when the folder is not on disk right now. The map keeps the entry.
    #[serde(skip)]
    pub missing: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct MapFile {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub projects: Vec<Project>,
    /// Entries removed from the view stay in the map as a safety copy. They
    /// come back automatically when their folder is on disk again.
    #[serde(default)]
    pub archived: Vec<Project>,
}

#[derive(Clone, Debug)]
pub struct Registry {
    pub root: PathBuf,
    pub map_file: PathBuf,
    pub projects: Vec<Project>,
    pub archived: Vec<Project>,
}

#[derive(Clone, Debug)]
pub struct GitInfo {
    pub is_repo: bool,
    pub branch: String,
    /// Raw origin remote URL, empty when there is no remote.
    pub remote: String,
    /// GitHub (or other remote) web link, empty when there is no remote.
    pub github: String,
    /// Last commit subject from the git reflog, empty when unknown.
    pub last_commit: String,
    /// Number of local branches.
    pub branches: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checks {
    pub readme: bool,
    pub agents: bool,
    pub todo: bool,
    pub git: bool,
}

impl Checks {
    pub fn all_ok(&self) -> bool {
        self.readme && self.agents && self.todo && self.git
    }
}

pub fn default_root() -> PathBuf {
    if let Ok(r) = std::env::var("PROJMAP_ROOT") {
        if !r.trim().is_empty() {
            return PathBuf::from(r);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Projects")
}

pub fn validate_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a project name.".into());
    }
    if name.len() > 48 {
        return Err("Name is too long (max 48 characters).".into());
    }
    if name.starts_with('.') {
        return Err("Name cannot start with a dot.".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("Use only letters, digits, '-', '_' or '.'.".into());
    }
    Ok(())
}

/// Turn a git remote URL into a browsable https link (GitHub links for GitHub).
pub fn gh_link(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    if u.is_empty() {
        return String::new();
    }
    let rest = u
        .strip_prefix("git@github.com:")
        .or_else(|| u.strip_prefix("ssh://git@github.com/"))
        .or_else(|| u.strip_prefix("https://github.com/"))
        .or_else(|| u.strip_prefix("http://github.com/"))
        .or_else(|| u.strip_prefix("https://www.github.com/"));
    match rest {
        Some(r) => format!("https://github.com/{}", r.trim_end_matches(".git")),
        None => u.to_string(),
    }
}

pub fn parse_origin_url(cfg: &str) -> String {
    let mut in_origin = false;
    let mut fallback = String::new();
    for line in cfg.lines() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            let sec = &l[1..l.len() - 1];
            in_origin = sec.eq_ignore_ascii_case("remote \"origin\"");
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            if k.trim().eq_ignore_ascii_case("url") {
                let u = v.trim().trim_matches('"').to_string();
                if in_origin {
                    return u;
                }
                if fallback.is_empty() {
                    fallback = u;
                }
            }
        }
    }
    fallback
}

/// `.git` can be a folder, or a file that points to another folder (worktrees).
fn git_dir(path: &Path) -> Option<PathBuf> {
    let dot_git = path.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let text = fs::read_to_string(&dot_git).ok()?;
    let target = text.trim().strip_prefix("gitdir:")?.trim();
    let dir = PathBuf::from(target);
    if dir.is_absolute() {
        Some(dir)
    } else {
        Some(path.join(dir))
    }
}

pub fn git_info(path: &Path) -> GitInfo {
    let git_dir = match git_dir(path) {
        Some(d) => d,
        None => {
            return GitInfo {
                is_repo: false,
                branch: String::new(),
                remote: String::new(),
                github: String::new(),
                last_commit: String::new(),
                branches: 0,
            };
        }
    };
    let branch = fs::read_to_string(git_dir.join("HEAD"))
        .map(|s| s.trim().to_string())
        .map(|s| match s.strip_prefix("ref: refs/heads/") {
            Some(b) => b.to_string(),
            None => s.chars().take(7).collect(),
        })
        .unwrap_or_default();
    let cfg = fs::read_to_string(git_dir.join("config")).unwrap_or_default();
    let remote = parse_origin_url(&cfg);
    let last_commit = fs::read_to_string(git_dir.join("logs").join("HEAD"))
        .ok()
        .and_then(|log| {
            log.lines()
                .last()
                .and_then(|line| line.split_once('\t'))
                .map(|(_, msg)| {
                    let msg = msg.trim();
                    for op in [
                        "commit (initial): ",
                        "commit (amend): ",
                        "commit (merge): ",
                        "commit: ",
                    ] {
                        if let Some(rest) = msg.strip_prefix(op) {
                            return rest.to_string();
                        }
                    }
                    msg.to_string()
                })
        })
        .unwrap_or_default();
    GitInfo {
        is_repo: true,
        branch,
        remote: remote.clone(),
        github: gh_link(&remote),
        last_commit,
        branches: count_branches(&git_dir),
    }
}

/// Extra git facts for the detail view: upstream distance, uncommitted file
/// count and last commit date. Read-only and tolerant of missing upstreams.
#[derive(Clone, Debug, Default)]
pub struct GitDetail {
    pub has_upstream: bool,
    pub ahead: u64,
    pub behind: u64,
    pub dirty_files: u64,
    pub last_commit_ts: u64,
    pub last_commit_date: String,
}

pub fn git_detail(path: &Path) -> GitDetail {
    let mut detail = GitDetail::default();
    if git_dir(path).is_none() {
        return detail;
    }
    detail.dirty_files = run_git(path, &["status", "--porcelain"])
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count() as u64)
        .unwrap_or(0);
    detail.last_commit_ts = run_git(path, &["log", "-1", "--format=%at"])
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    detail.last_commit_date =
        run_git(path, &["log", "-1", "--format=%ad", "--date=short"]).unwrap_or_default();
    if let Ok(out) = run_git(
        path,
        &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
    ) {
        let mut parts = out.split_whitespace();
        detail.ahead = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        detail.behind = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        detail.has_upstream = true;
    }
    detail
}

/// Count local branches from git files (no subprocess). Handles worktrees via
/// `commondir` and both loose refs and packed-refs.
fn count_branches(git_dir: &Path) -> u64 {
    let common = fs::read_to_string(git_dir.join("commondir"))
        .ok()
        .map(|s| {
            let p = PathBuf::from(s.trim());
            if p.is_absolute() {
                p
            } else {
                git_dir.join(p)
            }
        })
        .unwrap_or_else(|| git_dir.to_path_buf());
    let mut names: HashSet<String> = HashSet::new();
    let mut stack = vec![common.join("refs").join("heads")];
    while let Some(dir) = stack.pop() {
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(rel) = p.strip_prefix(common.join("refs").join("heads")) {
                    names.insert(rel.to_string_lossy().to_string());
                }
            }
        }
    }
    if let Ok(packed) = fs::read_to_string(common.join("packed-refs")) {
        for line in packed.lines() {
            if line.starts_with('#') || line.starts_with('^') {
                continue;
            }
            if let Some((_, r)) = line.split_once(' ') {
                if let Some(b) = r.trim().strip_prefix("refs/heads/") {
                    names.insert(b.to_string());
                }
            }
        }
    }
    names.len() as u64
}

pub fn checks(path: &Path) -> Checks {
    Checks {
        readme: path.join("README.md").is_file(),
        agents: path.join("AGENTS.md").is_file(),
        todo: path.join("TODO.md").is_file(),
        git: path.join(".git").exists(),
    }
}

fn readme_stub(name: &str) -> String {
    format!("# {name}\n\nWhat it is:\n\nHow to run it:\n\nGitHub:\n")
}

fn todo_stub() -> &'static str {
    "# TODO\n\n- [ ] First task\n"
}

fn run_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git not found: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Add any missing structure files (never overwrites existing ones).
/// Returns the list of names that were added. Makes a commit of only those files.
pub fn ensure_structure(path: &Path, name: &str) -> Result<Vec<String>, String> {
    let mut added: Vec<String> = Vec::new();
    let readme = path.join("README.md");
    if !readme.exists() {
        fs::write(&readme, readme_stub(name))
            .map_err(|e| format!("Cannot write README.md: {e}"))?;
        added.push("README.md".into());
    }
    let agents = path.join("AGENTS.md");
    if !agents.exists() {
        fs::write(&agents, AGENTS_STUB).map_err(|e| format!("Cannot write AGENTS.md: {e}"))?;
        added.push("AGENTS.md".into());
    }
    let todo = path.join("TODO.md");
    if !todo.exists() {
        fs::write(&todo, todo_stub()).map_err(|e| format!("Cannot write TODO.md: {e}"))?;
        added.push("TODO.md".into());
    }
    let mut git_created = false;
    if !path.join(".git").exists() {
        run_git(path, &["init", "-q"])?;
        added.push(".git".into());
        git_created = true;
    }
    let mut files: Vec<&str> = added
        .iter()
        .map(|s| s.as_str())
        .filter(|s| *s != ".git")
        .collect();
    if git_created {
        // A new repo needs a first commit even when the setup files already existed.
        for f in ["README.md", "AGENTS.md", "TODO.md"] {
            if !files.contains(&f) && path.join(f).is_file() {
                files.push(f);
            }
        }
    }
    if !files.is_empty() {
        let mut add_args = vec!["add"];
        add_args.extend(files.iter().copied());
        run_git(path, &add_args)?;
        // A missing git identity is not fatal for the project.
        let msg = if git_created {
            "Initial commit"
        } else {
            "Update project structure"
        };
        let _ = run_git(path, &["commit", "-q", "-m", msg]);
    }
    Ok(added)
}

/// Make the first commit for a repo that has no commits yet. Stages only the
/// setup files that exist (README.md, AGENTS.md, TODO.md) and leaves every
/// other file in the folder untouched.
pub fn make_first_commit(path: &Path) -> Result<String, String> {
    if !path.join(".git").exists() {
        return Err("Not a git repo yet. Use Fix structure first.".into());
    }
    let has_commits = run_git(path, &["rev-list", "--count", "HEAD"])
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|n| n > 0)
        .unwrap_or(false);
    if has_commits {
        return Ok("This repo already has commits.".into());
    }
    let files: Vec<&str> = ["README.md", "AGENTS.md", "TODO.md"]
        .into_iter()
        .filter(|f| path.join(f).is_file())
        .collect();
    if files.is_empty() {
        return Err(
            "No README.md, AGENTS.md or TODO.md to commit. Use Fix structure first.".into(),
        );
    }
    let mut add_args = vec!["add"];
    add_args.extend(files.iter().copied());
    run_git(path, &add_args)?;
    match run_git(path, &["commit", "-q", "-m", "Initial commit"]) {
        Ok(_) => Ok("Initial commit made.".into()),
        Err(e) => Err(format!("Git could not make the commit: {e}")),
    }
}

const PROJECT_MARKERS: &[&str] = &[
    ".git",
    "README.md",
    "AGENTS.md",
    "TODO.md",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "go.mod",
    "Makefile",
    "makefile",
    "CMakeLists.txt",
    "flake.nix",
    "shell.nix",
    "Gemfile",
    "composer.json",
    "build.zig",
    "pubspec.yaml",
];

const DISCOVERY_SKIP: &[&str] = &[
    "node_modules",
    "target",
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

fn backup_path(map_file: &Path) -> PathBuf {
    PathBuf::from(format!("{}.bak", map_file.to_string_lossy()))
}

/// Write text to a temp file, sync it, then rename over the target.
fn write_atomic(path: &Path, text: &str) -> bool {
    use std::io::Write;
    let tmp = PathBuf::from(format!("{}.tmp", path.to_string_lossy()));
    let ok = fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .is_ok();
    if !ok {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let copied = fs::copy(&tmp, path).is_ok();
        let _ = fs::remove_file(&tmp);
        return copied;
    }
    true
}

fn has_marker(dir: &Path) -> bool {
    PROJECT_MARKERS.iter().any(|m| dir.join(m).exists())
}

fn has_direct_files(dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if ent.file_type().map(|t| t.is_file()).unwrap_or(false) {
            return true;
        }
    }
    false
}

fn push_project(found: &mut Vec<Project>, path: &Path) {
    let Some(name) = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
    else {
        return;
    };
    let path_str = path.to_string_lossy().to_string();
    if found.iter().any(|p| p.path == path_str) {
        return;
    }
    found.push(Project {
        name: name.to_string(),
        path: path_str,
        created_unix: 0,
        visits: 0,
        last_opened_unix: 0,
        project_id: String::new(),
        pinned: false,
        missing: false,
    });
}

/// Find project folders inside a container folder (up to `depth` levels).
fn nested_projects(dir: &Path, depth: usize, found: &mut Vec<Project>) -> bool {
    if depth == 0 {
        return false;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    let mut any = false;
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || DISCOVERY_SKIP.contains(&name.as_str()) {
            continue;
        }
        if !ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let path = ent.path();
        if has_marker(&path) || has_direct_files(&path) {
            push_project(found, &path);
            any = true;
        } else if nested_projects(&path, depth - 1, found) {
            any = true;
        }
    }
    any
}

/// Every visible folder in the root is a project. Folders that only hold other
/// folders are searched deeper for projects; if none are found, the folder
/// itself is added. Markers (.git, Cargo.toml, package.json, README.md, ...)
/// win over plain files so a normal project is never split into parts.
fn discover_projects(root: &Path) -> Vec<Project> {
    let mut found: Vec<Project> = Vec::new();
    let Ok(rd) = fs::read_dir(root) else {
        return found;
    };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || DISCOVERY_SKIP.contains(&name.as_str()) {
            continue;
        }
        let path = ent.path();
        if !path.is_dir() {
            continue;
        }
        if has_marker(&path) || has_direct_files(&path) || !nested_projects(&path, 3, &mut found) {
            push_project(&mut found, &path);
        }
    }
    found
}

impl Registry {
    pub fn load() -> Registry {
        Self::load_from(default_root())
    }

    pub fn load_from(root: PathBuf) -> Registry {
        let _ = fs::create_dir_all(&root);
        let map_file = root.join(MAP_FILE_NAME);
        let backup_file = backup_path(&map_file);
        let mut projects: Vec<Project> = Vec::new();
        let mut archived: Vec<Project> = Vec::new();
        let mut changed = false;
        let mut loaded = false;
        if let Ok(text) = fs::read_to_string(&map_file) {
            if let Ok(map) = serde_json::from_str::<MapFile>(&text) {
                projects = map.projects;
                archived = map.archived;
                loaded = true;
            }
        }
        // Always merge the backup copy too. A missing, broken or shorter main
        // map can then never drop an entry that the backup still knows about.
        if let Ok(text) = fs::read_to_string(&backup_file) {
            if let Ok(map) = serde_json::from_str::<MapFile>(&text) {
                for p in map.projects {
                    if archived.iter().any(|q| q.path == p.path) {
                        continue;
                    }
                    if !projects.iter().any(|q| q.path == p.path) {
                        projects.push(p);
                        changed = true;
                    }
                }
                for p in map.archived {
                    if !archived.iter().any(|q| q.path == p.path)
                        && !projects.iter().any(|q| q.path == p.path)
                    {
                        archived.push(p);
                        changed = true;
                    }
                }
                if !loaded {
                    changed = true;
                }
            }
        }

        // Archived entries come back on their own when the folder is back.
        let mut still_archived: Vec<Project> = Vec::new();
        for mut p in archived {
            let on_disk = Path::new(&p.path).is_dir();
            if on_disk && !projects.iter().any(|q| q.path == p.path) {
                p.missing = false;
                projects.push(p);
                changed = true;
            } else {
                p.missing = !on_disk;
                still_archived.push(p);
            }
        }
        archived = still_archived;

        // Pick up every project folder on disk that is not in the map yet.
        let found = discover_projects(&root);
        for p in found {
            if !projects.iter().any(|q| q.path == p.path) {
                projects.push(p);
                changed = true;
            }
        }

        // Keep entries whose folder is gone (unplugged drive, moved folder).
        // For folders that are here, remember `.freebuff/project-id` so a
        // later move can be matched by the same stable id.
        for p in &mut projects {
            p.missing = !Path::new(&p.path).is_dir();
            if !p.missing {
                let id = freebuff_lock(Path::new(&p.path)).unwrap_or_default();
                if p.project_id != id {
                    p.project_id = id;
                    changed = true;
                }
            }
        }

        projects.sort_by_key(|a| (a.name.to_lowercase(), a.path.clone()));
        archived.sort_by_key(|a| (a.name.to_lowercase(), a.path.clone()));
        // Keep the pin limit even if the map file was edited by hand.
        let mut pins_left = MAX_PINNED;
        for p in &mut projects {
            if p.pinned {
                if pins_left == 0 {
                    p.pinned = false;
                    changed = true;
                } else {
                    pins_left -= 1;
                }
            }
        }
        let reg = Registry {
            root,
            map_file,
            projects,
            archived,
        };
        if changed {
            reg.save();
        }
        reg
    }

    pub fn save(&self) {
        let map = MapFile {
            version: 1,
            root: self.root.to_string_lossy().to_string(),
            projects: self.projects.clone(),
            archived: self.archived.clone(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&map) {
            let text = text + "\n";
            // Atomic write keeps the old map if the write fails; the backup
            // copy gives a second good map file.
            if write_atomic(&self.map_file, &text) {
                let _ = fs::copy(&self.map_file, backup_path(&self.map_file));
            }
        }
    }

    /// Mark a project as used now (for the frecency quick jump).
    pub fn touch(&mut self, path: &str) {
        let now = unix_now();
        let mut changed = false;
        for p in &mut self.projects {
            if p.path == path {
                p.visits = p.visits.saturating_add(1);
                p.last_opened_unix = now;
                changed = true;
                break;
            }
        }
        if changed {
            self.save();
        }
    }

    /// Pin or unpin an app. At most MAX_PINNED apps can be pinned at once;
    /// the flag is saved in the map file. Returns the new pinned state.
    pub fn toggle_pin(&mut self, path: &str) -> Result<bool, String> {
        let Some(pos) = self.projects.iter().position(|p| p.path == path) else {
            return Err("That project is not in the map.".into());
        };
        if self.projects[pos].pinned {
            self.projects[pos].pinned = false;
            self.save();
            return Ok(false);
        }
        let pinned = self.projects.iter().filter(|p| p.pinned).count();
        if pinned >= MAX_PINNED {
            return Err(format!(
                "You can pin up to {MAX_PINNED} apps. Unpin one first."
            ));
        }
        self.projects[pos].pinned = true;
        self.save();
        Ok(true)
    }

    /// Make a new project folder: git repo + README.md + AGENTS.md + TODO.md,
    /// then add it to the map.
    pub fn create_project(&mut self, raw_name: &str) -> Result<Project, String> {
        let name = raw_name.trim();
        validate_name(name)?;
        let dir = self.root.join(name);
        if dir.exists() {
            return Err(format!("Folder already exists: {}", dir.display()));
        }
        fs::create_dir_all(&dir).map_err(|e| format!("Cannot create folder: {e}"))?;
        let project = Project {
            name: name.to_string(),
            path: dir.to_string_lossy().to_string(),
            created_unix: unix_now(),
            visits: 0,
            last_opened_unix: 0,
            project_id: freebuff_lock(&dir).unwrap_or_default(),
            pinned: false,
            missing: false,
        };
        if let Err(e) = ensure_structure(&dir, name) {
            // Do not leave a half-made project folder behind.
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
        self.projects.push(project.clone());
        self.projects.sort_by_key(|a| a.name.to_lowercase());
        self.save();
        Ok(project)
    }

    /// Link an existing folder into the map without moving or changing it.
    pub fn add_existing(&mut self, raw: &str) -> Result<Project, String> {
        self.add_existing_named(raw, None)
    }

    /// Like `add_existing`, but uses `preferred_name` when given (for Freebuff
    /// Desktop folders whose path ends in an id).
    pub fn add_existing_named(
        &mut self,
        raw: &str,
        preferred_name: Option<&str>,
    ) -> Result<Project, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("Type a folder path.".into());
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let expanded = if raw == "~" {
            PathBuf::from(&home)
        } else if let Some(rest) = raw.strip_prefix("~/") {
            PathBuf::from(&home).join(rest)
        } else {
            PathBuf::from(raw)
        };
        let abs = if expanded.is_absolute() {
            expanded
        } else {
            self.root.join(expanded)
        };
        let path =
            fs::canonicalize(&abs).map_err(|_| format!("No such folder: {}", abs.display()))?;
        if !path.is_dir() {
            return Err(format!("Not a folder: {}", path.display()));
        }
        let path_str = path.to_string_lossy().to_string();
        if let Some(p) = self.projects.iter().find(|p| p.path == path_str) {
            return Ok(p.clone());
        }
        let name = preferred_name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| !n.is_empty())
                    .unwrap_or("project")
                    .to_string()
            });
        let project = Project {
            name,
            path: path_str,
            created_unix: unix_now(),
            visits: 0,
            last_opened_unix: 0,
            project_id: freebuff_lock(&path).unwrap_or_default(),
            pinned: false,
            missing: false,
        };
        self.projects.push(project.clone());
        self.projects.sort_by_key(|a| a.name.to_lowercase());
        self.save();
        Ok(project)
    }

    /// Hide an entry from the list (for a folder that is gone). The folder on
    /// disk is never touched, and the entry is kept in the archive so it comes
    /// back (with its visits) when the folder returns.
    pub fn remove_project(&mut self, path: &str) -> bool {
        let Some(pos) = self.projects.iter().position(|p| p.path == path) else {
            return false;
        };
        let entry = self.projects.remove(pos);
        if !self.archived.iter().any(|p| p.path == entry.path) {
            self.archived.push(entry);
        }
        self.save();
        true
    }

    /// Point a map entry at a new folder for the same project. Visits stay.
    /// Never moves or changes files on disk. If the new folder is already in
    /// the map, merge the old entry's visits into it and drop the duplicate.
    pub fn update_project_path(
        &mut self,
        old_path: &str,
        raw_new: &str,
    ) -> Result<Project, String> {
        let old_path = old_path.trim();
        let raw_new = raw_new.trim();
        if raw_new.is_empty() {
            return Err("Choose a folder path.".into());
        }
        let canonical =
            fs::canonicalize(raw_new).map_err(|_| format!("No such folder: {raw_new}"))?;
        if !canonical.is_dir() {
            return Err(format!("Not a folder: {}", canonical.display()));
        }
        let new_path = canonical.to_string_lossy().to_string();
        let Some(old_pos) = self.projects.iter().position(|p| p.path == old_path) else {
            return Err("That project is not in the map.".into());
        };
        if old_path == new_path {
            return Ok(self.projects[old_pos].clone());
        }
        let old = self.projects[old_pos].clone();
        let id = freebuff_lock(&canonical).unwrap_or_default();
        let other = self
            .projects
            .iter()
            .position(|p| p.path == new_path)
            .filter(|&pos| pos != old_pos);
        if let Some(pos) = other {
            let mut target = self.projects[pos].clone();
            target.visits = target.visits.saturating_add(old.visits);
            target.last_opened_unix = target.last_opened_unix.max(old.last_opened_unix);
            if target.created_unix == 0 {
                target.created_unix = old.created_unix;
            }
            if target.project_id.is_empty() {
                target.project_id = id;
            }
            target.missing = false;
            self.projects[pos] = target.clone();
            self.projects.remove(old_pos);
            self.save();
            return Ok(target);
        }
        let mut entry = old;
        entry.path = new_path;
        entry.project_id = id;
        entry.missing = false;
        self.projects[old_pos] = entry.clone();
        self.save();
        Ok(entry)
    }
}

/// One project from Freebuff Desktop (read-only, never added to the map).
/// `location` is "local" (folder on this disk) or "cloud" (code on codebuff.com).
#[derive(Clone, Debug)]
pub struct FreebuffProject {
    pub name: String,
    pub path: String,
    pub location: String,
}

/// Freebuff Desktop status line for a map project, when it applies.
pub fn freebuff_desktop_status(desk: &[FreebuffProject], path: &str) -> Option<String> {
    desk.iter()
        .filter(|d| d.location == "local")
        .find(|d| folder_contains(path, &d.path))
        .map(|d| format!("Freebuff Desktop · local project · {}", d.name))
}

/// Visible default folder for Freebuff Desktop data: `~/Work/desktop`.
/// Order: `PROJMAP_FREEBUFF_DIR`, then `BUFFDECK_DESKTOP_HOME`, then
/// `~/Work/desktop`. This matches BuffDeck's shared desktop folder.
pub fn freebuff_desktop_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    desktop_dir_from(
        std::env::var("PROJMAP_FREEBUFF_DIR").ok().as_deref(),
        std::env::var("BUFFDECK_DESKTOP_HOME").ok().as_deref(),
        &home,
    )
}

fn desktop_dir_from(projmap: Option<&str>, buffdeck: Option<&str>, home: &str) -> PathBuf {
    for d in [projmap, buffdeck].into_iter().flatten() {
        if !d.trim().is_empty() {
            return PathBuf::from(d.trim());
        }
    }
    PathBuf::from(home).join("Work").join("desktop")
}

/// BuffDeck home folder: `BUFFDECK_HOME` else `~/.config/buffdeck`.
pub fn buffdeck_home() -> PathBuf {
    if let Ok(dir) = std::env::var("BUFFDECK_HOME") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir.trim());
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config").join("buffdeck")
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// BuffDeck CLI binary: `PROJMAP_BUFFDECK_BIN`, else `buffdeck` on PATH.
pub fn buffdeck_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("PROJMAP_BUFFDECK_BIN") {
        if !p.trim().is_empty() {
            return Some(PathBuf::from(p.trim()));
        }
    }
    which("buffdeck")
}

/// BuffDeck message helper: `buffdeck-msg` on PATH, else `<home>/bin/buffdeck-msg`.
pub fn buffdeck_helper() -> Option<PathBuf> {
    if let Some(p) = which("buffdeck-msg") {
        return Some(p);
    }
    let p = buffdeck_home().join("bin").join("buffdeck-msg");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

fn helper_supports_open_folder(helper: &Path) -> bool {
    match std::process::Command::new(helper).arg("help").output() {
        Ok(o) if o.status.success() => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            text.contains("open-folder")
        }
        _ => false,
    }
}

/// True when the helper offers `open-folder` and BuffDeck is running. When
/// BuffDeck is closed the helper still prints `open-folder` in its help, but
/// every call fails, so ProjMap must fall back to `foot + freebuff` instead.
pub fn buffdeck_can_open_folder(helper: &Path, ctl_env: &Path) -> bool {
    helper_supports_open_folder(helper) && ctl_env.is_file()
}

/// True when BuffDeck is running on this PC (its `ctl.env` exists).
/// Other BuffDeck reads are skipped when it is closed: no subprocess wait.
pub fn buffdeck_running() -> bool {
    buffdeck_home().join("ctl.env").is_file()
}

/// True when `buffdeck-msg open-folder <folder>` can work right now.
pub fn buffdeck_supports_open_folder() -> bool {
    if !buffdeck_running() {
        return false;
    }
    buffdeck_helper()
        .map(|h| buffdeck_can_open_folder(&h, &buffdeck_home().join("ctl.env")))
        .unwrap_or(false)
}

/// One BuffDeck account row from `buffdeck --fleet-json` (read-only).
#[derive(Clone, Debug, PartialEq)]
pub struct BuffdeckSession {
    pub name: String,
    pub status: String,
    pub cwd: String,
    pub live: bool,
}

fn parse_fleet_json(text: &str) -> Vec<BuffdeckSession> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(accounts) = v.get("accounts").and_then(|a| a.as_array()) {
        for a in accounts {
            let name = a
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let status = a
                .get("status")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let cwd = a
                .get("cwd")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let live = a.get("live").and_then(|x| x.as_bool()).unwrap_or(false);
            if name.is_empty() && cwd.is_empty() {
                continue;
            }
            out.push(BuffdeckSession {
                name,
                status,
                cwd,
                live,
            });
        }
    }
    out
}

/// Read account status from `buffdeck --fleet-json` (local, read-only).
/// Returns an empty list when BuffDeck is closed, the binary is missing or
/// it prints no JSON. The subprocess can take ~450 ms, so callers run it off
/// the UI thread and only when BuffDeck is running.
pub fn buffdeck_sessions(bin: &Path) -> Vec<BuffdeckSession> {
    if !buffdeck_running() {
        return Vec::new();
    }
    match std::process::Command::new(bin).arg("--fleet-json").output() {
        Ok(o) if o.status.success() => parse_fleet_json(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// One quiet status line for a project folder, matched by session folder.
pub fn buffdeck_line_for(sessions: &[BuffdeckSession], folder: &str) -> Option<String> {
    let hit = sessions
        .iter()
        .find(|s| !s.cwd.is_empty() && s.cwd == folder)?;
    let status = if hit.status.is_empty() {
        "idle"
    } else {
        hit.status.as_str()
    };
    Some(format!("BuffDeck · {} {}", hit.name, status))
}

/// One live Freebuff CLI session from the Freebuff HUD snapshot (read-only).
#[derive(Clone, Debug, PartialEq)]
pub struct HudSession {
    pub id: String,
    pub tmux_session: String,
    pub pid: u32,
    pub project: String,
    pub title: String,
    pub task: String,
    pub status: String,
    pub status_label: String,
    pub status_color: String,
    pub status_icon: String,
    pub account: String,
    pub account_color: String,
    pub cwd: String,
    pub window_title: String,
    pub window_address: String,
    pub working_since: u64,
    pub chat_id: String,
}

fn hud_str(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Parse "#RRGGBB" (or "RRGGBB") into 0xRRGGBB.
pub fn parse_hex_color(text: &str) -> Option<u32> {
    let t = text.trim().trim_start_matches('#');
    if t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
        u32::from_str_radix(t, 16).ok()
    } else {
        None
    }
}

/// Path of the Freebuff HUD snapshot: `$XDG_STATE_HOME/freebuff-hud/status.json`
/// else `~/.local/state/freebuff-hud/status.json`.
pub fn freebuff_hud_state_path() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_STATE_HOME") {
        if !x.trim().is_empty() {
            return PathBuf::from(x.trim())
                .join("freebuff-hud")
                .join("status.json");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("freebuff-hud")
        .join("status.json")
}

/// Parse a Freebuff HUD snapshot. A snapshot older than 15 s (the service is
/// stopped) or a malformed file gives an empty list, so ghost sessions never
/// show up as active development.
pub fn parse_hud_sessions(text: &str, now_ms: u64) -> Vec<HudSession> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let updated = v.get("updatedAt").and_then(|x| x.as_u64()).unwrap_or(0);
    if updated == 0 || now_ms.saturating_sub(updated) > 15_000 || updated > now_ms + 5_000 {
        return Vec::new();
    }
    let Some(arr) = v.get("sessions").and_then(|s| s.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for s in arr {
        let cwd = hud_str(s, "cwd");
        if cwd.is_empty() {
            continue;
        }
        out.push(HudSession {
            id: hud_str(s, "id"),
            tmux_session: hud_str(s, "tmuxSession"),
            pid: s
                .get("pid")
                .and_then(|x| x.as_u64())
                .unwrap_or(0)
                .min(u32::MAX as u64) as u32,
            project: hud_str(s, "project"),
            title: hud_str(s, "title"),
            task: hud_str(s, "task"),
            status: hud_str(s, "status"),
            status_label: hud_str(s, "statusLabel"),
            status_color: hud_str(s, "statusColor"),
            status_icon: hud_str(s, "statusIcon"),
            account: hud_str(s, "accountLabel"),
            account_color: hud_str(s, "accountColor"),
            cwd,
            window_title: hud_str(s, "windowTitle"),
            window_address: hud_str(s, "windowAddress"),
            working_since: s.get("workingSince").and_then(|x| x.as_u64()).unwrap_or(0),
            chat_id: hud_str(s, "chatId"),
        });
    }
    out
}

/// Read live Freebuff CLI sessions from the HUD snapshot (read-only).
pub fn freebuff_hud_sessions() -> Vec<HudSession> {
    let Ok(text) = fs::read_to_string(freebuff_hud_state_path()) else {
        return Vec::new();
    };
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    parse_hud_sessions(&text, now_ms)
}

/// Path of the richer Freebuff Plus reader snapshot (read-only). Honors
/// `FREEBUFF_PLUS_STATE`, then `$XDG_STATE_HOME/freebuff-plus/status.json`,
/// then `~/.local/state/freebuff-plus/status.json`.
pub fn freebuff_plus_state_path() -> PathBuf {
    if let Ok(p) = std::env::var("FREEBUFF_PLUS_STATE") {
        if !p.trim().is_empty() {
            return PathBuf::from(p.trim());
        }
    }
    if let Ok(x) = std::env::var("XDG_STATE_HOME") {
        if !x.trim().is_empty() {
            return PathBuf::from(x.trim())
                .join("freebuff-plus")
                .join("status.json");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("freebuff-plus")
        .join("status.json")
}

/// Read the richer Freebuff Plus snapshot when it exists and is fresh; this is
/// the reader layer for Freebuff CLI chats (like Freebuff Desktop for cloud
/// projects). Falls back to the plain HUD snapshot.
pub fn freebuff_live_sessions() -> Vec<HudSession> {
    if let Ok(text) = fs::read_to_string(freebuff_plus_state_path()) {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let v = parse_hud_sessions(&text, now_ms);
        if !v.is_empty() {
            return v;
        }
    }
    freebuff_hud_sessions()
}

fn folder_contains(cwd: &str, folder: &str) -> bool {
    let c = cwd.trim_end_matches('/');
    let f = folder.trim_end_matches('/');
    if f.is_empty() {
        return false;
    }
    c == f || c.starts_with(&format!("{f}/"))
}

/// A group of live Freebuff sessions that look like duplicates of one chat.
#[derive(Clone, Debug)]
pub struct HudGroup {
    pub key: String,
    pub sessions: Vec<HudSession>,
}

/// Group sessions that are likely the same chat. Match by chat id, then by
/// normalized title inside the same folder, and fall back to the folder alone
/// when no title is available. Groups are sorted by their first session.
pub fn group_hud_sessions(sessions: &[HudSession]) -> Vec<HudGroup> {
    let mut groups: Vec<HudGroup> = Vec::new();
    for s in sessions {
        let key = if !s.chat_id.trim().is_empty() {
            format!("id:{}", s.chat_id.trim())
        } else {
            let t = s.title.trim().to_lowercase();
            if t.is_empty() {
                format!("folder:{}", s.cwd.trim())
            } else {
                format!("folder:{}|title:{}", s.cwd.trim(), t)
            }
        };
        if let Some(g) = groups.iter_mut().find(|g| g.key == key) {
            g.sessions.push(s.clone());
        } else {
            groups.push(HudGroup {
                key,
                sessions: vec![s.clone()],
            });
        }
    }
    groups
}

/// HUD sessions whose working folder is this project or inside it.
pub fn hud_sessions_for(sessions: &[HudSession], folder: &str) -> Vec<HudSession> {
    sessions
        .iter()
        .filter(|s| !s.cwd.is_empty() && folder_contains(&s.cwd, folder))
        .cloned()
        .collect()
}

/// One Hyprland monitor row from `hyprctl -j monitors` (read-only).
#[derive(Clone, Debug, PartialEq)]
pub struct HyprMonitor {
    pub id: i64,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub x: i32,
    pub y: i32,
    pub active_workspace_id: i64,
}

/// One Hyprland client row from `hyprctl -j clients` (read-only).
#[derive(Clone, Debug, PartialEq)]
pub struct HyprClient {
    pub address: String,
    pub title: String,
    pub class: String,
    pub pid: u32,
}

/// Parse `hyprctl -j clients` JSON into client rows. Bad JSON gives an empty list.
pub fn parse_hypr_clients(text: &str) -> Vec<HyprClient> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in arr {
        let address = hud_str(c, "address");
        if address.is_empty() {
            continue;
        }
        out.push(HyprClient {
            address,
            title: hud_str(c, "title"),
            class: hud_str(c, "class"),
            pid: c
                .get("pid")
                .and_then(|x| x.as_u64())
                .unwrap_or(0)
                .min(u32::MAX as u64) as u32,
        });
    }
    out
}

/// Parse `hyprctl -j monitors` JSON into monitor rows. Bad JSON gives an empty list.
pub fn parse_hypr_monitors(text: &str) -> Vec<HyprMonitor> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in arr {
        let name = hud_str(m, "name");
        if name.is_empty() {
            continue;
        }
        let active_ws = m
            .get("activeWorkspace")
            .and_then(|w| w.get("id"))
            .and_then(|x| x.as_i64())
            .unwrap_or(0);
        out.push(HyprMonitor {
            id: m.get("id").and_then(|x| x.as_i64()).unwrap_or(0),
            name,
            width: m.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            height: m.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            scale: m.get("scale").and_then(|x| x.as_f64()).unwrap_or(1.0),
            x: m.get("x").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            y: m.get("y").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            active_workspace_id: active_ws,
        });
    }
    out
}

fn valid_window_address(addr: &str) -> bool {
    let t = addr.trim();
    t.len() >= 3 && t.starts_with("0x") && t[2..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Pick the Hyprland window address for a HUD session: the snapshot address
/// when that window still exists, else the client with the same window title,
/// then a client whose title carries `[Project](Chat title)`.
pub fn window_address_for(clients: &[HyprClient], s: &HudSession) -> Option<String> {
    let addr = s.window_address.trim();
    if valid_window_address(addr)
        && (clients.is_empty() || clients.iter().any(|c| c.address.eq_ignore_ascii_case(addr)))
    {
        return Some(addr.to_string());
    }
    let wt = s.window_title.trim();
    if !wt.is_empty() {
        if let Some(c) = clients.iter().find(|c| c.title.trim() == wt) {
            return Some(c.address.clone());
        }
    }
    if !s.project.is_empty() && !s.title.is_empty() {
        let marker = format!("[{}]({})", s.project, s.title);
        if let Some(c) = clients.iter().find(|c| c.title.contains(&marker)) {
            return Some(c.address.clone());
        }
    }
    if !s.title.is_empty() {
        if let Some(c) = clients.iter().find(|c| c.title.contains(&s.title)) {
            return Some(c.address.clone());
        }
    }
    if s.pid != 0 {
        if let Some(c) = clients.iter().find(|c| c.pid == s.pid) {
            return Some(c.address.clone());
        }
    }
    None
}

/// Hyprland control binary: `PROJMAP_HYPRCTL_BIN`, else `hyprctl`.
pub fn hyprctl_bin() -> PathBuf {
    std::env::var("PROJMAP_HYPRCTL_BIN")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("hyprctl"))
}

fn query_hypr_clients(bin: &Path) -> Option<Vec<HyprClient>> {
    let out = Command::new(bin).args(["-j", "clients"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(parse_hypr_clients(&String::from_utf8_lossy(&out.stdout)))
}

fn hypr_dispatch_ok(out: &std::process::Output) -> bool {
    if !out.status.success() {
        return false;
    }
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .to_lowercase();
    !text.contains("error") && !text.contains("invalid") && !text.contains("unknown")
}

fn run_hypr_dispatch(bin: &Path, arg: &str) -> Result<std::process::Output, String> {
    Command::new(bin)
        .arg("dispatch")
        .arg(arg)
        .output()
        .map_err(|e| format!("Could not run {}: {e}", bin.display()))
}

/// Bring the terminal window of one Freebuff HUD session to the front.
/// Works with Hyprland 0.57 Lua dispatch (`hl.dsp.focus`) and falls back to
/// the older `focuswindow address:` form. Read-only: it only focuses a window.
pub fn focus_hud_session_with(bin: &Path, s: &HudSession) -> Result<String, String> {
    let label = if !s.title.trim().is_empty() {
        s.title.trim().to_string()
    } else if !s.project.trim().is_empty() {
        s.project.trim().to_string()
    } else {
        "Freebuff".to_string()
    };
    let clients = query_hypr_clients(bin);
    let addr = match clients {
        Some(ref list) => window_address_for(list, s)
            .ok_or_else(|| format!("The Freebuff window for \"{label}\" is not open anymore."))?,
        None => {
            let a = s.window_address.trim();
            if !valid_window_address(a) {
                return Err(format!(
                    "Could not find the Freebuff window for \"{label}\". Is Hyprland running?"
                ));
            }
            a.to_string()
        }
    };
    let lua = format!("hl.dsp.focus({{ window = \"address:{addr}\" }})");
    let first_err = match run_hypr_dispatch(bin, &lua) {
        Ok(out) if hypr_dispatch_ok(&out) => {
            return Ok(format!("Brought Freebuff to front: {label}"));
        }
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if err.is_empty() {
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            } else {
                err
            }
        }
        Err(e) => e,
    };
    let classic = format!("focuswindow address:{addr}");
    match run_hypr_dispatch(bin, &classic) {
        Ok(out) if hypr_dispatch_ok(&out) => Ok(format!("Brought Freebuff to front: {label}")),
        Ok(out) => {
            let msg = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let msg = if msg.trim().is_empty() {
                first_err
            } else {
                msg.trim().to_string()
            };
            Err(format!("Could not bring Freebuff to front: {msg}"))
        }
        Err(e) => Err(format!("Could not bring Freebuff to front: {e}")),
    }
}

/// Bring the terminal window of one Freebuff HUD session to the front.
pub fn focus_hud_session(s: &HudSession) -> Result<String, String> {
    focus_hud_session_with(&hyprctl_bin(), s)
}

fn query_hypr_monitors(bin: &Path) -> Option<Vec<HyprMonitor>> {
    let out = Command::new(bin).args(["-j", "monitors"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(parse_hypr_monitors(&String::from_utf8_lossy(&out.stdout)))
}

/// Tile (panel) all given Freebuff HUD session windows into a grid on the
/// active monitor. Floats each window, moves it to its cell and resizes it.
/// Returns a short summary. Read-only: only moves/resizes windows.
pub fn panel_hud_sessions(sessions: &[HudSession]) -> Result<String, String> {
    panel_hud_sessions_with(&hyprctl_bin(), sessions)
}

pub fn panel_hud_sessions_with(bin: &Path, sessions: &[HudSession]) -> Result<String, String> {
    if sessions.is_empty() {
        return Err("No live Freebuff sessions to panel.".to_string());
    }
    let clients = query_hypr_clients(bin).unwrap_or_default();
    let monitors = query_hypr_monitors(bin).unwrap_or_default();
    let mon = monitors.into_iter().next().unwrap_or(HyprMonitor {
        id: 0,
        name: String::new(),
        width: 1920,
        height: 1080,
        scale: 1.0,
        x: 0,
        y: 0,
        active_workspace_id: 0,
    });
    let scale = if mon.scale > 0.0 { mon.scale } else { 1.0 };
    let mw = (mon.width as f64 / scale).round() as i32;
    let mh = (mon.height as f64 / scale).round() as i32;
    let off_x = mon.x;
    let off_y = mon.y;

    let mut addrs: Vec<String> = Vec::new();
    for s in sessions {
        if let Some(a) = window_address_for(&clients, s) {
            if !addrs.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                addrs.push(a);
            }
        }
    }
    if addrs.is_empty() {
        return Err("No open Freebuff windows to panel.".to_string());
    }
    // Never more than 6 at once: an even split up to 6 ways.
    addrs.truncate(6);
    let n = addrs.len();
    let cols = if n <= 1 {
        1
    } else if n <= 4 {
        2
    } else if n <= 9 {
        3
    } else {
        4
    };
    let rows = n.div_ceil(cols);
    let cell_w = (mw / cols as i32).max(200);
    let cell_h = (mh / rows as i32).max(150);

    let mut ok_count = 0usize;
    let mut last_err = String::new();
    for (i, addr) in addrs.iter().enumerate() {
        let col = (i % cols) as i32;
        let row = (i / cols) as i32;
        let x = off_x + col * cell_w;
        let y = off_y + row * cell_h;
        let sel = format!("address:{addr}");
        // Bring to the current workspace first (never leave a chat far away).
        if mon.active_workspace_id > 0 {
            let ws_arg = format!(
                "hl.dsp.window.move({{ workspace = {}, follow = false, window = \"{sel}\" }})",
                mon.active_workspace_id
            );
            let _ = run_hypr_dispatch(bin, &ws_arg);
        }
        // float first
        let float_arg = format!("hl.dsp.window.float({{ action = \"set\", window = \"{sel}\" }})");
        let _ = run_hypr_dispatch(bin, &float_arg);
        let move_arg = format!("hl.dsp.window.move({{ x = {x}, y = {y}, window = \"{sel}\" }})");
        match run_hypr_dispatch(bin, &move_arg) {
            Ok(out) if hypr_dispatch_ok(&out) => ok_count += 1,
            Ok(out) => {
                let msg = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                if !msg.trim().is_empty() {
                    last_err = msg.trim().to_string();
                }
            }
            Err(e) => last_err = e,
        }
        let resize_arg =
            format!("hl.dsp.window.resize({{ x = {cell_w}, y = {cell_h}, window = \"{sel}\" }})");
        let _ = run_hypr_dispatch(bin, &resize_arg);
    }
    if ok_count == 0 {
        return Err(if last_err.is_empty() {
            "Could not panel the Freebuff windows.".to_string()
        } else {
            format!("Could not panel the Freebuff windows: {last_err}")
        });
    }
    Ok(format!(
        "Paned {} Freebuff session(s) into a {}x{} grid.",
        ok_count, cols, rows
    ))
}

fn legacy_freebuff_state_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".config")
        .join("freebuff-desktop")
        .join("state.json")
}

/// Prefer `~/Work/desktop/state.json`. Read the old hidden folder too when
/// the new folder has no index yet, so existing desktop projects stay visible.
pub fn freebuff_state_path() -> PathBuf {
    let primary = freebuff_desktop_dir().join("state.json");
    if primary.exists() {
        return primary;
    }
    let legacy = legacy_freebuff_state_path();
    if legacy.exists() {
        return legacy;
    }
    primary
}

/// Read all Freebuff Desktop projects (local folders and cloud projects) from
/// the state index (read-only). Only `name`, `location` and the folder path
/// are used. Account ids and tokens are ignored. Falls back to `state.json.bak`
/// when the main file is missing or broken, and scans `local-projects/` so a
/// bad index never hides a folder. Returns an empty list when nothing is found.
pub fn freebuff_projects(state_path: &Path) -> Vec<FreebuffProject> {
    let mut out: Vec<FreebuffProject> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut candidates: Vec<PathBuf> = vec![state_path.to_path_buf()];
    if let Some(name) = state_path.file_name().and_then(|n| n.to_str()) {
        candidates.push(state_path.with_file_name(format!("{name}.bak")));
    }
    let value = candidates.iter().find_map(|candidate| {
        let text = fs::read_to_string(candidate).ok()?;
        serde_json::from_str::<serde_json::Value>(&text).ok()
    });
    if let Some(value) = value {
        if let Some(map) = value.get("projects").and_then(|p| p.as_object()) {
            for (path, rec) in map {
                let location = rec
                    .get("location")
                    .and_then(|l| l.as_str())
                    .unwrap_or("local")
                    .to_string();
                let name = rec
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let name = if name.is_empty() {
                    Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("project")
                        .to_string()
                } else {
                    name
                };
                if !seen.insert(path.clone()) {
                    continue;
                }
                out.push(FreebuffProject {
                    name,
                    path: path.clone(),
                    location,
                });
            }
        }
    }
    // Also scan the local-projects folder, so a missing or broken state.json
    // never hides a project folder.
    if let Some(dir) = state_path.parent().map(|p| p.join("local-projects")) {
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let path = ent.path();
                if !path.is_dir() {
                    continue;
                }
                let path_str = path.to_string_lossy().to_string();
                if !seen.insert(path_str.clone()) {
                    continue;
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("project")
                    .to_string();
                out.push(FreebuffProject {
                    name,
                    path: path_str,
                    location: "local".into(),
                });
            }
        }
    }
    // And scan direct project folders in the desktop directory itself (the
    // visible layout `~/Work/desktop/<project>`), skipping app data folders.
    if let Some(dir) = state_path.parent() {
        if let Ok(rd) = fs::read_dir(dir) {
            for ent in rd.flatten() {
                if !ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let name = ent.file_name().to_string_lossy().to_string();
                if name.starts_with('.')
                    || name.starts_with("state.json")
                    || name == "local-projects"
                    || name == "cloud-projects"
                    || name == "projects"
                {
                    continue;
                }
                let folder = ent.path();
                if !has_marker(&folder) && !has_direct_files(&folder) {
                    continue;
                }
                let path_str = folder.to_string_lossy().to_string();
                if !seen.insert(path_str.clone()) {
                    continue;
                }
                out.push(FreebuffProject {
                    name,
                    path: path_str,
                    location: "local".into(),
                });
            }
        }
    }
    out.sort_by(|a, b| {
        let rank = |loc: &str| if loc == "local" { 0 } else { 1 };
        rank(&a.location)
            .cmp(&rank(&b.location))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then(a.path.cmp(&b.path))
    });
    out
}

/// Read the Freebuff project id from `.freebuff/project-id` (read-only).
/// BuffDeck and Bufferx use this same id as the stable project identity.
/// ProjMap never changes or removes this file.
pub fn freebuff_lock(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path.join(".freebuff").join("project-id")).ok()?;
    let id = text.trim().to_string();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

/// Find a different folder that carries the same `.freebuff/project-id`.
/// `candidates` are (folder path, project id) pairs. Never moves anything.
pub fn moved_path_for(old: &Project, candidates: &[(String, String)]) -> Option<String> {
    let id = old.project_id.trim();
    if id.is_empty() {
        return None;
    }
    candidates
        .iter()
        .find(|(path, cid)| {
            path != &old.path
                && !cid.trim().is_empty()
                && cid.trim().eq_ignore_ascii_case(id)
                && Path::new(path).is_dir()
        })
        .map(|(path, _)| path.clone())
}

/// Bufferx config folder: `PROJMAP_FBX_DIR`, else `XDG_CONFIG_HOME/fbx`,
/// else `~/.config/fbx`. Read-only in ProjMap.
pub fn fbx_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let override_dir = std::env::var("PROJMAP_FBX_DIR").ok();
    fbx_dir_from(override_dir.as_deref(), xdg.as_deref(), &home)
}

fn fbx_dir_from(projmap: Option<&str>, xdg: Option<&str>, home: &str) -> PathBuf {
    if let Some(d) = projmap.map(str::trim).filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    if let Some(d) = xdg.map(str::trim).filter(|d| !d.is_empty()) {
        return PathBuf::from(d).join("fbx");
    }
    PathBuf::from(home).join(".config").join("fbx")
}

/// Path to Bufferx's registry file (read-only).
pub fn fbx_registry_path() -> PathBuf {
    fbx_dir().join("registry.json")
}

/// One project record from Bufferx's registry and live-copy records.
#[derive(Clone, Debug, PartialEq)]
pub struct FbxProject {
    pub name: String,
    pub path: String,
    pub id: String,
    pub policy: String,
    pub home_pc: String,
    pub live_copy_pc: String,
}

#[derive(Clone, Debug, Default)]
struct FbxLiveCopy {
    project_id: String,
    project: String,
    home_pc: String,
    home_path: String,
    live_pc: String,
}

fn norm_path_key(p: &str) -> String {
    p.replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn load_fbx_live_copies(dir: &Path) -> Vec<FbxLiveCopy> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for ent in rd.flatten() {
        if !ent.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        if ent.path().extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(ent.path()) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let field = |k: &str| {
            v.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let mut live_pc = String::new();
        if let Some(copies) = v.get("copies").and_then(|c| c.as_array()) {
            for c in copies {
                let role = c.get("role").and_then(|r| r.as_str()).unwrap_or("");
                let pc = c.get("pc").and_then(|r| r.as_str()).unwrap_or("").trim();
                if role.eq_ignore_ascii_case("home") && !pc.is_empty() {
                    live_pc = pc.to_string();
                    break;
                }
            }
        }
        let rec = FbxLiveCopy {
            project_id: field("project_id"),
            project: field("project"),
            home_pc: field("home_pc"),
            home_path: field("home_path"),
            live_pc,
        };
        if !rec.project_id.is_empty() || !rec.home_path.is_empty() || !rec.project.is_empty() {
            out.push(rec);
        }
    }
    out
}

/// Read Bufferx's registry read-only (`registry.json` + `live-copy/*.json`).
/// Returns an empty list when the files are missing or broken. Only project
/// identity, policy, home PC and live-copy PC are used. Never writes.
pub fn fbx_projects(registry_path: &Path) -> Vec<FbxProject> {
    let Ok(text) = fs::read_to_string(registry_path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let Some(arr) = value.get("projects").and_then(|p| p.as_array()) else {
        return Vec::new();
    };
    let live_dir = std::env::var("FBX_LIVE_COPY_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            registry_path
                .parent()
                .map(|p| p.join("live-copy"))
                .unwrap_or_else(|| PathBuf::from("live-copy"))
        });
    let records = load_fbx_live_copies(&live_dir);
    let mut out = Vec::new();
    for p in arr {
        let field = |k: &str| {
            p.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let name = field("name");
        let path = field("path");
        let id = field("id");
        if name.is_empty() && path.is_empty() && id.is_empty() {
            continue;
        }
        let policy = field("policy");
        let home_pc = field("home_pc");
        let rec = records.iter().find(|r| {
            (!id.is_empty() && !r.project_id.is_empty() && r.project_id.eq_ignore_ascii_case(&id))
                || (!path.is_empty()
                    && !r.home_path.is_empty()
                    && norm_path_key(&r.home_path) == norm_path_key(&path))
                || (id.is_empty()
                    && !name.is_empty()
                    && !r.project.is_empty()
                    && r.project.eq_ignore_ascii_case(&name))
        });
        let live_copy_pc = rec
            .map(|r| {
                if !r.live_pc.is_empty() {
                    r.live_pc.clone()
                } else {
                    r.home_pc.clone()
                }
            })
            .filter(|s| !s.is_empty())
            .or_else(|| (!home_pc.is_empty()).then(|| home_pc.clone()))
            .unwrap_or_default();
        let home_pc = if home_pc.is_empty() {
            rec.map(|r| r.home_pc.clone()).unwrap_or_default()
        } else {
            home_pc
        };
        let name = if name.is_empty() {
            path.rsplit(['/', '\\'])
                .next()
                .unwrap_or("project")
                .to_string()
        } else {
            name
        };
        out.push(FbxProject {
            name,
            path,
            id,
            policy,
            home_pc,
            live_copy_pc,
        });
    }
    out
}

/// One quiet Bufferx line for a project, matched by `.freebuff/project-id`
/// first and folder path second. Returns None when nothing matches.
pub fn fbx_line_for(
    projects: &[FbxProject],
    project_id: Option<&str>,
    folder: &str,
) -> Option<String> {
    let pid = project_id.map(str::trim).filter(|s| !s.is_empty());
    let folder_key = norm_path_key(folder);
    let hit = projects.iter().find(|p| {
        pid.map(|id| !p.id.is_empty() && p.id.eq_ignore_ascii_case(id))
            .unwrap_or(false)
            || (!p.path.is_empty() && norm_path_key(&p.path) == folder_key)
    })?;
    let mut parts: Vec<String> = Vec::new();
    if !hit.home_pc.is_empty() {
        parts.push(format!("home PC: {}", hit.home_pc));
    }
    if !hit.policy.is_empty() && !hit.policy.eq_ignore_ascii_case("unknown") {
        parts.push(format!("policy: {}", hit.policy));
    }
    if !hit.live_copy_pc.is_empty() {
        parts.push(format!("live copy: {}", hit.live_copy_pc));
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("Bufferx · {}", parts.join(" · ")))
    }
}

/// Cached token totals for one Freebuff CLI project folder. `files` is the
/// chat-log fingerprint (chat folder, log mtime seconds, log size); when it
/// matches, the cached usage is reused without reading the logs again.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TokenCacheEntry {
    #[serde(default)]
    pub files: Vec<(String, u64, u64)>,
    #[serde(default)]
    pub usage: TokenUsage,
}

/// Token totals from Freebuff CLI (manicode) chat log summary calls.
/// The logs store `input_tokens`, `cached_input_tokens` and `output_tokens`
/// only on "Conversation summary completed" events. These are real numbers
/// for summary calls, not for the whole chat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub cached_input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    /// "Conversation summary completed" calls with real token counts.
    #[serde(default)]
    pub calls: u64,
    /// Freebuff CLI chats with a log file (with or without summary calls).
    #[serde(default)]
    pub chats: u64,
    /// User messages sent in Freebuff CLI chats (send-message events).
    #[serde(default)]
    pub messages: u64,
    /// Newest log file time for this project (unix seconds, 0 when unknown).
    #[serde(default)]
    pub last_ts: u64,
}

impl TokenUsage {
    pub fn total(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }

    /// True when the logs have at least one summary call with token counts.
    pub fn has_tokens(&self) -> bool {
        self.calls > 0
    }

    /// True when the logs have any chats, messages or token counts.
    pub fn has_activity(&self) -> bool {
        self.calls > 0 || self.chats > 0 || self.messages > 0
    }

    pub fn merge(&mut self, other: &TokenUsage) {
        self.input_tokens += other.input_tokens;
        self.cached_input_tokens += other.cached_input_tokens;
        self.output_tokens += other.output_tokens;
        self.calls += other.calls;
        self.chats += other.chats;
        self.messages += other.messages;
        self.last_ts = self.last_ts.max(other.last_ts);
    }
}

/// Freebuff CLI (manicode) chat log folder. `PROJMAP_MANICODE_DIR` overrides it.
pub fn manicode_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PROJMAP_MANICODE_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config")
        });
    base.join("manicode").join("projects")
}

/// Fast byte search: avoids UTF-8 validation and string allocation for
/// every log line in big logs.
fn has_bytes(hay: &[u8], needle: &[u8]) -> bool {
    let n = needle.len();
    if n == 0 {
        return true;
    }
    if n > hay.len() {
        return false;
    }
    let first = needle[0];
    let last = hay.len() - n;
    let mut i = 0;
    while i <= last {
        if hay[i] == first && &hay[i..i + n] == needle {
            return true;
        }
        i += 1;
    }
    false
}

/// Cheap fingerprint of the chat logs in one manicode project folder:
/// chat folder name, log mtime (seconds) and log size, sorted by name.
fn chat_log_fingerprint(dir: &Path) -> Vec<(String, u64, u64)> {
    let mut out = Vec::new();
    let Ok(chats) = fs::read_dir(dir.join("chats")) else {
        return out;
    };
    for chat in chats.flatten() {
        let log = chat.path().join("log.jsonl");
        let Ok(meta) = fs::metadata(&log) else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push((
            chat.file_name().to_string_lossy().to_string(),
            mtime,
            meta.len(),
        ));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Cache key for one manicode folder: depends on the log folder too.
pub fn token_cache_key(manicode: &Path, key: &str) -> String {
    format!("{}::{key}", manicode.display())
}

/// Read token totals from every chat log under one manicode project folder.
/// Only summary-completion events with real token fields are counted.
pub fn token_usage_in_dir(dir: &Path) -> TokenUsage {
    use std::io::BufRead;
    let mut out = TokenUsage::default();
    let Ok(chats) = fs::read_dir(dir.join("chats")) else {
        return out;
    };
    for chat in chats.flatten() {
        let log = chat.path().join("log.jsonl");
        let Ok(file) = fs::File::open(&log) else {
            continue;
        };
        out.chats += 1;
        if let Ok(meta) = fs::metadata(&log) {
            if let Ok(modified) = meta.modified() {
                if let Ok(secs) = modified.duration_since(UNIX_EPOCH) {
                    out.last_ts = out.last_ts.max(secs.as_secs());
                }
            }
        }
        // Stream the log line by line: no full-file copy in memory.
        let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
        let mut buf: Vec<u8> = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let bytes = &buf[..];
            if has_bytes(bytes, b"[send-message]")
                && has_bytes(bytes, b"Sending message with sdk run config")
            {
                out.messages += 1;
                continue;
            }
            if !has_bytes(bytes, b"Conversation summary") || !has_bytes(bytes, b"\"input_tokens\"")
            {
                continue;
            }
            let Ok(line) = std::str::from_utf8(bytes) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let msg = value.get("msg").and_then(|m| m.as_str()).unwrap_or("");
            if !msg.starts_with("Conversation summary") {
                continue;
            }
            let Some(data) = value.get("data") else {
                continue;
            };
            let Some(input) = data.get("input_tokens").and_then(|v| v.as_u64()) else {
                continue;
            };
            out.input_tokens += input;
            out.cached_input_tokens += data
                .get("cached_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            out.output_tokens += data
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            out.calls += 1;
        }
    }
    out
}

/// Token use per project path, matched by folder name or project id, with a
/// chat-log fingerprint cache. Unchanged log folders are not read again.
/// Only reads local Freebuff CLI chat logs; nothing is written.
pub fn token_usage_many_cached(
    projects: &[Project],
    manicode: &Path,
    prev: &HashMap<String, TokenCacheEntry>,
) -> (
    HashMap<String, TokenUsage>,
    HashMap<String, TokenCacheEntry>,
) {
    let mut out: HashMap<String, TokenUsage> = HashMap::new();
    let mut cache: HashMap<String, TokenCacheEntry> = HashMap::new();
    let Ok(rd) = fs::read_dir(manicode) else {
        return (out, cache);
    };
    let mut dirs: HashMap<String, PathBuf> = HashMap::new();
    for ent in rd.flatten() {
        let path = ent.path();
        if path.is_dir() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                dirs.insert(name.to_string(), path);
            }
        }
    }
    // Read each matched chat-log folder once, in parallel.
    let mut needed: Vec<String> = Vec::new();
    for p in projects {
        let base = Path::new(&p.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        for key in [base, p.project_id.as_str()] {
            if !key.is_empty() && dirs.contains_key(key) && !needed.iter().any(|k| k == key) {
                needed.push(key.to_string());
            }
        }
    }
    let entries = crate::stats::parallel_map(&needed, |key| {
        let dir = &dirs[key];
        let cache_key = token_cache_key(manicode, key);
        let files = chat_log_fingerprint(dir);
        if let Some(old) = prev.get(&cache_key) {
            if old.files == files && !files.is_empty() {
                return (key.clone(), cache_key, old.usage.clone(), old.clone());
            }
        }
        let usage = token_usage_in_dir(dir);
        let entry = TokenCacheEntry {
            files,
            usage: usage.clone(),
        };
        (key.clone(), cache_key, usage, entry)
    });
    let mut per_key: HashMap<String, TokenUsage> = HashMap::new();
    for (key, cache_key, usage, entry) in entries {
        per_key.insert(key, usage);
        cache.insert(cache_key, entry);
    }
    for p in projects {
        let base = Path::new(&p.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let mut usage = TokenUsage::default();
        let mut seen: Vec<&str> = Vec::new();
        for key in [base, p.project_id.as_str()] {
            if key.is_empty() || seen.contains(&key) {
                continue;
            }
            seen.push(key);
            if let Some(u) = per_key.get(key) {
                usage.merge(u);
            }
        }
        if usage.has_activity() {
            out.insert(p.path.clone(), usage);
        }
    }
    (out, cache)
}

/// Token use per project path, matched by folder name or project id.
/// Only reads local Freebuff CLI chat logs; nothing is written.
#[allow(dead_code)]
pub fn token_usage_many(projects: &[Project], manicode: &Path) -> HashMap<String, TokenUsage> {
    token_usage_many_cached(projects, manicode, &HashMap::new()).0
}

#[cfg(test)]
mod token_tests {
    use super::*;

    #[test]
    fn token_usage_reads_summary_calls_only() {
        let root = std::env::temp_dir().join(format!(
            "projmap-tokens-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let chat = root
            .join("manicode")
            .join("projmap")
            .join("chats")
            .join("c1");
        fs::create_dir_all(&chat).unwrap();
        let log = chat.join("log.jsonl");
        let lines = [
            "{\"msg\":\"Start step\",\"data\":{\"contextTokenCount\":100}}",
            "{\"msg\":\"[send-message] Sending message with sdk run config\",\"data\":{}}",
            "{\"msg\":\"Conversation summary completed\",\"data\":{\"input_tokens\":1000,\"cached_input_tokens\":900,\"output_tokens\":50}}",
            "{\"msg\":\"Conversation summary completed\",\"data\":{\"input_tokens\":500,\"cached_input_tokens\":400,\"output_tokens\":25}}",
            "not json with \"input_tokens\"",
        ];
        fs::write(&log, lines.join("\n")).unwrap();
        // A chat with a log but no summary calls still counts as a chat.
        let quiet = root
            .join("manicode")
            .join("projmap")
            .join("chats")
            .join("c2");
        fs::create_dir_all(&quiet).unwrap();
        fs::write(quiet.join("log.jsonl"), "{\"msg\":\"opened\"}\n").unwrap();
        let dir = root.join("manicode").join("projmap");
        let usage = token_usage_in_dir(&dir);
        assert_eq!(usage.calls, 2);
        assert_eq!(usage.chats, 2);
        assert_eq!(usage.messages, 1);
        assert_eq!(usage.input_tokens, 1500);
        assert_eq!(usage.cached_input_tokens, 1300);
        assert_eq!(usage.output_tokens, 75);
        assert_eq!(usage.total(), 1575);
        assert!(usage.has_tokens());
        assert!(usage.last_ts > 0);
        let projects = vec![Project {
            name: "projmap".into(),
            path: "/tmp/elsewhere/projmap".into(),
            ..Default::default()
        }];
        let many = token_usage_many(&projects, &root.join("manicode"));
        assert_eq!(many.values().next().unwrap().total(), 1575);
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "projmap-test-{}-{}-{}",
            tag,
            std::process::id(),
            unix_now()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn names_are_validated() {
        assert!(validate_name("projmap").is_ok());
        assert!(validate_name("my-app_2.0").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name("..hidden").is_err());
        assert!(validate_name("has space").is_err());
        assert!(validate_name("a/b").is_err());
    }

    #[test]
    fn github_links_are_normalised() {
        assert_eq!(
            gh_link("git@github.com:me/demo.git"),
            "https://github.com/me/demo"
        );
        assert_eq!(
            gh_link("https://github.com/me/demo.git"),
            "https://github.com/me/demo"
        );
        assert_eq!(
            gh_link("ssh://git@github.com/me/demo.git"),
            "https://github.com/me/demo"
        );
        assert_eq!(
            gh_link("https://gitlab.com/me/demo"),
            "https://gitlab.com/me/demo"
        );
        assert_eq!(gh_link(""), "");
    }

    #[test]
    fn origin_url_is_parsed() {
        let cfg = "[remote \"upstream\"]\nurl = https://example.com/up\n[remote \"origin\"]\nurl = git@github.com:me/demo.git\n";
        assert_eq!(parse_origin_url(cfg), "git@github.com:me/demo.git");
    }

    #[test]
    fn git_detail_reads_upstream_distance_and_changes() {
        let root = temp_root("git-detail");
        let remote = temp_root("git-detail-remote");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&remote).unwrap();
        run_git(&remote, &["init", "--bare", "-q"]).unwrap();
        run_git(&root, &["init", "-q"]).unwrap();
        run_git(&root, &["config", "user.email", "test@example.com"]).unwrap();
        run_git(&root, &["config", "user.name", "Test"]).unwrap();
        fs::write(root.join("README.md"), "# hi\n").unwrap();
        run_git(&root, &["add", "README.md"]).unwrap();
        run_git(&root, &["commit", "-q", "-m", "First"]).unwrap();
        let no_upstream = git_detail(&root);
        assert!(!no_upstream.has_upstream);
        assert_eq!(no_upstream.ahead, 0);
        assert_eq!(no_upstream.dirty_files, 0);
        assert!(no_upstream.last_commit_ts > 0);
        assert!(!no_upstream.last_commit_date.is_empty());
        run_git(
            &root,
            &["remote", "add", "origin", &remote.to_string_lossy()],
        )
        .unwrap();
        run_git(&root, &["push", "-q", "-u", "origin", "HEAD"]).unwrap();
        fs::write(root.join("README.md"), "# hi again\n").unwrap();
        run_git(&root, &["add", "README.md"]).unwrap();
        run_git(&root, &["commit", "-q", "-m", "Second"]).unwrap();
        fs::write(root.join("scratch.txt"), "draft\n").unwrap();
        let info = git_info(&root);
        assert!(info.remote.contains("git-detail-remote"));
        let detail = git_detail(&root);
        assert!(detail.has_upstream);
        assert_eq!(detail.ahead, 1);
        assert_eq!(detail.behind, 0);
        assert_eq!(detail.dirty_files, 1);
        assert!(detail.last_commit_ts >= no_upstream.last_commit_ts);
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&remote);
    }

    #[test]
    fn freebuff_desktop_status_matches_local_projects_only() {
        let desk = vec![
            FreebuffProject {
                name: "demo".into(),
                path: "/work/desktop/demo".into(),
                location: "local".into(),
            },
            FreebuffProject {
                name: "cloudy".into(),
                path: "".into(),
                location: "cloud".into(),
            },
        ];
        assert_eq!(
            freebuff_desktop_status(&desk, "/work/desktop/demo").as_deref(),
            Some("Freebuff Desktop · local project · demo")
        );
        assert_eq!(
            freebuff_desktop_status(&desk, "/work/desktop/demo/sub").as_deref(),
            Some("Freebuff Desktop · local project · demo")
        );
        assert!(freebuff_desktop_status(&desk, "/other/project").is_none());
        assert!(freebuff_desktop_status(&[], "/work/desktop/demo").is_none());
    }

    #[test]
    fn create_project_writes_structure_and_map() {
        let root = temp_root("create");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("demo").expect("create project");
        let dir = Path::new(&p.path);
        assert!(dir.join("README.md").is_file());
        assert!(dir.join("AGENTS.md").is_file());
        assert!(dir.join("TODO.md").is_file());
        assert!(dir.join(".git").is_dir());
        assert!(reg.map_file.is_file());
        let text = fs::read_to_string(&reg.map_file).unwrap();
        assert!(text.contains("demo"));

        let info = git_info(dir);
        assert!(info.is_repo);
        assert!(!info.branch.is_empty());
        assert!(checks(dir).all_ok());

        // Reloading from the map file finds the project.
        let again = Registry::load_from(root.clone());
        assert_eq!(again.projects.len(), 1);
        assert_eq!(again.projects[0].name, "demo");

        // Creating the same name again is refused.
        let mut again = again;
        assert!(again.create_project("demo").is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn structure_repair_only_adds_missing_files() {
        let root = temp_root("repair");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("fixme").unwrap();
        let dir = Path::new(&p.path);
        fs::write(dir.join("README.md"), "custom readme\n").unwrap();
        fs::remove_file(dir.join("TODO.md")).unwrap();

        let added = ensure_structure(dir, "fixme").unwrap();
        assert_eq!(added, vec!["TODO.md".to_string()]);
        assert_eq!(
            fs::read_to_string(dir.join("README.md")).unwrap(),
            "custom readme\n"
        );
        assert!(checks(dir).all_ok());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn existing_folders_are_synced_into_map() {
        let root = temp_root("sync");
        fs::create_dir_all(root.join("manual")).unwrap();
        fs::write(root.join("manual").join("README.md"), "# manual\n").unwrap();
        let reg = Registry::load_from(root.clone());
        assert_eq!(reg.projects.len(), 1);
        assert_eq!(reg.projects[0].name, "manual");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn touch_updates_frecency_in_map() {
        let root = temp_root("touch");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("busy").unwrap();
        reg.touch(&p.path);
        reg.touch(&p.path);
        let again = Registry::load_from(root.clone());
        let saved = again
            .projects
            .iter()
            .find(|q| q.path == p.path)
            .expect("saved project");
        assert_eq!(saved.visits, 2);
        assert!(saved.last_opened_unix > 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn freebuff_project_id_is_read_only() {
        let root = temp_root("lock");
        let dir = root.join("locked");
        fs::create_dir_all(dir.join(".freebuff")).unwrap();
        fs::write(dir.join(".freebuff").join("project-id"), "abc-123\n").unwrap();
        assert_eq!(freebuff_lock(&dir), Some("abc-123".to_string()));
        // Reading the id never changes or removes the file.
        assert_eq!(freebuff_lock(&dir), Some("abc-123".to_string()));
        assert!(dir.join(".freebuff").join("project-id").is_file());
        fs::remove_file(dir.join(".freebuff").join("project-id")).unwrap();
        assert_eq!(freebuff_lock(&dir), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn desktop_dir_prefers_projmap_then_buffdeck_then_work() {
        assert_eq!(
            desktop_dir_from(Some("/a"), Some("/b"), "/home/me"),
            PathBuf::from("/a")
        );
        assert_eq!(
            desktop_dir_from(None, Some("/b"), "/home/me"),
            PathBuf::from("/b")
        );
        assert_eq!(
            desktop_dir_from(Some("  "), Some(""), "/home/me"),
            PathBuf::from("/home/me/Work/desktop")
        );
    }

    #[test]
    fn fleet_json_gives_one_session_line_per_folder() {
        let text = r#"{
          "accounts": [
            {"slot": 0, "name": "A2", "status": "working", "live": true, "cwd": "/home/me/Projects/demo"},
            {"slot": 1, "name": "", "status": "offline", "live": false, "cwd": null}
          ]
        }"#;
        let list = parse_fleet_json(text);
        assert_eq!(list.len(), 1);
        assert_eq!(
            buffdeck_line_for(&list, "/home/me/Projects/demo").as_deref(),
            Some("BuffDeck · A2 working")
        );
        assert_eq!(buffdeck_line_for(&list, "/home/me/Projects/other"), None);
        assert!(parse_fleet_json("not json").is_empty());
    }

    #[test]
    fn open_folder_is_detected_from_the_helper_help() {
        let root = temp_root("helper");
        fs::create_dir_all(&root).unwrap();
        // Committed fixture scripts, not scripts written here: a file that was
        // just open for writing can hit ETXTBSY when another parallel test
        // forks before its child execs.
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let yes = fixtures.join("helper-open-folder.sh");
        let no = fixtures.join("helper-list.sh");
        assert!(helper_supports_open_folder(&yes));
        assert!(!helper_supports_open_folder(&no));
        assert!(!helper_supports_open_folder(&root.join("missing.sh")));
        // The helper can only open a folder while BuffDeck is running (ctl.env).
        let ctl = root.join("ctl.env");
        assert!(!buffdeck_can_open_folder(&yes, &ctl));
        fs::write(&ctl, "port=1\n").unwrap();
        assert!(buffdeck_can_open_folder(&yes, &ctl));
        assert!(!buffdeck_can_open_folder(&no, &ctl));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pin_toggle_respects_the_limit_and_persists() {
        let root = temp_root("pins");
        let mut reg = Registry::load_from(root.clone());
        let mut paths = Vec::new();
        for name in ["one", "two", "three", "four", "five"] {
            paths.push(reg.create_project(name).unwrap().path);
        }
        for p in paths.iter().take(MAX_PINNED) {
            assert_eq!(reg.toggle_pin(p), Ok(true));
        }
        let err = reg.toggle_pin(&paths[MAX_PINNED]).unwrap_err();
        assert!(err.contains("up to 4"), "unexpected error: {err}");
        // Unpin one, then the fifth pin works.
        assert_eq!(reg.toggle_pin(&paths[0]), Ok(false));
        assert_eq!(reg.toggle_pin(&paths[MAX_PINNED]), Ok(true));
        assert!(reg.toggle_pin("/no/such/project").is_err());
        let reloaded = Registry::load_from(root.clone());
        let pinned: Vec<&str> = reloaded
            .projects
            .iter()
            .filter(|p| p.pinned)
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(pinned, vec!["five", "four", "three", "two"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hud_sessions_are_fresh_and_match_subfolders() {
        let json = r##"{"version":1,"updatedAt":100000,"sessions":[
            {"id":"fb-1","tmuxSession":"fb-1","pid":42,"project":"Work","title":"Opening Work","task":"fix the build","status":"working","statusLabel":"working","statusColor":"#FBBF24","statusIcon":"🟡","cwd":"/home/me/Work","accountLabel":"A1","accountColor":"#22D3EE","windowTitle":"🟡 [Work](Opening Work) → fix the build(A1)","windowAddress":"0xabc","workingSince":99000,"chatId":"c1"},
            {"project":"lan-mouse","title":"F1 toggle","status":"done","cwd":"/home/me/Work/lan-mouse","accountLabel":"A2"}
        ]}"##;
        let fresh = parse_hud_sessions(json, 105000);
        assert_eq!(fresh.len(), 2);
        assert_eq!(fresh[0].title, "Opening Work");
        assert_eq!(fresh[0].task, "fix the build");
        assert_eq!(fresh[0].status_label, "working");
        assert_eq!(fresh[0].status_color, "#FBBF24");
        assert_eq!(fresh[0].account_color, "#22D3EE");
        assert_eq!(fresh[0].window_address, "0xabc");
        assert_eq!(fresh[0].pid, 42);
        assert_eq!(fresh[0].working_since, 99000);
        assert_eq!(fresh[1].status, "done");
        assert!(
            parse_hud_sessions(json, 200000).is_empty(),
            "stale snapshot"
        );
        assert!(parse_hud_sessions("not json", 105000).is_empty());
        let in_work = hud_sessions_for(&fresh, "/home/me/Work");
        assert_eq!(in_work.len(), 2);
        let in_lan = hud_sessions_for(&fresh, "/home/me/Work/lan-mouse");
        assert_eq!(in_lan.len(), 1);
        assert_eq!(in_lan[0].title, "F1 toggle");
        assert!(hud_sessions_for(&fresh, "/home/me/Workshop").is_empty());
        assert_eq!(parse_hex_color("#FBBF24"), Some(0xFBBF24));
        assert_eq!(parse_hex_color("22d3ee"), Some(0x22D3EE));
        assert_eq!(parse_hex_color("nope"), None);
    }

    #[test]
    fn focus_hud_session_uses_lua_dispatch_and_title_fallback() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_root("focus");
        fs::create_dir_all(&root).unwrap();
        let clients = root.join("clients.json");
        fs::write(
            &clients,
            r#"[{"address":"0xaaa","title":"other","class":"foot","pid":1},{"address":"0xbbb","title":"🟡 [proj](Fix it) → task(A1)","class":"foot","pid":2}]"#,
        )
        .unwrap();
        let write_script = |name: &str, log: &std::path::Path, lua_ok: bool| {
            let script = root.join(name);
            let body = if lua_ok {
                format!(
                    "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"-j\" ] && [ \"$2\" = \"clients\" ]; then cat '{}'; exit 0; fi\nif [ \"$1\" = \"dispatch\" ]; then printf 'ok\\n'; exit 0; fi\nexit 1\n",
                    log.display(),
                    clients.display()
                )
            } else {
                format!(
                    "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"-j\" ] && [ \"$2\" = \"clients\" ]; then cat '{}'; exit 0; fi\nif [ \"$1\" = \"dispatch\" ]; then case \"$2\" in hl.*) printf 'error\\n' >&2; exit 7;; *) printf 'ok\\n'; exit 0;; esac; fi\nexit 1\n",
                    log.display(),
                    clients.display()
                )
            };
            fs::write(&script, body).unwrap();
            let mut perms = fs::metadata(&script).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&script, perms).unwrap();
            script
        };
        let log = root.join("calls.log");
        let script = write_script("hyprctl", &log, true);
        let session = HudSession {
            id: "fb-1".into(),
            tmux_session: "fb-1".into(),
            pid: 20,
            project: "proj".into(),
            title: "Fix it".into(),
            task: "task".into(),
            status: "working".into(),
            status_label: "working".into(),
            status_color: "#FBBF24".into(),
            status_icon: "🟡".into(),
            account: "A1".into(),
            account_color: "#22D3EE".into(),
            cwd: "/tmp/proj".into(),
            window_title: "🟡 [proj](Fix it) → task(A1)".into(),
            window_address: "0xstale".into(),
            working_since: 0,
            chat_id: String::new(),
        };
        let msg = focus_hud_session_with(&script, &session).unwrap();
        assert!(msg.contains("Fix it"), "{msg}");
        let calls = fs::read_to_string(&log).unwrap();
        assert!(calls.contains("-j clients"), "{calls}");
        assert!(
            calls.contains("hl.dsp.focus({ window = \"address:0xbbb\" })"),
            "{calls}"
        );
        // No window matches: clear error, no dispatch.
        let ghost = HudSession {
            window_address: "0xccc".into(),
            window_title: "nope".into(),
            title: "nope".into(),
            ..session.clone()
        };
        let err = focus_hud_session_with(&script, &ghost).unwrap_err();
        assert!(err.contains("not open"), "{err}");
        // Classic fallback when the Lua dispatch fails (older Hyprland).
        let log2 = root.join("calls2.log");
        let old = write_script("hyprctl-old", &log2, false);
        let msg = focus_hud_session_with(&old, &session).unwrap();
        assert!(msg.contains("Fix it"), "{msg}");
        let calls = fs::read_to_string(&log2).unwrap();
        assert!(calls.contains("hl.dsp.focus"), "{calls}");
        assert!(calls.contains("focuswindow address:0xbbb"), "{calls}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn add_existing_links_folder_without_moving() {
        let root = temp_root("add");
        let outside = temp_root("outside");
        let folder = outside.join("my-app");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("README.md"), "# my-app\n").unwrap();
        let mut reg = Registry::load_from(root.clone());
        let p = reg.add_existing(&folder.to_string_lossy()).unwrap();
        assert_eq!(p.name, "my-app");
        assert!(Path::new(&p.path).is_dir());
        assert!(Path::new(&p.path).join("README.md").is_file());
        assert!(folder.is_dir());
        // Adding the same folder again returns the same entry, no duplicate.
        let again = reg.add_existing(&folder.to_string_lossy()).unwrap();
        assert_eq!(again.path, p.path);
        assert_eq!(reg.projects.len(), 1);
        assert!(reg.map_file.is_file());
        // Missing folder is refused.
        assert!(reg.add_existing("/no/such/folder/here").is_err());
        assert!(reg.add_existing("  ").is_err());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn ensure_structure_starts_repo_for_existing_files() {
        let root = temp_root("gitinit");
        let dir = root.join("plain");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("README.md"), "# plain\n").unwrap();
        fs::write(dir.join("AGENTS.md"), "rules\n").unwrap();
        fs::write(dir.join("TODO.md"), "# TODO\n").unwrap();
        let added = ensure_structure(&dir, "plain").unwrap();
        assert!(added.contains(&".git".to_string()));
        assert!(dir.join(".git").is_dir());
        let info = git_info(&dir);
        assert!(info.is_repo);
        assert!(info.last_commit.contains("Initial commit"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn freebuff_state_reads_local_and_cloud_projects() {
        let root = temp_root("desk");
        fs::create_dir_all(&root).unwrap();
        let a = root.join("local-a");
        let b = root.join("local-b");
        let cloud = root.join("cloud-x");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::create_dir_all(&cloud).unwrap();
        let state = root.join("state.json");
        let json = format!(
            r#"{{
              "projects": {{
                "{}": {{"name": "Rails of UI", "location": "local", "accountId": "secret"}},
                "{}": {{"name": "", "location": "local"}},
                "{}": {{"name": "Cloud One", "location": "cloud"}}
              }},
              "authSessions": {{"token": "do-not-read"}}
            }}"#,
            a.to_string_lossy(),
            b.to_string_lossy(),
            cloud.to_string_lossy()
        );
        fs::write(&state, json).unwrap();
        let list = freebuff_projects(&state);
        assert_eq!(list.len(), 3);
        assert!(list.iter().any(|p| p.name == "Rails of UI"
            && p.path == a.to_string_lossy()
            && p.location == "local"));
        assert!(list
            .iter()
            .any(|p| p.name == "local-b" && p.location == "local"));
        assert!(list.iter().any(|p| p.name == "Cloud One"
            && p.path == cloud.to_string_lossy()
            && p.location == "cloud"));
        // Local folders come first, then cloud projects.
        assert_eq!(list[0].location, "local");
        assert_eq!(list[2].location, "cloud");
        // The backup copy is used when the main file is broken.
        fs::copy(&state, root.join("state.json.bak")).unwrap();
        fs::write(&state, "not json").unwrap();
        assert_eq!(freebuff_projects(&state).len(), 3);
        // Missing file and no backup gives an empty list, not a panic.
        fs::remove_file(root.join("state.json.bak")).unwrap();
        assert!(freebuff_projects(&root.join("missing.json")).is_empty());
        assert!(freebuff_projects(&state).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_plain_nested_and_empty_projects() {
        let root = temp_root("discover");
        fs::create_dir_all(root.join("plain-scripts")).unwrap();
        fs::write(root.join("plain-scripts").join("run.py"), "print(1)\n").unwrap();
        fs::create_dir_all(root.join("group").join("nested-app").join(".git")).unwrap();
        fs::write(
            root.join("group").join("nested-app").join("Cargo.toml"),
            "[package]\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("empty-folder")).unwrap();
        let reg = Registry::load_from(root.clone());
        let names: Vec<&str> = reg.projects.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"plain-scripts"));
        assert!(names.contains(&"nested-app"));
        assert!(names.contains(&"empty-folder"));
        assert!(!names.contains(&"group"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_folders_stay_in_map_and_backup_recovers() {
        let root = temp_root("recover");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("keeper").unwrap();
        let moved = temp_root("keeper-moved");
        fs::rename(&p.path, &moved).unwrap();
        let again = Registry::load_from(root.clone());
        assert_eq!(again.projects.len(), 1);
        assert!(again.projects[0].missing);
        // The backup copy exists and has the entry.
        let backup = backup_path(&again.map_file);
        assert!(backup.is_file());
        let text = fs::read_to_string(&backup).unwrap();
        assert!(text.contains("keeper"));
        // When the folder comes back, the entry is active again.
        fs::rename(&moved, &p.path).unwrap();
        let restored = Registry::load_from(root.clone());
        assert!(!restored.projects[0].missing);
        // A broken main map falls back to the backup.
        fs::write(&restored.map_file, "{ broken json").unwrap();
        let recovered = Registry::load_from(root.clone());
        assert!(recovered
            .projects
            .iter()
            .any(|q| q.name == "keeper" && q.path == p.path));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn first_commit_works_on_a_repo_with_no_commits() {
        let root = temp_root("first-commit");
        fs::create_dir_all(&root).unwrap();
        run_git(&root, &["init", "-q"]).unwrap();
        run_git(&root, &["config", "user.email", "test@example.com"]).unwrap();
        run_git(&root, &["config", "user.name", "Test"]).unwrap();
        fs::write(root.join("README.md"), "# hi\n").unwrap();
        fs::write(root.join("notes.txt"), "keep me\n").unwrap();
        // A plain folder is not a repo yet.
        let plain = temp_root("first-commit-plain");
        fs::create_dir_all(&plain).unwrap();
        assert!(make_first_commit(&plain).is_err());
        let _ = fs::remove_dir_all(&plain);
        assert_eq!(make_first_commit(&root).unwrap(), "Initial commit made.");
        let info = git_info(&root);
        assert!(info.is_repo);
        assert!(info.last_commit.contains("Initial commit"));
        // Only setup files are committed; other files stay untouched.
        let staged = run_git(&root, &["show", "--name-only", "--pretty=format:"]).unwrap();
        assert!(staged.contains("README.md"));
        assert!(!staged.contains("notes.txt"));
        assert_eq!(
            make_first_commit(&root).unwrap(),
            "This repo already has commits."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn remove_project_keeps_folder_and_archives_entry() {
        let root = temp_root("remove-map");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("gone").unwrap();
        reg.touch(&p.path);
        let moved = temp_root("gone-moved");
        fs::rename(&p.path, &moved).unwrap();
        let mut again = Registry::load_from(root.clone());
        assert_eq!(again.projects.len(), 1);
        assert!(again.projects[0].missing);
        assert!(again.remove_project(&p.path));
        assert!(!again.remove_project(&p.path));
        let mut reloaded = Registry::load_from(root.clone());
        assert!(reloaded.projects.is_empty());
        assert!(moved.is_dir());
        // The entry is archived, not lost. When the folder returns it comes
        // back automatically with its visits.
        assert_eq!(reloaded.archived.len(), 1);
        assert_eq!(reloaded.archived[0].name, "gone");
        fs::rename(&moved, &p.path).unwrap();
        reloaded = Registry::load_from(root.clone());
        assert_eq!(reloaded.projects.len(), 1);
        assert_eq!(reloaded.projects[0].name, "gone");
        assert_eq!(reloaded.projects[0].visits, 1);
        assert!(reloaded.archived.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_entries_merge_back_into_a_short_map() {
        let root = temp_root("merge-backup");
        let mut reg = Registry::load_from(root.clone());
        let a = reg.create_project("alpha").unwrap();
        let b = reg.create_project("beta").unwrap();
        // Simulate a main map that lost an entry while the backup still has it.
        let backup = backup_path(&reg.map_file);
        let good = fs::read_to_string(&backup).unwrap();
        let short = serde_json::json!({
            "version": 1,
            "root": root.to_string_lossy(),
            "projects": [{"name": "alpha", "path": a.path}]
        });
        fs::write(&reg.map_file, serde_json::to_string_pretty(&short).unwrap()).unwrap();
        fs::write(&backup, good).unwrap();
        let again = Registry::load_from(root.clone());
        assert!(again.projects.iter().any(|q| q.path == a.path));
        assert!(again.projects.iter().any(|q| q.path == b.path));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn freebuff_projects_are_found_in_a_visible_desktop_dir() {
        let dir = temp_root("work-desktop");
        let project = dir.join("my-app");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("README.md"), "# my-app\n").unwrap();
        let list = freebuff_projects(&dir.join("state.json"));
        assert!(list
            .iter()
            .any(|p| p.name == "my-app" && p.location == "local"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn freebuff_local_folder_scan_finds_unlisted_projects() {
        let root = temp_root("desk-scan");
        let lp = root.join("local-projects");
        let a = lp.join("uuid-a");
        fs::create_dir_all(&a).unwrap();
        let state = root.join("state.json");
        fs::write(&state, "{}").unwrap();
        let list = freebuff_projects(&state);
        assert!(list.iter().any(|p| p.path == a.to_string_lossy()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn fbx_dir_prefers_projmap_then_xdg_then_home() {
        assert_eq!(
            fbx_dir_from(Some("/p"), Some("/x"), "/home/me"),
            PathBuf::from("/p")
        );
        assert_eq!(
            fbx_dir_from(None, Some("/x"), "/home/me"),
            PathBuf::from("/x/fbx")
        );
        assert_eq!(
            fbx_dir_from(Some("  "), Some(""), "/home/me"),
            PathBuf::from("/home/me/.config/fbx")
        );
    }

    #[test]
    fn bufferx_registry_is_read_only_and_matches_by_id_or_path() {
        let root = temp_root("fbx");
        let lc = root.join("live-copy");
        fs::create_dir_all(&lc).unwrap();
        fs::write(
            lc.join("pid-1.json"),
            r#"{"project_id":"pid-1","project":"Demo","home_pc":"LEGIONPC","home_path":"C:\\work\\demo","copies":[{"pc":"LEGIONPC","path":"C:\\work\\demo","role":"home"}]}"#,
        )
        .unwrap();
        let registry = root.join("registry.json");
        let original = r#"{
          "version": 1,
          "projects": [
            {"name": "Demo", "path": "C:/work/demo", "id": "pid-1", "policy": "exclusive", "home_pc": "LEGIONPC"},
            {"name": "Other", "path": "/home/me/other", "id": "pid-2", "policy": "shared", "home_pc": "HUB"}
          ]
        }"#;
        fs::write(&registry, original).unwrap();
        let list = fbx_projects(&registry);
        assert_eq!(list.len(), 2);
        assert_eq!(
            fbx_line_for(&list, Some("PID-1"), "/unrelated").as_deref(),
            Some("Bufferx · home PC: LEGIONPC · policy: exclusive · live copy: LEGIONPC")
        );
        assert_eq!(
            fbx_line_for(&list, None, "/home/me/other").as_deref(),
            Some("Bufferx · home PC: HUB · policy: shared · live copy: HUB")
        );
        assert_eq!(fbx_line_for(&list, Some("missing"), "/unrelated"), None);
        // Reading never changes the registry file.
        assert_eq!(fs::read_to_string(&registry).unwrap(), original);
        // Broken or missing files give an empty list, not a panic.
        fs::write(&registry, "not json").unwrap();
        assert!(fbx_projects(&registry).is_empty());
        assert!(fbx_projects(&root.join("missing.json")).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn moved_project_is_matched_by_project_id_and_path_updates() {
        let root = temp_root("move-root");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("mover").unwrap();
        let dir = PathBuf::from(&p.path);
        fs::create_dir_all(dir.join(".freebuff")).unwrap();
        fs::write(dir.join(".freebuff").join("project-id"), "pid-move\n").unwrap();
        reg = Registry::load_from(root.clone());
        let saved = reg
            .projects
            .iter()
            .find(|q| q.name == "mover")
            .unwrap()
            .clone();
        assert_eq!(saved.project_id, "pid-move");
        reg.touch(&saved.path);
        let dest = temp_root("move-dest");
        fs::rename(&saved.path, &dest).unwrap();
        reg = Registry::load_from(root.clone());
        let missing = reg
            .projects
            .iter()
            .find(|q| q.name == "mover")
            .unwrap()
            .clone();
        assert!(missing.missing);
        assert_eq!(missing.project_id, "pid-move");
        assert_eq!(missing.visits, 1);
        let dest_str = dest.to_string_lossy().to_string();
        let candidates = vec![(dest_str.clone(), "pid-move".to_string())];
        assert_eq!(
            moved_path_for(&missing, &candidates),
            Some(dest_str.clone())
        );
        let updated = reg.update_project_path(&missing.path, &dest_str).unwrap();
        assert_eq!(updated.path, dest_str);
        assert_eq!(updated.visits, 1);
        assert!(!updated.missing);
        assert!(dest.join(".freebuff").join("project-id").is_file());
        let reloaded = Registry::load_from(root.clone());
        assert_eq!(reloaded.projects.len(), 1);
        assert_eq!(reloaded.projects[0].path, dest_str);
        assert!(!reloaded.projects[0].missing);
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn update_path_merges_into_existing_entry() {
        let root = temp_root("merge-root");
        let mut reg = Registry::load_from(root.clone());
        let p = reg.create_project("oldname").unwrap();
        let dir = PathBuf::from(&p.path);
        fs::create_dir_all(dir.join(".freebuff")).unwrap();
        fs::write(dir.join(".freebuff").join("project-id"), "pid-merge\n").unwrap();
        reg = Registry::load_from(root.clone());
        let old = reg
            .projects
            .iter()
            .find(|q| q.path == p.path)
            .unwrap()
            .clone();
        reg.touch(&old.path);
        reg.touch(&old.path);
        let moved = temp_root("merge-moved");
        fs::rename(&old.path, &moved).unwrap();
        let new_dir = root.join("newname");
        fs::create_dir_all(new_dir.join(".freebuff")).unwrap();
        fs::write(new_dir.join(".freebuff").join("project-id"), "pid-merge\n").unwrap();
        let mut reg2 = Registry::load_from(root.clone());
        let old_missing = reg2
            .projects
            .iter()
            .find(|q| q.name == "oldname")
            .unwrap()
            .clone();
        assert!(old_missing.missing);
        assert_eq!(old_missing.project_id, "pid-merge");
        let new_entry = reg2
            .projects
            .iter()
            .find(|q| q.name == "newname")
            .unwrap()
            .clone();
        assert!(!new_entry.missing);
        assert_eq!(new_entry.project_id, "pid-merge");
        let merged = reg2
            .update_project_path(&old_missing.path, &new_entry.path)
            .unwrap();
        assert_eq!(merged.path, new_entry.path);
        assert_eq!(merged.name, "newname");
        assert_eq!(merged.visits, 2);
        assert_eq!(reg2.projects.len(), 1);
        let reloaded = Registry::load_from(root.clone());
        assert_eq!(reloaded.projects.len(), 1);
        assert_eq!(reloaded.projects[0].visits, 2);
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&moved);
    }
}
