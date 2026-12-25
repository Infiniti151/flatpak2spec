// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct MacroMap {
    /// Maps macro name (including leading `%`, e.g. "%_appsdir") -> replacement string
    entries: HashMap<String, String>,
}

impl MacroMap {
    pub fn from_source(source: &str) -> Result<Self> {
        if source.starts_with("https://") || source.starts_with("http://") {
            let resolved_url = Self::normalize_raw_url(source);
            let content = Self::fetch_url(&resolved_url)?;
            Self::parse(&content)
        } else {
            Self::from_file(Path::new(source))
        }
    }

    pub fn from_file(path: &Path) -> Result<Self> {
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read macro file: {}", path.display()))?;
        Self::parse(&content)
    }

    fn fetch_url(url: &str) -> Result<String> {
        let body = ureq::get(url)
            .call()
            .with_context(|| format!("Failed to fetch macro file from URL: {url}"))?
            .into_body()
            .read_to_string()
            .with_context(|| format!("Failed to read response body from URL: {url}"))?;

        Ok(body)
    }

    fn normalize_raw_url(url: &str) -> String {
        let clean = url.split('?').next().unwrap_or(url);

        // GitHub: https://github.com/{owner}/{repo}/blob/{ref}/{path}
        if let Some(rest) = clean
            .strip_prefix("https://github.com/")
            .or_else(|| clean.strip_prefix("http://github.com/"))
        {
            let parts: Vec<&str> = rest.splitn(5, '/').collect();
            if parts.len() == 5 && parts[2] == "blob" {
                let (owner, repo, _blob, git_ref, file_path) =
                    (parts[0], parts[1], parts[2], parts[3], parts[4]);
                return format!(
                    "https://raw.githubusercontent.com/{owner}/{repo}/{git_ref}/{file_path}"
                );
            }
        }

        // GitLab & Forgejo (including self-hosted): .../{path_to_repo}/-/blob/{ref}/{file_path}
        if let Some((before, after)) = clean.split_once("/-/blob/") {
            return format!("{before}/-/raw/{after}");
        }

        // Forgejo / Codeberg / Gitea style: .../{owner}/{repo}/src/{kind}/{ref}/{file_path}
        if let Some((before, after)) = clean.split_once("/src/") {
            let parts: Vec<&str> = after.splitn(3, '/').collect();
            if parts.len() == 3 {
                let (kind, git_ref, file_path) = (parts[0], parts[1], parts[2]);
                return format!("{before}/raw/{kind}/{git_ref}/{file_path}");
            }
        }

        url.to_string()
    }

    pub fn parse(content: &str) -> Result<Self> {
        let mut entries = HashMap::new();

        for (idx, raw_line) in content.lines().enumerate() {
            let line_num = idx + 1;
            let line = raw_line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if !line.starts_with('%') {
                bail!("Line {line_num}: expected macro definition starting with '%', got: {line}");
            }

            let Some((name, value)) = split_macro_line(line) else {
                bail!("Line {line_num}: missing value for macro definition: {line}");
            };

            entries.insert(name.to_string(), value.trim().to_string());
        }

        Ok(Self { entries })
    }

    /// Replaces occurrences of defined path values with their braced macro form (e.g. `%{_appsdir}`),
    /// sorting by value length descending so longer paths match before shorter prefixes.
    pub fn apply(&self, spec_content: &str) -> String {
        if self.entries.is_empty() {
            return spec_content.to_string();
        }

        // Sort by replacement value length descending (longest path first),
        // falling back to macro name length and alphabetical order for stability.
        let mut entries: Vec<(&String, &String)> = self.entries.iter().collect();
        entries.sort_by(|(k_a, v_a), (k_b, v_b)| {
            v_b.len()
                .cmp(&v_a.len())
                .then_with(|| k_b.len().cmp(&k_a.len()))
                .then_with(|| k_a.cmp(k_b))
        });

        let mut output = spec_content.to_string();

        for (macro_name, value) in entries {
            // Ensure macro_name like "%_appsdir" becomes "%{_appsdir}"
            let inner = macro_name
                .trim_start_matches('%')
                .trim_start_matches('{')
                .trim_end_matches('}');
            let braced = format!("%{{{inner}}}");

            output = output.replace(value.as_str(), &braced);
        }

        output
    }
}

fn split_macro_line(line: &str) -> Option<(&str, &str)> {
    let split_idx = line.find(char::is_whitespace)?;
    let name = &line[..split_idx];
    let rest = line[split_idx..].trim_start();
    if name.is_empty() || rest.is_empty() {
        return None;
    }
    Some((name, rest))
}
