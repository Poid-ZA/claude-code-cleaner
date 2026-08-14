use std::fmt;
use std::path::Path;

/// Protected paths that should never be cleaned
pub const PROTECTED: &[&str] = &[
    "settings.json",
    "settings.local.json",
    "CLAUDE.md",
    "skills",
    "commands",
    "agents",
    "ide",
    "credentials.json",
    "statsig",
    ".credentials.json",
    // Local additions (this host): durable user data that lives nested under
    // otherwise-cleanable category dirs, so it needs the all-components check
    // in `is_protected` below to actually be honoured.
    "memory",
    "hooks",
    "plugins",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Projects,
    DebugLogs,
    FileHistory,
    Telemetry,
    ShellSnapshots,
    Plugins,
    Transcripts,
    Todos,
    Plans,
    UsageData,
    Tasks,
    PasteCache,
    ConfigBackups,
    History,
}

impl Category {
    pub const ALL: &'static [Category] = &[
        Category::Projects,
        Category::DebugLogs,
        Category::FileHistory,
        Category::Telemetry,
        Category::ShellSnapshots,
        Category::Plugins,
        Category::Transcripts,
        Category::Todos,
        Category::Plans,
        Category::UsageData,
        Category::Tasks,
        Category::PasteCache,
        Category::ConfigBackups,
        Category::History,
    ];

    /// Default recommended categories for cleaning.
    ///
    /// Upstream defaults to `ALL`. Two are deliberately off here:
    /// - `Plugins` — these are installed tooling, not cache. Deletion is
    ///   per-file and age-based, so it shreds plugin git checkouts file by file
    ///   (including inside `.git`) rather than uninstalling them cleanly.
    /// - `ConfigBackups` — removes `~/.claude.json.backup*` in the same run
    ///   that rewrites `~/.claude.json`, i.e. deletes the recovery artifact and
    ///   mutates the original together.
    pub const DEFAULT_SELECTED: &'static [Category] = &[
        Category::Projects,
        Category::DebugLogs,
        Category::FileHistory,
        Category::Telemetry,
        Category::ShellSnapshots,
        Category::Transcripts,
        Category::Todos,
        Category::Plans,
        Category::UsageData,
        Category::Tasks,
        Category::PasteCache,
        Category::History,
    ];

    /// The directory/file name under ~/.claude/
    pub fn dir_name(&self) -> &'static str {
        match self {
            Category::Projects => "projects",
            Category::DebugLogs => "debug",
            Category::FileHistory => "file-history",
            Category::Telemetry => "telemetry",
            Category::ShellSnapshots => "shell-snapshots",
            Category::Plugins => "plugins",
            Category::Transcripts => "transcripts",
            Category::Todos => "todos",
            Category::Plans => "plans",
            Category::UsageData => "usage-data",
            Category::Tasks => "tasks",
            Category::PasteCache => "paste-cache",
            Category::ConfigBackups => ".claude.json.backup",
            Category::History => "history.jsonl",
        }
    }

    /// Whether this category is a special file (not a directory)
    pub fn is_file(&self) -> bool {
        matches!(self, Category::History)
    }

    /// Whether this category uses prefix matching (backup files)
    pub fn is_prefix_match(&self) -> bool {
        matches!(self, Category::ConfigBackups)
    }

    /// Whether this category lives in the parent (home) directory rather than ~/.claude/
    pub fn is_home_dir(&self) -> bool {
        matches!(self, Category::ConfigBackups)
    }

    /// Whether this is a trim-only category (don't delete, just truncate)
    pub fn is_trim_only(&self) -> bool {
        matches!(self, Category::History)
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Category::Projects => write!(f, "Projects"),
            Category::DebugLogs => write!(f, "Debug Logs"),
            Category::FileHistory => write!(f, "File History"),
            Category::Telemetry => write!(f, "Telemetry"),
            Category::ShellSnapshots => write!(f, "Shell Snapshots"),
            Category::Plugins => write!(f, "Plugins"),
            Category::Transcripts => write!(f, "Transcripts"),
            Category::Todos => write!(f, "Todos"),
            Category::Plans => write!(f, "Plans"),
            Category::UsageData => write!(f, "Usage Data"),
            Category::Tasks => write!(f, "Tasks"),
            Category::PasteCache => write!(f, "Paste Cache"),
            Category::ConfigBackups => write!(f, "Config Backups"),
            Category::History => write!(f, "History"),
        }
    }
}

