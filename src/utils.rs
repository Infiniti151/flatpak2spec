// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use colored::Colorize;
use indicatif::{ProgressBar, ProgressStyle};
use regex::Regex;
use roxmltree::Node;
use std::cell::RefCell;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use crate::manifest::FlatpakManifest;

/// Directories never descended into: Meson subprojects, build outputs and
/// vendored dependency trees. Hidden entries (names starting with `.`) are
/// skipped separately, for files as well as directories.
const SKIP_DIRS: &[&str] = &["subprojects", "build", "_build", "vendor"];

/// Recursively walks `dir` depth-first and collects every file for which
/// `matches_name` returns true.
///
/// - `skip_dirs`: exact (case-sensitive) names of directories to ignore. Any
///   entry whose name starts with `.` is also ignored.
/// - `matches_name`: receives the file name already lowercased, so callers
///   do case-insensitive matching without lowercasing it themselves.
/// - `out`: matches are appended in `read_dir` order, so callers that take
///   `.next()` (for example the metainfo and appdata fallbacks) get the same
///   file as before.
///
/// Unreadable directories are silently skipped.
fn walk_files(
    dir: &Path,
    skip_dirs: &[&str],
    matches_name: &dyn Fn(&str) -> bool,
    out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        if name.starts_with('.') || skip_dirs.contains(&name) {
            continue;
        }

        if path.is_dir() {
            walk_files(&path, skip_dirs, matches_name, out);
        } else if matches_name(&name.to_lowercase()) {
            out.push(path);
        }
    }
}

/// Loose match: file name contains any pattern (existing behavior).
pub fn find_matching_files(dir: &Path, patterns: &[&str]) -> Vec<PathBuf> {
    let pats: Vec<String> = patterns.iter().map(|p| p.to_lowercase()).collect();
    let mut out = Vec::new();
    walk_files(
        dir,
        SKIP_DIRS,
        &|n| pats.iter().any(|p| n.contains(p)),
        &mut out,
    );
    out
}

/// Exact file name, case-insensitive (e.g. "cargo.toml", "gemfile").
pub fn find_files_named(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
    let names: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let mut out = Vec::new();
    walk_files(dir, SKIP_DIRS, &|n| names.iter().any(|x| n == x), &mut out);
    out
}

/// File name ends with any suffix, case-insensitive (e.g. ".rb", ".gemspec").
pub fn find_files_with_suffix(dir: &Path, suffixes: &[&str]) -> Vec<PathBuf> {
    let sfx: Vec<String> = suffixes.iter().map(|s| s.to_lowercase()).collect();
    let mut out = Vec::new();
    walk_files(
        dir,
        SKIP_DIRS,
        &|n| sfx.iter().any(|s| n.ends_with(s)),
        &mut out,
    );
    out
}

/// Recursively searches a directory for files matching a specific extension or name snippet,
/// ignoring subprojects, build directories, and hidden files.
pub fn check_file_extension(dir: &Path, ext: &str) -> bool {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return false,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        // Skip hidden dotfiles/directories (.git, .build, etc.), subprojects, and vendor dirs
        if name.starts_with('.')
            || name == "subprojects"
            || name == "build"
            || name == "_build"
            || name == "vendor"
        {
            continue;
        }

        if path.is_dir() {
            if check_file_extension(&path, ext) {
                return true;
            }
        } else if name.ends_with(ext)
            || name.ends_with(&format!("{}.in", ext))
            || name.contains(ext)
        {
            return true;
        }
    }
    false
}

/// Checks if the workspace contains desktop files or templates (.desktop / .desktop.in).
pub fn has_desktop_file(dir: &Path) -> bool {
    check_file_extension(dir, ".desktop")
}

/// Finds and returns the primary MetaInfo XML file path within the workspace.
///
/// Automatically attempts to resolve `manifest.id` from the workspace to match
/// exact filenames like `{id}.metainfo.xml`.
pub fn find_metainfo_file(dir: &Path) -> Option<PathBuf> {
    // Attempt to parse manifest and extract ID internally
    let app_id = FlatpakManifest::load_from_workspace(dir)
        .ok()
        .and_then(|m| m.id);

    if let Some(id) = app_id {
        let metainfo_pattern = format!("{}.metainfo.xml", id);

        let matches = find_matching_files(dir, &[&metainfo_pattern]);
        if let Some(path) = matches.into_iter().next() {
            return Some(path);
        }
    }

    // Generic fallback if no ID was found or no exact match was matched
    find_matching_files(dir, &["metainfo.xml"])
        .into_iter()
        .next()
}

