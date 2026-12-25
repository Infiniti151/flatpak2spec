// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::manifest::FlatpakManifest;
use crate::meson::MesonProject;
use crate::repository::RepoResolver;
use crate::utils;
use regex::Regex;
use std::path::Path;

pub struct HeaderSection;

impl HeaderSection {
    pub fn generate(
        manifest: &FlatpakManifest,
        meson: &MesonProject,
        workspace_path: &Path,
        canonical_url: &str,
        bug_url: Option<&str>,
        requested_tag: Option<&str>,
    ) -> (String, String) {
        let app_id = manifest
            .resolve_app_id(workspace_path)
            .unwrap_or_else(|| "app".to_string());

        let name = meson.name.clone().unwrap_or_else(|| {
            app_id
                .split('.')
                .next_back()
                .unwrap_or("app")
                .to_lowercase()
        });

        let (version, tag_prefix) = match requested_tag.map(str::trim).filter(|t| !t.is_empty()) {
            Some(raw_tag) => {
                let ver = RepoResolver::strip_tag_prefix(raw_tag).to_string();
                let prefix = raw_tag.strip_suffix(&ver).unwrap_or("").to_string();
                (ver, prefix)
            }
            None => utils::detect_version_and_prefix(workspace_path, &app_id)
                .unwrap_or_else(|| ("1.0.0".to_string(), "".to_string())),
        };

        let tag_value = format!("{}%{{version}}", tag_prefix);

        let license = meson
            .license
            .clone()
            .unwrap_or_else(|| "GPL-3.0-or-later".to_string());

        let summary = Self::detect_summary(workspace_path, &name);

        let bug_url_line = match bug_url {
            Some(url) => format!("BugURL:         {}\n", url),
            None => String::new(),
        };

        let build_arch_line = if meson.is_noarch() {
            "\nBuildArch:      noarch\n"
        } else {
            ""
        };

        // Enforce lowercase URLs specifically for Codeberg to ensure %forgesetup
        // extracts into the correctly cased tarball directory.
        let final_forgeurl = if canonical_url.to_lowercase().contains("codeberg.org") {
            canonical_url.to_lowercase()
        } else {
            canonical_url.to_string()
        };

        let mut header = format!(
            "%global         app_id        {}\n\
             %global         forgeurl      {}\n\
             %global         tag           {}\n\n\
             Name:           {}\n\
             Version:        {}\n\
             Release:        1%{{?dist}}\n\
             Summary:        {}\n\
             License:        {}\n\
             {}\
             {}\n\
             %forgemeta\n\n\
             URL:            %{{forgeurl}}\n\
             Source0:        %{{forgesource}}",
            app_id,
            final_forgeurl,
            tag_value,
            name,
            version,
            summary,
            license,
            bug_url_line,
            build_arch_line
        );

        header.push_str("\n\n");
        (header, version)
    }

    fn detect_summary(workspace_path: &Path, app_name: &str) -> String {
        // 1. Try MetaInfo / AppData XML <summary>
        let appstream_path = utils::find_metainfo_file(workspace_path)
            .or_else(|| utils::find_appdata_file(workspace_path));

        if let Some(path) = appstream_path {
            let xml_re = Regex::new(r"(?s)<summary>(.*?)</summary>").unwrap();

            if let Ok(content) = std::fs::read_to_string(&path)
                && let Some(caps) = xml_re.captures(&content)
            {
                let clean = Regex::new(r"<[^>]*>")
                    .unwrap()
                    .replace_all(caps[1].trim(), "")
                    .trim()
                    .to_string();
                if !clean.is_empty() {
                    return clean;
                }
            }
        }

        // 2. Try Desktop file Comment=
        if utils::has_desktop_file(workspace_path) {
            let comment_re = Regex::new(r"(?m)^_?Comment=(.+)$").unwrap();
            if let Some(comment) =
                utils::find_and_extract_regex(workspace_path, &[".desktop"], &comment_re)
            {
                return comment;
            }
        }

        format!("{} application", app_name)
    }
}