/// Runtime info about a category after scanning
#[derive(Debug, Clone)]
pub struct CategoryInfo {
    pub category: Category,
    pub size: u64,
    pub file_count: usize,
    pub oldest_modified: Option<chrono::DateTime<chrono::Local>>,
    pub selected: bool,
    /// Per-file (modification_time, size) for expiry-based filtering.
    /// Only populated for directory-type categories.
    pub file_ages: Vec<(chrono::DateTime<chrono::Local>, u64)>,
}

impl CategoryInfo {
    pub fn new(category: Category) -> Self {
        Self {
            category,
            size: 0,
            file_count: 0,
            oldest_modified: None,
            selected: Category::DEFAULT_SELECTED.contains(&category),
            file_ages: Vec::new(),
        }
    }

    /// Size of files older than `expiry_days` (what would actually be cleaned).
    /// Projects category is cleaned by orphan status, not age — returns full size.
    /// Non-directory categories (prefix, file, trim) also return full size.
    pub fn expired_size(&self, expiry_days: u32) -> u64 {
        if self.file_ages.is_empty() || self.category == Category::Projects {
            return self.size;
        }
        let now = chrono::Local::now();
        let threshold = chrono::Duration::days(expiry_days as i64);
        self.file_ages
            .iter()
            .filter(|(dt, _)| now - *dt >= threshold)
            .map(|(_, sz)| sz)
            .sum()
    }

    /// Count of files older than `expiry_days`.
    /// Projects category returns full count (not time-based).
    pub fn expired_count(&self, expiry_days: u32) -> usize {
        if self.file_ages.is_empty() || self.category == Category::Projects {
            return self.file_count;
        }
        let now = chrono::Local::now();
        let threshold = chrono::Duration::days(expiry_days as i64);
        self.file_ages
            .iter()
            .filter(|(dt, _)| now - *dt >= threshold)
            .count()
    }

    pub fn size_percentage(&self, total: u64) -> f64 {
        if total == 0 {
            0.0
        } else {
            self.size as f64 / total as f64 * 100.0
        }
    }
}

/// Check if a path is protected.
///
/// Checks EVERY component of the path relative to `claude_dir`, not just the
/// first. The upstream version only inspected the first component, which left
/// nested user data unprotected — e.g. `projects/<slug>/memory/*.md` has the
/// first component `projects`, so a protected name deeper in the path was
/// ignored and the files were eligible for deletion. For a tool that calls
/// `remove_file`, matching too broadly is the safe direction to err in.
pub fn is_protected(path: &Path, claude_dir: &Path) -> bool {
    if let Ok(rel) = path.strip_prefix(claude_dir) {
        return rel.components().any(|c| {
            let name = c.as_os_str().to_string_lossy();
            PROTECTED.iter().any(|p| *p == name.as_ref())
        });
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn claude() -> PathBuf {
        PathBuf::from("/home/owner/.claude")
    }

    #[test]
    fn nested_memory_archive_is_protected() {
        // Regression: upstream only checked the first path component, so this
        // file (first component "projects") was eligible for deletion.
        let p = claude().join("projects/-opt/memory/MEMORY.pre-ecomem-migration.md");
        assert!(is_protected(&p, &claude()));
    }

    #[test]
    fn top_level_protected_still_works() {
        assert!(is_protected(&claude().join("settings.json"), &claude()));
        assert!(is_protected(&claude().join("skills/foo/SKILL.md"), &claude()));
    }

    #[test]
    fn plugins_tree_is_protected() {
        let p = claude().join("plugins/marketplaces/ruview/.git/config");
        assert!(is_protected(&p, &claude()));
    }

    #[test]
    fn ordinary_session_data_is_not_protected() {
        let p = claude().join("projects/-opt/1a2b3c.jsonl");
        assert!(!is_protected(&p, &claude()));
        assert!(!is_protected(&claude().join("telemetry/x.log"), &claude()));
    }

    #[test]
    fn plugins_and_backups_not_selected_by_default() {
        assert!(!Category::DEFAULT_SELECTED.contains(&Category::Plugins));
        assert!(!Category::DEFAULT_SELECTED.contains(&Category::ConfigBackups));
    }
}
