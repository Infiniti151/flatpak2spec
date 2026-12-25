// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::manifest::FlatpakManifest;
use crate::meson::MesonProject;
use crate::utils::{check_file_extension, detect_systemd_units, find_matching_files};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct FilesContext {
    pub binary_name: String,
    pub extra_binaries: Vec<String>,
    pub raw_project_name: String,
    pub has_i18n: bool,
    /// gettext domain as a spec macro or literal; see `lang_domain()`.
    pub gettext_domain: Option<String>,
    pub desktop_files: Vec<String>,
    pub metainfo_files: Vec<String>,
    pub appdata_files: Vec<String>,
    pub gschema_files: Vec<String>,
    pub dbus_services: Vec<String>,
    pub mime_files: Vec<String>,
    pub has_icons: bool,
    pub has_user_service: bool,
    pub has_system_service: bool,
    pub pkgdata_dir: Option<String>,
    pub doc_files: Vec<String>,
    pub license_files: Vec<String>,
}

impl FilesContext {
    /// The name `%find_lang` and `%files -f` must both use.
    pub fn lang_domain(&self) -> &str {
        self.gettext_domain.as_deref().unwrap_or("%{name}")
    }

    pub fn inspect(
        workspace: &Path,
        manifest: Option<&FlatpakManifest>,
        meson: Option<&MesonProject>,
    ) -> Self {
        let meson_name = meson.and_then(|m| m.name.as_deref());
        let manifest_id = manifest.and_then(|m| m.id.as_deref());
        let manifest_cmd = manifest.and_then(|m| m.command.as_deref());
        let app_id = manifest
            .and_then(|m| m.resolve_app_id(workspace))
            .or_else(|| manifest_id.map(str::to_string));

        let raw_project_name = meson_name.unwrap_or_default().to_string();
        let raw_cmd = manifest_cmd.unwrap_or_default().to_string();

        let binary_name = match manifest_cmd {
            Some(cmd) => {
                if Some(cmd) == meson_name {
                    "%{name}".to_string()
                } else if Some(cmd) == manifest_id {
                    "%{app_id}".to_string()
                } else {
                    cmd.to_string()
                }
            }
            None => "%{name}".to_string(),
        };

        let pkgdata_dir = meson.and_then(|m| m.pkgdata_dir.clone());

        // Collect extra binaries from Meson targets (executables & custom_targets)
        let mut extra_binaries = Vec::new();
        if let Some(m) = meson {
            for bin in &m.installed_executables {
                // Filter out primary binary candidates
                let is_primary = bin == &raw_project_name || bin == &raw_cmd || bin == &binary_name;

                if !is_primary && !extra_binaries.contains(bin) {
                    extra_binaries.push(bin.clone());
                }
            }
        }
        extra_binaries.sort();

        let has_i18n = meson.map(|m| m.has_compiled_translations).unwrap_or(false);

        let gettext_domain = detect_gettext_domain(
            workspace,
            app_id.as_deref(),
            meson_name,
            meson.and_then(|m| m.gettext_domain()),
        );

        let resolve_stems = |meson_stems: Option<&[String]>, fallback_ext: &str| -> Vec<String> {
            let mut resolved: Vec<String> = if let Some(items) = meson_stems
                && !items.is_empty()
            {
                items
                    .iter()
                    .map(|raw| resolve_meson_stem(raw, app_id.as_deref(), meson_name))
                    .collect()
            } else {
                collect_file_stems(workspace, fallback_ext)
                    .into_iter()
                    .map(|stem| format_stem_macro(&stem, app_id.as_deref(), meson_name))
                    .collect()
            };
            resolved.sort();
            resolved.dedup();
            resolved
        };

        let installed = meson.map(|m| &m.installed_outputs);

        let desktop_files =
            resolve_stems(installed.map(|o| o.desktop_stems.as_slice()), ".desktop");
        let gschema_files = resolve_stems(
            installed.map(|o| o.gschema_stems.as_slice()),
            ".gschema.xml",
        );
        let metainfo_files = resolve_stems(
            installed.map(|o| o.metainfo_stems.as_slice()),
            ".metainfo.xml",
        );
        let appdata_files = resolve_stems(
            installed.map(|o| o.appdata_stems.as_slice()),
            ".appdata.xml",
        );

        let mut dbus_services = if let Some(items) =
            installed.map(|o| o.dbus_service_stems.as_slice())
            && !items.is_empty()
        {
            items
                .iter()
                .map(|raw| resolve_meson_stem(raw, app_id.as_deref(), meson_name))
                .collect()
        } else {
            collect_dbus_services(workspace, app_id.as_deref(), meson_name)
        };
        dbus_services.sort();
        dbus_services.dedup();

        let mut mime_files = if let Some(items) = installed.map(|o| o.mime_files.as_slice())
            && !items.is_empty()
        {
            items
                .iter()
                .map(|raw| resolve_mime_output_file(raw, app_id.as_deref(), meson_name))
                .collect()
        } else {
            collect_mime_files(workspace, app_id.as_deref(), meson_name)
        };
        mime_files.sort();
        mime_files.dedup();

        let has_icons =
            check_file_extension(workspace, ".svg") || check_file_extension(workspace, ".png");

        let systemd = detect_systemd_units(workspace);
        let (doc_files, license_files) = scan_docs_and_licenses(workspace);

        Self {
            binary_name,
            extra_binaries,
            raw_project_name,
            has_i18n,
            gettext_domain,
            desktop_files,
            metainfo_files,
            appdata_files,
            gschema_files,
            dbus_services,
            mime_files,
            has_icons,
            has_user_service: systemd.has_user,
            has_system_service: systemd.has_system,
            pkgdata_dir,
            doc_files,
            license_files,
        }
    }
}