/// Finds and returns the primary AppData XML file path within the workspace.
/// Automatically attempts to resolve `manifest.id` from the workspace to match
/// exact filenames like `{id}.appdata.xml`.
pub fn find_appdata_file(dir: &Path) -> Option<PathBuf> {
    // Attempt to parse manifest and extract ID internally
    let app_id = FlatpakManifest::load_from_workspace(dir)
        .ok()
        .and_then(|m| m.id);

    if let Some(id) = app_id {
        let appdata_pattern = format!("{}.appdata.xml", id);

        let matches = find_matching_files(dir, &[&appdata_pattern]);
        if let Some(path) = matches.into_iter().next() {
            return Some(path);
        }
    }

    // Generic fallback if no ID was found or no exact match was matched
    find_matching_files(dir, &["appdata.xml"])
        .into_iter()
        .next()
}

/// Convenience check returning bool.
pub fn has_metainfo_file(dir: &Path) -> bool {
    find_metainfo_file(dir).is_some()
}

/// Convenience check returning bool.
pub fn has_appdata_file(dir: &Path) -> bool {
    find_appdata_file(dir).is_some()
}

/// Returns true if `workspace_path/src` exists and contains at least one `.py` file.
pub fn has_src_python_files(workspace_path: &Path) -> bool {
    let src_dir = workspace_path.join("src");
    src_dir.is_dir() && !find_files_with_suffix(&src_dir, &[".py"]).is_empty()
}

#[derive(Debug, Clone, Default)]
pub struct SystemdUnits {
    pub has_user: bool,
    pub has_system: bool,
    pub unit_names: Vec<String>,
}

/// Detects real systemd unit files in the workspace (ignoring D-Bus service files),
/// and extracts both their scope (User/System) and their clean filenames.
pub fn detect_systemd_units(workspace: &Path) -> SystemdUnits {
    let mut units = SystemdUnits::default();

    // Base patterns (find_matching_files uses `.contains()`, so this covers `.in` variants too)
    let unit_patterns = [".service", ".socket", ".timer", ".path", ".target"];
    let matching_paths = find_matching_files(workspace, &unit_patterns);

    for path in matching_paths {
        let path_str = path.to_string_lossy().to_lowercase();

        // 1. Ignore D-Bus service activation directories
        if path_str.contains("dbus-1") || path_str.contains("dbus-services") {
            continue;
        }

        if let Ok(content) = std::fs::read_to_string(&path) {
            // 2. Ignore D-Bus service activation files by content
            if content.contains("[D-BUS Service]") {
                continue;
            }

            // 3. Determine scope
            if path_str.contains("/user/") || path_str.contains("user-") {
                units.has_user = true;
            } else if path_str.contains("/system/")
                || content.contains("WantedBy=multi-user.target")
                || content.contains("User=root")
            {
                units.has_system = true;
            } else {
                units.has_user = true; // Default fallback
            }
        } else {
            // Fallback if file read fails but it matched the extension
            units.has_user = true;
        }

        // 4. Extract clean unit file name (e.g., "my-daemon.service")
        if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
            let clean_name = file_name.strip_suffix(".in").unwrap_or(file_name);
            if !units.unit_names.contains(&clean_name.to_string()) {
                units.unit_names.push(clean_name.to_string());
            }
        }
    }

    units.unit_names.sort();
    units
}

