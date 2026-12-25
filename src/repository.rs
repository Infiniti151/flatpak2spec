// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::manifest::FlatpakManifest;
use crate::utils;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// One `[submodule "..."]` entry from `.gitmodules`.
#[derive(Debug, Clone, Default)]
pub struct GitSubmodule {
    pub name: String,
    pub path: String,
    pub url: String,
}

impl GitSubmodule {
    /// blueprint-compiler is packaged in Fedora (`BuildRequires: blueprint-compiler`), so its
    /// submodule never needs to be fetched for the build.
    pub fn is_blueprint_compiler(&self) -> bool {
        [&self.name, &self.path, &self.url]
            .iter()
            .any(|field| field.to_lowercase().contains("blueprint-compiler"))
    }
}

pub struct RepoResolver;

impl RepoResolver {
    /// Resolves input into a local directory containing the project source.
    /// If input is a URL, it checks if a dedicated workspace for the app already exists.
    /// If it exists and is a valid git repository, it uses `requested_tag` (when provided)
    /// or pre-calculates the target release tag from the cached manifest:
    /// if the workspace is already checked out to that exact tag, it skips network fetches
    /// and checkout operations entirely; otherwise, it fetches updates and checks out the target tag.
    /// If no workspace exists, it performs a shallow clone into `flatpak2spec_workspace/<app-name>`.
    pub fn prepare_workspace(input: &str, requested_tag: Option<&str>) -> Result<PathBuf> {
        let workspace_dir = if input.starts_with("http://")
            || input.starts_with("https://")
            || input.starts_with("git@")
        {
            let repo_name = Self::extract_repo_name(Path::new(input), input);

            let dir = std::env::temp_dir()
                .join("flatpak2spec_workspace")
                .join(&repo_name);

            if dir.exists() && dir.join(".git").exists() {
                utils::print_info(&format!("🔎 Found existing workspace at {}", dir.display()));

                let mut needs_fetch = true;

                // 1. Use the explicitly requested tag, or pre-calculate from the cached manifest
                let target_tag = requested_tag.map(str::to_string).or_else(|| {
                    let manifest = FlatpakManifest::load_from_workspace(&dir).ok()?;
                    let app_id = manifest.resolve_app_id(&dir).unwrap_or_default();
                    let (version, prefix) = utils::detect_version_and_prefix(&dir, &app_id)?;
                    Some(format!("{}{}", prefix, version))
                });

                if let Some(tag_name) = target_tag {
                    // 2. Check if the target tag is already present in the local repository
                    if run_git(&dir, &["rev-parse", "--verify", "--quiet", &tag_name]) {
                        needs_fetch = false;

                        // 3. Check if this exact tag is currently checked out
                        if Self::current_tag(&dir).as_deref() == Some(tag_name.as_str()) {
                            utils::print_info(&format!(
                                "✅ Workspace is already up to date at tag '{}'. Skipping fetch.",
                                tag_name
                            ));
                        } else {
                            utils::print_info(&format!(
                                "📦 Target tag '{}' exists locally. Skipping fetch.",
                                tag_name
                            ));
                        }
                    }
                }

                // 4. Fetch only if we don't have the tag we need
                if needs_fetch {
                    utils::print_info("🌐 Fetching remote updates...");
                    if !run_git(&dir, &["fetch", "--all", "--tags", "--prune"]) {
                        utils::print_warning(
                            "Could not fetch remote updates; continuing with the cached workspace",
                        );
                    }
                }
            } else {
                if let Some(parent) = dir.parent() {
                    std::fs::create_dir_all(parent)?;
                }

                utils::print_info(&format!("📥 Cloning {} -> {}...", input, dir.display()));

                // Silence git clone terminal progress output with .output()
                let dir_arg = dir.to_string_lossy().to_string();
                let output = git_command(None)
                    .args([
                        "clone",
                        "--depth=1",
                        "--recurse-submodules",
                        "--shallow-submodules",
                        input,
                        &dir_arg,
                    ])
                    .output()
                    .context("Failed to run git clone. Is git installed?")?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let stderr = stderr.trim();
                    if stderr.is_empty() {
                        anyhow::bail!("Failed to clone Git repository: {}", input);
                    } else {
                        anyhow::bail!("Failed to clone Git repository ({}): {}", input, stderr);
                    }
                }
            }

            dir
        } else {
            let path = PathBuf::from(input);
            if !path.exists() {
                anyhow::bail!("Local path does not exist: {}", input);
            }
            path
        };