/// Works out the gettext domain: a template named after the app id or project in `po/` wins,
/// otherwise the `i18n.gettext()` argument from `meson.build`.
fn detect_gettext_domain(
    workspace: &Path,
    app_id: Option<&str>,
    meson_name: Option<&str>,
    meson_domain: Option<String>,
) -> Option<String> {
    let po_stems: Vec<String> = fs::read_dir(workspace.join("po"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let ext = path.extension()?.to_str()?;
            if ext != "pot" && ext != "po" {
                return None;
            }
            Some(path.file_stem()?.to_str()?.to_string())
        })
        .collect();

    if let Some(id) = app_id
        && po_stems.iter().any(|stem| stem == id)
    {
        return Some("%{app_id}".to_string());
    }
    if let Some(name) = meson_name
        && po_stems.iter().any(|stem| stem.eq_ignore_ascii_case(name))
    {
        return Some("%{name}".to_string());
    }

    meson_domain.map(|raw| resolve_meson_stem(&raw, app_id, meson_name))
}

/// Resolves a stem extracted from Meson output expressions (`__APP_ID__`, `__MESON_NAME__`,
/// or a concrete stem) into an RPM spec macro or literal stem.
fn resolve_meson_stem(raw_stem: &str, app_id: Option<&str>, meson_name: Option<&str>) -> String {
    let trimmed = raw_stem.trim();

    if trimmed.contains("__APP_ID__") {
        let replacement = if app_id.is_some() {
            "%{app_id}"
        } else if meson_name.is_some() {
            "%{name}"
        } else {
            "%{app_id}"
        };
        return trimmed.replace("__APP_ID__", replacement);
    }

    if trimmed.contains("__MESON_NAME__") {
        return trimmed.replace("__MESON_NAME__", "%{name}");
    }

    format_stem_macro(trimmed, app_id, meson_name)
}