/// Formats an AppStream XML node containing `<p>`, `<ul>`, `<ol>`, and `<li>` elements
/// into clean, plain text suitable for RPM %description or release notes.
pub fn format_appstream_node(node: Node) -> String {
    let mut elements = Vec::new();

    for child in node
        .descendants()
        .filter(|n| n.is_element() && n.id() != node.id())
    {
        // Skip <li> elements that are inside a list (since ul/ol handles them)
        if child.tag_name().name() == "li"
            && child
                .ancestors()
                .any(|a| a.tag_name().name() == "ul" || a.tag_name().name() == "ol")
        {
            continue;
        }

        match child.tag_name().name() {
            "p" => {
                let text = collect_node_text(child);
                if !text.is_empty() {
                    elements.push((false, text));
                }
            }
            "ul" | "ol" => {
                let mut items = Vec::new();
                for li in child
                    .children()
                    .filter(|n| n.is_element() && n.tag_name().name() == "li")
                {
                    let text = collect_node_text(li);
                    if !text.is_empty() {
                        items.push(format!("- {}", text)); // Re-add bullet prefix for lists
                    }
                }
                if !items.is_empty() {
                    elements.push((true, items.join("\n")));
                }
            }
            _ => {}
        }
    }

    // Assemble with context-aware line spacing
    let mut result_parts = Vec::new();
    for (idx, (is_list, content)) in elements.iter().enumerate() {
        result_parts.push(content.as_str());

        if idx + 1 < elements.len() {
            let (next_is_list, _) = &elements[idx + 1];
            if !is_list && *next_is_list {
                result_parts.push("\n");
            } else {
                result_parts.push("\n\n");
            }
        }
    }

    result_parts.concat()
}

