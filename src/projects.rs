//! Local project registry ("the map"), project creation, git info and checks.
//! The map file lives inside the projects root (`<root>/.projmap.json`), so it
//! does not depend on any login, account or tool config.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAP_FILE_NAME: &str = ".projmap.json";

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
    /// GitHub (or other remote) web link, empty when there is no remote.
    pub github: String,
    /// Last commit subject from the git reflog, empty when unknown.
    pub last_commit: String,
    /// Number of local branches.
    pub branches: u64,
}

#[derive(Clone, Debug)]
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
        github: gh_link(&remote),
        last_commit,
        branches: count_branches(&git_dir),
    }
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
        fs::write(&readme, readme_stub(name)).map_err(|e| format!("Cannot write README.md: {e}"))?;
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

        // Keep entries whose folder is gone for now (unplugged drive, moved
        // folder). Mark them missing and restore them when the folder returns.
        for p in &mut projects {
            p.missing = !Path::new(&p.path).is_dir();
        }

        // Pick up every project folder on disk that is not in the map yet.
        let found = discover_projects(&root);
        for p in found {
            if !projects.iter().any(|q| q.path == p.path) {
                projects.push(p);
                changed = true;
            }
        }

        projects.sort_by_key(|a| (a.name.to_lowercase(), a.path.clone()));
        archived.sort_by_key(|a| (a.name.to_lowercase(), a.path.clone()));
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
        let path = fs::canonicalize(&abs)
            .map_err(|_| format!("No such folder: {}", abs.display()))?;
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
}

/// One project from Freebuff Desktop (read-only, never added to the map).
/// `location` is "local" (folder on this disk) or "cloud" (code on codebuff.com).
#[derive(Clone, Debug)]
pub struct FreebuffProject {
    pub name: String,
    pub path: String,
    pub location: String,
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

/// True when the local BuffDeck helper offers `open-folder <folder>`.
pub fn buffdeck_supports_open_folder() -> bool {
    buffdeck_helper()
        .map(|h| helper_supports_open_folder(&h))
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
/// Returns an empty list when the binary is missing or prints no JSON.
pub fn buffdeck_sessions(bin: &Path) -> Vec<BuffdeckSession> {
    match std::process::Command::new(bin).arg("--fleet-json").output() {
        Ok(o) if o.status.success() => parse_fleet_json(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// One quiet status line for a project folder, matched by session folder.
pub fn buffdeck_line_for(sessions: &[BuffdeckSession], folder: &str) -> Option<String> {
    let hit = sessions.iter().find(|s| !s.cwd.is_empty() && s.cwd == folder)?;
    let status = if hit.status.is_empty() {
        "idle"
    } else {
        hit.status.as_str()
    };
    Some(format!("BuffDeck · {} {}", hit.name, status))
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
        assert_eq!(gh_link("https://gitlab.com/me/demo"), "https://gitlab.com/me/demo");
        assert_eq!(gh_link(""), "");
    }

    #[test]
    fn origin_url_is_parsed() {
        let cfg = "[remote \"upstream\"]\nurl = https://example.com/up\n[remote \"origin\"]\nurl = git@github.com:me/demo.git\n";
        assert_eq!(parse_origin_url(cfg), "git@github.com:me/demo.git");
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
        assert_eq!(fs::read_to_string(dir.join("README.md")).unwrap(), "custom readme\n");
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
        let yes = root.join("yes.sh");
        fs::write(
            &yes,
            "#!/bin/sh\necho '  buffdeck-msg open-folder <folder>   open a folder'\n",
        )
        .unwrap();
        let no = root.join("no.sh");
        fs::write(&no, "#!/bin/sh\necho '  buffdeck-msg list   list targets'\n").unwrap();
        for f in [&yes, &no] {
            let mut perms = fs::metadata(f).unwrap().permissions();
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o755);
            fs::set_permissions(f, perms).unwrap();
        }
        assert!(helper_supports_open_folder(&yes));
        assert!(!helper_supports_open_folder(&no));
        assert!(!helper_supports_open_folder(&root.join("missing.sh")));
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
        assert!(list.iter().any(|p| p.name == "local-b" && p.location == "local"));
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
}