/// Resolves a MIME filename extracted from Meson output while preserving `.mime.xml` casing.
fn resolve_mime_output_file(
    raw_file: &str,
    app_id: Option<&str>,
    meson_name: Option<&str>,
) -> String {
    let trimmed = raw_file.trim();
    let lower = trimmed.to_lowercase();
    if lower.ends_with(".mime.xml") {
        let split_idx = trimmed.len() - ".mime.xml".len();
        let stem = &trimmed[..split_idx];
        let ext = &trimmed[split_idx..];
        let resolved_stem = resolve_meson_stem(stem, app_id, meson_name);
        return format!("{resolved_stem}{ext}");
    }
    trimmed.to_string()
}

/// Collects unique file stems for a given extension (e.g., `.desktop`, `.gschema.xml`,
/// `.metainfo.xml`, `.appdata.xml`), stripping any trailing `.in` segments (such as `.in` or `.in.in`).
fn collect_file_stems(workspace: &Path, ext: &str) -> Vec<String> {
    let mut stems = Vec::new();

    for path in find_matching_files(workspace, &[ext]) {
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        let mut base = file_name;
        while let Some(stripped) = base.strip_suffix(".in") {
            base = stripped;
        }

        let Some(stem) = base.strip_suffix(ext) else {
            continue;
        };

        if !stem.is_empty() && !stems.contains(&stem.to_string()) {
            stems.push(stem.to_string());
        }
    }

    stems.sort();
    stems
}

/// Collects D-Bus `.service` files (excluding systemd units) and formats their stems.
fn collect_dbus_services(
    workspace: &Path,
    app_id: Option<&str>,
    meson_name: Option<&str>,
) -> Vec<String> {
    let mut services = Vec::new();

    for path in find_matching_files(workspace, &[".service"]) {
        let path_str = path.to_string_lossy().to_lowercase();
        let is_dbus_path = path_str.contains("dbus-1") || path_str.contains("dbus-services");
        let is_dbus_content = fs::read_to_string(&path)
            .map(|c| c.contains("[D-BUS Service]"))
            .unwrap_or(false);

        if !is_dbus_path && !is_dbus_content {
            continue;
        }

        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        let mut base = file_name;
        while let Some(stripped) = base.strip_suffix(".in") {
            base = stripped;
        }

        let Some(stem) = base.strip_suffix(".service") else {
            continue;
        };

        if !stem.is_empty() {
            let formatted = format_stem_macro(stem, app_id, meson_name);
            if !services.contains(&formatted) {
                services.push(formatted);
            }
        }
    }

    services.sort();
    services
}

/// Collects MIME package XML files (`.mime.xml` / `.Mime.xml`, including `.in` / `.in.in` templates)
/// while preserving the exact extension casing.
fn collect_mime_files(
    workspace: &Path,
    app_id: Option<&str>,
    meson_name: Option<&str>,
) -> Vec<String> {
    let mut mime_files = Vec::new();

    for path in find_matching_files(workspace, &[".mime.xml"]) {
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        let mut base = file_name;
        while let Some(stripped) = base.strip_suffix(".in") {
            base = stripped;
        }

        let lower = base.to_lowercase();
        if !lower.ends_with(".mime.xml") {
            continue;
        }

        let split_idx = base.len() - ".mime.xml".len();
        let stem = &base[..split_idx];
        let ext = &base[split_idx..];

        if !stem.is_empty() {
            let formatted_stem = format_stem_macro(stem, app_id, meson_name);
            let entry = format!("{formatted_stem}{ext}");
            if !mime_files.contains(&entry) {
                mime_files.push(entry);
            }
        }
    }

    mime_files.sort();
    mime_files
}

/// Maps a resolved file stem to `%{app_id}` or `%{name}` if it matches, or keeps the exact stem.
fn format_stem_macro(stem: &str, app_id: Option<&str>, meson_name: Option<&str>) -> String {
    if let Some(id) = app_id
        && !id.is_empty()
        && stem == id
    {
        return "%{app_id}".to_string();
    }

    if let Some(name) = meson_name
        && !name.is_empty()
        && stem.eq_ignore_ascii_case(name)
    {
        return "%{name}".to_string();
    }

    stem.to_string()
}

