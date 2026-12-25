// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Cli;
use crate::macros::MacroMap;
use crate::manifest::FlatpakManifest;
use crate::meson::MesonProject;
use crate::repository::RepoResolver;
use crate::sections::build::BuildSection;
use crate::sections::changelog::ChangelogContext;
use crate::sections::deps::DepsSection;
use crate::sections::description::DescriptionSection;
use crate::sections::files::{FilesContext, generate_files_section};
use crate::sections::header::HeaderSection;
use crate::sections::scriptlets::ScriptletsSection;
use crate::utils::find_matching_files;
use std::path::Path;

pub struct SpecGenerator;

impl SpecGenerator {
    pub fn generate(
        manifest: &FlatpakManifest,
        meson: &MesonProject,
        workspace_path: &Path,
        cli: &Cli,
        custom_macros: Option<&MacroMap>,
        requested_tag: Option<&str>,
    ) -> String {
        let mut spec = String::new();

        // Shared by %check/%install (build) and %files
        let files_ctx = FilesContext::inspect(workspace_path, Some(manifest), Some(meson));

        // Resolve canonical web URL for forge-srpm-macros (%global forgeurl)
        let canonical_url = RepoResolver::resolve_web_url(workspace_path);

        // 1. Preamble / Header block
        let (header, version) = HeaderSection::generate(
            manifest,
            meson,
            workspace_path,
            &canonical_url,
            cli.bug_url.as_deref(),
            requested_tag,
        );
        let header = apply_macros(header, custom_macros, true);
        spec.push_str(&header);

        if !spec.ends_with("\n\n") {
            spec.push('\n');
        }

        // 2. Dependencies (BuildRequires & Requires)
        let deps = apply_macros(
            DepsSection::generate(meson, workspace_path, &cli.build_requires, &cli.requires),
            custom_macros,
            false,
        );
        spec.push_str(&deps);

        if !deps.ends_with("\n\n") {
            spec.push('\n');
        }

        // 3. %description
        let description = DescriptionSection::generate(workspace_path, &header);
        spec.push_str(&description);

        if !description.ends_with("\n\n") {
            spec.push('\n');
        }

        // 4. Build stages (%prep, %conf, %build, %install, %check)
        let build = apply_macros(
            BuildSection::generate(meson, &files_ctx, workspace_path),
            custom_macros,
            false,
        );
        spec.push_str(&build);

        if !build.ends_with("\n\n") {
            spec.push('\n');
        }

        // 5. Scriptlets (%post, %postun, %posttrans)
        let scriptlets = apply_macros(
            ScriptletsSection::generate(workspace_path),
            custom_macros,
            false,
        );
        if !scriptlets.is_empty() {
            spec.push_str(&scriptlets);
            if !scriptlets.ends_with("\n\n") {
                spec.push('\n');
            }
        }

        // 6. %files section
        let files_ctx = FilesContext::inspect(workspace_path, Some(manifest), Some(meson));
        let files = apply_macros(generate_files_section(&files_ctx), custom_macros, false);
        spec.push_str(&files);

        if !files.ends_with("\n\n") {
            spec.push('\n');
        }

        // 7. %changelog section
        let release = "1";
        let release_xml = load_release_xml(workspace_path, Some(meson));

        let changelog = ChangelogContext::new(
            cli.packager_name(),
            cli.packager_email(),
            &version,
            release,
            requested_tag,
        )
        .generate(release_xml.as_deref(), &canonical_url);

        spec.push_str(&changelog);
        if !spec.ends_with('\n') {
            spec.push('\n');
        }

        spec
    }
}

fn apply_macros(section: String, custom_macros: Option<&MacroMap>, skip_summary: bool) -> String {
    let Some(macros) = custom_macros else {
        return section;
    };

    if !skip_summary {
        return macros.apply(&section);
    }

    section
        .split_inclusive('\n')
        .map(|line| {
            if line.trim_start().starts_with("Summary:") {
                line.to_string()
            } else {
                macros.apply(line)
            }
        })
        .collect()
}

/// Loads the first readable AppStream XML file for changelog extraction, preferring
/// `metainfo.xml` stems from Meson before `appdata.xml` stems, with a disk-scan fallback.
pub fn load_release_xml(workspace: &Path, meson: Option<&MesonProject>) -> Option<String> {
    if let Some(m) = meson {
        let candidates = m
            .installed_outputs
            .metainfo_stems
            .iter()
            .map(|stem| format!("{stem}.metainfo.xml"))
            .chain(
                m.installed_outputs
                    .appdata_stems
                    .iter()
                    .map(|stem| format!("{stem}.appdata.xml")),
            );

        for file_name in candidates {
            if let Some(path) = find_matching_files(workspace, &[&file_name])
                .into_iter()
                .next()
                && let Ok(content) = std::fs::read_to_string(path)
            {
                return Some(content);
            }
        }
    }

    // Fallback when Meson didn't record stems (or files are unquoted/generated differently)
    for ext in [".metainfo.xml", ".appdata.xml"] {
        if let Some(path) = find_matching_files(workspace, &[ext]).into_iter().next()
            && let Ok(content) = std::fs::read_to_string(path)
        {
            return Some(content);
        }
    }

    None
}
