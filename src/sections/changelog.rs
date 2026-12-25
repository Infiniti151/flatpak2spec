// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::repository::RepoResolver;
use crate::utils;
use chrono::Utc;
use roxmltree::Document;

/// Context containing all information needed to generate the RPM %changelog section.
#[derive(Debug, Clone)]
pub struct ChangelogContext {
    pub packager_name: String,
    pub packager_email: String,
    pub version: String,
    pub release: String,
    pub tag: Option<String>,
}

impl ChangelogContext {
    pub fn new(
        packager_name: &str,
        packager_email: &str,
        version: &str,
        release: &str,
        tag: Option<&str>,
    ) -> Self {
        Self {
            packager_name: packager_name.to_string(),
            packager_email: packager_email.to_string(),
            version: version.to_string(),
            release: release.to_string(),
            tag: tag
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string),
        }
    }

    /// Generates a single RPM `%changelog` entry.
    ///
    /// Resolves release notes in the following order:
    /// 1. AppStream XML (`metainfo_xml_content`, from a `.metainfo.xml` or `.appdata.xml` file)
    ///    matching `<release version="<version>">`, truncated to a maximum of 10 lines.
    /// 2. Upstream forge release notes fetched via `repo_url` (GitHub, GitLab, Codeberg/Forgejo/Gitea),
    ///    also truncated to 10 lines.
    /// 3. Fallback line: `- Update to <tag>` when a tag is set, otherwise `- Update to version <version>`.
    pub fn generate(&self, metainfo_xml_content: Option<&str>, repo_url: &str) -> String {
        let mut output = String::from("%changelog\n");

        let date_str = Utc::now().format("%a %b %d %Y").to_string();
        output.push_str(&format!(
            "* {} {} <{}> - {}-{}\n",
            date_str, self.packager_name, self.packager_email, self.version, self.release
        ));

        // 1. Try AppStream XML first, 2. Fall back to Forge API release notes
        let notes = metainfo_xml_content
            .and_then(|xml| extract_release_notes_from_xml(xml, &self.version))
            .filter(|n| !n.is_empty())
            .or_else(|| {
                if repo_url.is_empty() {
                    None
                } else {
                    RepoResolver::fetch_release_notes(repo_url, self.tag.as_deref(), &self.version)
                }
            });

        if let Some(notes) = notes {
            const MAX_LINES: usize = 10;
            let is_truncated = notes.len() > MAX_LINES;

            for line in notes.iter().take(MAX_LINES) {
                output.push_str(&format!("- {}\n", line));
            }

            if is_truncated {
                output.push_str("- ... see upstream for full release notes\n");
            }
        } else if let Some(tag) = self.tag.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            let safe_tag = tag.replace('%', "%%");
            output.push_str(&format!("- Update to {safe_tag}\n"));
        } else {
            let safe_version = self.version.replace('%', "%%");
            output.push_str(&format!("- Update to version {safe_version}\n"));
        }

        output
    }
}

/// Parses AppStream metainfo XML and extracts list items or text from `<release version="...">`
fn extract_release_notes_from_xml(xml_content: &str, target_version: &str) -> Option<Vec<String>> {
    let doc = Document::parse(xml_content).ok()?;

    let release_node = doc.descendants().find(|n| {
        n.is_element()
            && n.tag_name().name() == "release"
            && n.attribute("version") == Some(target_version)
    })?;

    let formatted_notes = utils::format_appstream_node(release_node);
    let notes = utils::normalize_changelog_lines(&formatted_notes);
    if notes.is_empty() { None } else { Some(notes) }
}