        // 5. Checkout the target release tag if we aren't already on it
        if workspace_dir.join(".git").exists() {
            let target_tag = requested_tag.map(str::to_string).or_else(|| {
                let manifest = FlatpakManifest::load_from_workspace(&workspace_dir).ok()?;
                let app_id = manifest.resolve_app_id(&workspace_dir).unwrap_or_default();
                let (version, prefix) = utils::detect_version_and_prefix(&workspace_dir, &app_id)?;
                Some(format!("{}{}", prefix, version))
            });

            if let Some(tag_name) = target_tag
                && Self::current_tag(&workspace_dir).as_deref() != Some(tag_name.as_str())
            {
                utils::print_info(&format!("🏷️  Checking out tag {}...", tag_name));

                // Explicitly fetch tag refspec into local tags if shallow clone missed it.
                let tag_refspec = format!("refs/tags/{}:refs/tags/{}", tag_name, tag_name);
                run_git(
                    &workspace_dir,
                    &["fetch", "origin", &tag_refspec, "--depth=1"],
                );

                if run_git(&workspace_dir, &["checkout", &tag_name]) {
                    // Always update submodules after a checkout changes the working tree
                    if !run_git(
                        &workspace_dir,
                        &["submodule", "update", "--init", "--recursive"],
                    ) {
                        utils::print_warning(
                            "Could not update git submodules; they may be missing or out of date",
                        );
                    }
                } else if requested_tag.is_some() {
                    anyhow::bail!("Could not check out requested tag '{}'", tag_name);
                } else {
                    utils::print_warning(&format!(
                        "Could not check out tag '{}'; the spec will be generated from the current revision",
                        tag_name
                    ));
                }
            }
        }