/// Formats a binary name by replacing occurrences of the project name with `%{name}`.
fn format_binary_macro(binary: &str, project_name: &str) -> String {
    if !project_name.is_empty() && binary.contains(project_name) {
        binary.replace(project_name, "%{name}")
    } else {
        binary.to_string()
    }
}

/// Scans the workspace root for standard license and documentation files.
fn scan_docs_and_licenses(workspace: &Path) -> (Vec<String>, Vec<String>) {
    let license_stems: HashSet<&str> = ["license", "copying"].into_iter().collect();

    let doc_stems: HashSet<&str> = [
        "readme",
        "changelog",
        "news",
        "authors",
        "contributors",
        "todo",
    ]
    .into_iter()
    .collect();

    let allowed_extensions: HashSet<&str> =
        ["", "md", "rst", "txt", "markdown"].into_iter().collect();

    let mut docs = Vec::new();
    let mut licenses = Vec::new();

    if let Ok(entries) = std::fs::read_dir(workspace) {
        for entry in entries.flatten() {
            let path = entry.path();

            if path.is_file() {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();

                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();

                if allowed_extensions.contains(ext.as_str())
                    && let Some(file_name) = path.file_name().and_then(|n| n.to_str())
                {
                    if license_stems.contains(stem.as_str()) {
                        licenses.push(file_name.to_string());
                    } else if doc_stems.contains(stem.as_str()) {
                        docs.push(file_name.to_string());
                    }
                }
            }
        }
    }

    docs.sort();
    licenses.sort();
    (docs, licenses)
}

pub fn generate_files_section(ctx: &FilesContext) -> String {
    let mut out = String::new();

    // 1. Header with language macro if i18n is enabled
    if ctx.has_i18n {
        out.push_str(&format!("%files -f {}.lang\n", ctx.lang_domain()));
    } else {
        out.push_str("%files\n");
    }

    // 2. Licenses & Docs
    if !ctx.license_files.is_empty() {
        out.push_str(&format!("%license {}\n", ctx.license_files.join(" ")));
    }
    if !ctx.doc_files.is_empty() {
        out.push_str(&format!("%doc {}\n", ctx.doc_files.join(" ")));
    }

    // 3. Main Executable & Subproject/Extra Executables
    out.push_str(&format!("%{{_bindir}}/{}\n", ctx.binary_name));

    for extra_bin in &ctx.extra_binaries {
        let formatted_bin = format_binary_macro(extra_bin, &ctx.raw_project_name);
        out.push_str(&format!("%{{_bindir}}/{}\n", formatted_bin));
    }

    // 4. Data Directories
    if let Some(dir) = &ctx.pkgdata_dir {
        out.push_str(&format!("%{{_datadir}}/{dir}\n"));
    }

    for name in &ctx.desktop_files {
        out.push_str(&format!("%{{_datadir}}/applications/{name}.desktop\n"));
    }
    if ctx.has_icons {
        out.push_str("%{_datadir}/icons/hicolor/*/apps/*\n");
    }
    for name in &ctx.gschema_files {
        out.push_str(&format!(
            "%{{_datadir}}/glib-2.0/schemas/{name}.gschema.xml\n"
        ));
    }
    for name in &ctx.dbus_services {
        out.push_str(&format!("%{{_datadir}}/dbus-1/services/{name}.service\n"));
    }
    for file in &ctx.mime_files {
        out.push_str(&format!("%{{_datadir}}/mime/packages/{file}\n"));
    }

    // 5. MetaInfo/AppData XML
    for name in &ctx.metainfo_files {
        out.push_str(&format!("%{{_metainfodir}}/{name}.metainfo.xml\n"));
    }
    for name in &ctx.appdata_files {
        out.push_str(&format!("%{{_datadir}}/appdata/{name}.appdata.xml\n"));
    }

    // 6. Systemd Units
    if ctx.has_user_service {
        out.push_str("%{_userunitdir}/*.service\n");
    }
    if ctx.has_system_service {
        out.push_str("%{_unitdir}/*.service\n");
    }

    out
}