/// Recursively collects and normalizes all inner text within an XML node,
/// stripping inner XML/HTML tags (e.g. `<em>`, `<code>`, `<a>`).
pub fn collect_node_text(node: Node) -> String {
    let mut text_parts = Vec::new();
    for desc in node.descendants() {
        if desc.is_text()
            && let Some(txt) = desc.text()
        {
            text_parts.push(txt);
        }
    }
    let combined = text_parts.join("");
    // Replace contiguous whitespace/newlines with a single space
    combined.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Scans matching files in a directory for a regex pattern and returns the first capture group.
pub fn find_and_extract_regex(dir: &Path, patterns: &[&str], re: &Regex) -> Option<String> {
    let matching_files = find_matching_files(dir, patterns);

    for path in matching_files {
        if let Ok(content) = fs::read_to_string(&path)
            && let Some(caps) = re.captures(&content)
        {
            let val = caps[1].trim().to_string();
            if !val.is_empty() {
                return Some(val);
            }
        }
    }

    None
}

/// Returns a process-wide `ureq` 3.x HTTP agent configured with a 5-second global timeout.
///
/// Reuses the underlying client across calls via `OnceLock` so connection pools and
/// configuration are shared without rebuilding the agent per request.
pub fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// Sends an HTTP `GET` request to `url` with `flatpak2spec` identification and JSON accept
/// headers, returning the parsed JSON payload on success.
///
/// Returns `None` on network errors, non-2xx responses, timeouts, or invalid JSON.
pub fn http_get_json(url: &str) -> Option<serde_json::Value> {
    let mut resp = http_agent()
        .get(url)
        .header("User-Agent", "flatpak2spec")
        .header("Accept", "application/json")
        .call()
        .ok()?;
    resp.body_mut().read_json::<serde_json::Value>().ok()
}

/// Queries Flathub AppStream API to detect the latest released version,
/// cross-references with local or remote Git tags to find the tag prefix (e.g. "v"),
/// and falls back to Git tags if Flathub info is unavailable.
pub fn detect_version_and_prefix(workspace_path: &Path, app_id: &str) -> Option<(String, String)> {
    // Collect git tags if repository exists
    let git_tags: Vec<String> = if workspace_path.join(".git").exists() {
        // 1. Try to fetch tags locally first
        let mut tags = Command::new("git")
            .args(["tag", "-l", "--sort=-v:refname"])
            .current_dir(workspace_path)
            .output()
            .ok()
            .and_then(|output| {
                if output.status.success() {
                    let lines: Vec<String> = String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if lines.is_empty() { None } else { Some(lines) }
                } else {
                    None
                }
            })
            .unwrap_or_default();

        // 2. If local tags are empty (e.g., due to a shallow clone), query remote tags natively
        if tags.is_empty() {
            tags = Command::new("git")
                .args([
                    "ls-remote",
                    "--tags",
                    "--refs",
                    "--sort=-v:refname",
                    "origin",
                ])
                .current_dir(workspace_path)
                .output()
                .ok()
                .and_then(|output| {
                    if output.status.success() {
                        Some(
                            String::from_utf8_lossy(&output.stdout)
                                .lines()
                                .filter_map(|line| {
                                    line.split_whitespace()
                                        .last()?
                                        .strip_prefix("refs/tags/")
                                        .map(|s| s.to_string())
                                })
                                .collect(),
                        )
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
        }
        tags
    } else {
        Vec::new()
    };

    // 1. Query Flathub AppStream API via shared JSON helper
    let flathub_version =
        http_get_json(&format!("https://flathub.org/api/v2/appstream/{}", app_id)).and_then(
            |data| {
                data.get("releases")
                    .and_then(|r| r.as_array())
                    .and_then(|arr| arr.first())
                    .and_then(|first_release| first_release.get("version"))
                    .and_then(|v| v.as_str())
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            },
        );

    // 2. If Flathub provided a version, cross-reference with git tags to find prefix
    if let Some(version) = flathub_version {
        let prefix = git_tags
            .iter()
            .find_map(|tag| {
                if tag.ends_with(&version) {
                    Some(tag[..tag.len() - version.len()].to_string())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| {
                git_tags
                    .first()
                    .and_then(|latest_tag| {
                        let idx = latest_tag.find(|c: char| c.is_ascii_digit())?;
                        Some(latest_tag[..idx].to_string())
                    })
                    .unwrap_or_default()
            });

        return Some((version, prefix));
    }

    // 3. Fallback: Parse version and prefix strictly from latest git tag
    if let Some(latest_tag) = git_tags.first()
        && let Some(idx) = latest_tag.find(|c: char| c.is_ascii_digit())
    {
        let prefix = latest_tag[..idx].to_string();
        let version = latest_tag[idx..].to_string();
        if !version.is_empty() {
            return Some((version, prefix));
        }
    }

    None
}

/// Normalizes release note text (from AppStream XML or forge APIs) into clean,
/// RPM `%changelog`-safe lines without bullet prefixes or macro/header collisions.
pub fn normalize_changelog_lines(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("```"))
        .filter_map(|line| {
            let stripped = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .or_else(|| line.strip_prefix("• "))
                .unwrap_or(line)
                .trim();

            // Prevent accidental changelog header collisions after stripping bullets.
            let without_stars = stripped.trim_start_matches('*').trim_start();

            // Escape '%' so RPM does not expand macros inside %changelog.
            let escaped = without_stars.replace('%', "%%");

            let normalized = escaped.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized.is_empty() {
                None
            } else {
                Some(normalized)
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
pub enum Stream {
    Out,
    Err,
}

thread_local! {
    /// While `Some`, this thread's output is stored here instead of being printed.
    static CAPTURE: RefCell<Option<Vec<(Stream, String)>>> = const { RefCell::new(None) };
}

/// The spinner currently on screen, if any. Anything printed while it is active has to go through
/// `ProgressBar::suspend`; otherwise it lands on the spinner's line and leaves stale frames behind.
static ACTIVE_BAR: Mutex<Option<ProgressBar>> = Mutex::new(None);

fn active_bar() -> Option<ProgressBar> {
    ACTIVE_BAR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_active_bar(bar: Option<ProgressBar>) {
    *ACTIVE_BAR.lock().unwrap_or_else(|e| e.into_inner()) = bar;
}

/// An info line ending in "..." that is currently shown with a spinner, and the plain line it
/// turns into once the next output arrives.
struct Step {
    bar: ProgressBar,
    line: String,
}

static STEP: Mutex<Option<Step>> = Mutex::new(None);

/// Turns the running step spinner (if any) into a plain line. Called automatically before any
/// other output, so steps never overlap.
pub fn finish_step() {
    let step = STEP.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(step) = step {
        step.bar.finish_and_clear();
        println!("{}", step.line);
    }
}

fn is_capturing() -> bool {
    CAPTURE.with(|cell| cell.borrow().is_some())
}

/// Step spinners only run on an interactive terminal, in the main flow: not inside captured
/// parallel jobs, and not next to the multi-repository progress spinner.
fn step_spinners_allowed() -> bool {
    std::io::stdout().is_terminal() && !is_capturing() && active_bar().is_none()
}

fn spinner_style(message_placeholder: &str) -> ProgressStyle {
    ProgressStyle::with_template(&format!("{{spinner:.cyan}} {message_placeholder}"))
        .unwrap_or_else(|_| ProgressStyle::default_spinner())
        .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"])
}

/// Shows `text` with a spinner until the next output arrives.
fn start_step(text: &str) {
    finish_step();
    let line = text.bright_cyan().to_string();

    let bar = ProgressBar::new_spinner();
    // `wide_msg` truncates to the terminal width, so a long line can't wrap and leave frames behind
    bar.set_style(spinner_style("{wide_msg}"));
    bar.set_message(line.clone());
    bar.enable_steady_tick(Duration::from_millis(100));

    *STEP.lock().unwrap_or_else(|e| e.into_inner()) = Some(Step { bar, line });
}

fn print_raw(stream: Stream, line: &str) {
    match stream {
        Stream::Out => println!("{line}"),
        Stream::Err => eprintln!("{line}"),
    }
}

/// Prints one line to the given stream, or stores it if this thread is capturing.
/// If a spinner is on screen, the line is printed above it.
pub fn emit(stream: Stream, line: String) {
    let line = CAPTURE.with(|cell| match cell.borrow_mut().as_mut() {
        Some(buffer) => {
            buffer.push((stream, line));
            None
        }
        None => Some(line),
    });
    if let Some(line) = line {
        finish_step();
        match active_bar() {
            Some(bar) => bar.suspend(|| print_raw(stream, &line)),
            None => print_raw(stream, &line),
        }
    }
}

/// Starts capturing this thread's output.
pub fn start_capture() {
    CAPTURE.with(|cell| *cell.borrow_mut() = Some(Vec::new()));
}

/// Stops capturing and returns what this thread printed, in order.
pub fn take_capture() -> Vec<(Stream, String)> {
    CAPTURE.with(|cell| cell.borrow_mut().take().unwrap_or_default())
}

/// Prints previously captured output as one block (above the spinner, if one is on screen).
pub fn replay(lines: Vec<(Stream, String)>) {
    let print_all = || {
        for (stream, line) in &lines {
            print_raw(*stream, line);
        }
    };
    match active_bar() {
        Some(bar) => bar.suspend(print_all),
        None => print_all(),
    }
}

/// A spinner that is removed from the screen (and unregistered) when dropped, including on `?`
/// early returns. It is hidden when stdout is not a terminal.
pub struct Spinner {
    bar: ProgressBar,
}

impl Spinner {
    pub fn set_message(&self, message: String) {
        self.bar.set_message(message);
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        set_active_bar(None);
        self.bar.finish_and_clear();
    }
}

/// Starts a spinner. While it is on screen, everything printed through the helpers below
/// appears above it.
pub fn start_spinner(message: &str) -> Spinner {
    finish_step();
    let bar = if std::io::stdout().is_terminal() {
        let bar = ProgressBar::new_spinner();
        bar.set_style(spinner_style("{wide_msg}"));
        bar.set_message(message.to_string());
        bar.enable_steady_tick(Duration::from_millis(100));
        bar
    } else {
        ProgressBar::hidden()
    };
    set_active_bar(Some(bar.clone()));
    Spinner { bar }
}

/// `println!` that respects capturing.
macro_rules! out {
    ($($arg:tt)*) => { emit(Stream::Out, format!($($arg)*)) };
}

/// `eprintln!` that respects capturing.
macro_rules! err {
    ($($arg:tt)*) => { emit(Stream::Err, format!($($arg)*)) };
}

/// Prints an info line. On a terminal, a line ending in "..." is shown with a spinner until the
/// next output arrives, then stays as a plain line.
pub fn print_info(message: &str) {
    let text = message.trim_start_matches('\n');
    if text.ends_with("...") && step_spinners_allowed() {
        for _ in 0..message.len() - text.len() {
            out!("");
        }
        start_step(text);
        return;
    }
    out!("{}", message.bright_cyan());
}

pub fn print_verbose(message: &str) {
    out!("{}", message.bright_magenta());
}

pub fn print_success(message: &str) {
    out!("{}", message.bright_green());
}

pub fn print_warning(message: &str) {
    err!("⚠️  {}", message.bright_yellow());
}

pub fn print_error(message: &str) {
    err!("\n❌ {}", message.bright_red());
}