        Ok(workspace_dir)
    }

    /// Extracts the repository name from a Git URL or local workspace directory path.
    /// Preserves exact upstream casing and formatting (e.g., "NetPeek", "mission-center").
    pub fn extract_repo_name(workspace_path: &Path, repo_url: &str) -> String {
        let clean_url = repo_url.trim_end_matches('/').trim_end_matches(".git");

        if let Some(repo_name) = clean_url.split('/').next_back()
            && !repo_name.is_empty()
            && !repo_name.starts_with('.')
        {
            return repo_name.to_string();
        }

        // Fallback to workspace directory name
        workspace_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("app")
            .to_string()
    }

    /// Resolves the canonical HTTPS web URL from a workspace path (checking git remotes if local).
    pub fn resolve_web_url(workspace_path: &Path) -> String {
        let mut url = String::new();

        // 1. Try reading git remote origin inside workspace_path
        if workspace_path.join(".git").exists()
            && let Ok(output) = git_command(Some(workspace_path))
                .args(["remote", "get-url", "origin"])
                .output()
            && output.status.success()
        {
            let remote = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !remote.is_empty() {
                url = remote;
            }
        }

        // 2. Convert SSH remotes (git@github.com:user/repo.git) -> (https://github.com/user/repo)
        if url.starts_with("git@") {
            url = url.replace(':', "/").replace("git@", "https://");
        }

        url.trim_end_matches(".git")
            .trim_end_matches('/')
            .to_string()
    }

    /// Submodules declared in the workspace's `.gitmodules` (empty if there is none).
    pub fn git_submodules(workspace_path: &Path) -> Vec<GitSubmodule> {
        let Ok(content) = std::fs::read_to_string(workspace_path.join(".gitmodules")) else {
            return Vec::new();
        };

        let mut submodules: Vec<GitSubmodule> = Vec::new();
        for line in content.lines() {
            let line = line.trim();
            if line.starts_with('#') || line.starts_with(';') {
                continue;
            }

            if line.starts_with("[submodule") {
                let name = match (line.find('"'), line.rfind('"')) {
                    (Some(start), Some(end)) if end > start => line[start + 1..end].to_string(),
                    _ => String::new(),
                };
                submodules.push(GitSubmodule {
                    name,
                    ..GitSubmodule::default()
                });
            } else if let Some((key, value)) = line.split_once('=')
                && let Some(current) = submodules.last_mut()
            {
                match key.trim() {
                    "path" => current.path = value.trim().to_string(),
                    "url" => current.url = value.trim().to_string(),
                    _ => {}
                }
            }
        }
        submodules
    }

    /// The tag currently checked out in the workspace, if HEAD is exactly on one.
    pub fn current_tag(workspace_path: &Path) -> Option<String> {
        if !workspace_path.join(".git").exists() {
            return None;
        }
        git_command(Some(workspace_path))
            .args(["describe", "--tags", "--exact-match"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .filter(|tag| !tag.is_empty())
    }

    /// Strips a leading tag prefix ("v", "release-", "GNOME_", "app-v", ...), keeping the version.
    pub fn strip_tag_prefix(tag: &str) -> &str {
        let tag = tag.trim();
        let mut prev: Option<char> = None;
        for (i, c) in tag.char_indices() {
            if c.is_ascii_digit()
                && prev.is_none_or(|p| matches!(p, '-' | '_' | '/' | '@' | ' ' | 'v' | 'V'))
            {
                return &tag[i..];
            }
            prev = Some(c);
        }
        tag
    }

    /// Fetches release notes from GitHub, GitLab, or Codeberg/Gitea/Forgejo for the given tag/version.
    /// Returns `None` on network errors, non-200 responses, rate limits, or unsupported hosts.
    pub fn fetch_release_notes(
        repo_url: &str,
        tag: Option<&str>,
        version: &str,
    ) -> Option<Vec<String>> {
        let base = repo_url.trim_end_matches('/').trim_end_matches(".git");
        let (host, path) = base
            .strip_prefix("https://")
            .or_else(|| base.strip_prefix("http://"))?
            .split_once('/')?;

        // Build candidate tags to try: explicit tag first, then v<version>, then <version>
        let mut tags = Vec::new();
        if let Some(t) = tag.map(str::trim).filter(|t| !t.is_empty()) {
            tags.push(t.to_string());
        }
        for candidate in [format!("v{version}"), version.to_string()] {
            if !tags.contains(&candidate) {
                tags.push(candidate);
            }
        }

        for t in tags {
            let (api_url, field) = if host.eq_ignore_ascii_case("github.com") {
                (
                    format!("https://api.github.com/repos/{path}/releases/tags/{t}"),
                    "body",
                )
            } else if host.contains("gitlab") {
                let encoded = path.replace('/', "%2F");
                (
                    format!("https://{host}/api/v4/projects/{encoded}/releases/{t}"),
                    "description",
                )
            } else {
                // Codeberg / Forgejo / Gitea
                (
                    format!("https://{host}/api/v1/repos/{path}/releases/tags/{t}"),
                    "body",
                )
            };

            let Some(json) = utils::http_get_json(&api_url) else {
                continue;
            };

            if let Some(body) = json.get(field).and_then(|v| v.as_str()) {
                let lines = utils::normalize_changelog_lines(body);
                if !lines.is_empty() {
                    return Some(lines);
                }
            }
        }

        None
    }
}

/// Builds a `git` command that avoids interactive credential prompts,
/// uses configured credential helpers, and always prints in English.
fn git_command(dir: Option<&Path>) -> Command {
    let mut cmd = Command::new("git");

    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "/bin/true")
        .env("SSH_ASKPASS", "/bin/true")
        .env("LC_ALL", "C")
        .args(["-c", "http.connectTimeout=10000"]);

    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        cmd.env("GIT_SSH_COMMAND", "ssh -o ConnectTimeout=10");
    }

    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }

    cmd
}

/// Runs `git <args>` inside `dir`, returning whether it succeeded.
fn run_git(dir: &Path, args: &[&str]) -> bool {
    git_command(Some(dir))
        .args(args)
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}
