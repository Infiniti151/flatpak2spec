// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `-v` / `-vv` / `-vvv` metadata report: what was extracted from the Flatpak manifest,
//! the Meson project and the git workspace, and what `%files` / `%check` will use.

use crate::manifest::FlatpakManifest;
use crate::meson::MesonProject;
use crate::repository::RepoResolver;
use crate::sections::files::FilesContext;
use crate::utils::print_verbose;
use std::path::Path;

/// Prints the verbose metadata tables, more of them at higher verbosity:
/// - `-v`   (1): Project Summary and Resolved Packaging Values
/// - `-vv`  (2): + Build Details (everything else extracted from the manifest and Meson)
/// - `-vvv` (3): + Meson Options
pub fn print_metadata(
    verbosity: u8,
    workspace: &Path,
    manifest: &FlatpakManifest,
    meson_proj: &MesonProject,
) {
    print_verbose(&format!("\nVerbosity level: {}", verbosity));

    let gnome_hooks = &meson_proj.modules.gnome_post_install;
    let files_ctx = FilesContext::inspect(workspace, Some(manifest), Some(meson_proj));

    // ---- Level 1: the essentials ----
    let base_url = RepoResolver::resolve_web_url(workspace);
    let submodules = join_or_none(RepoResolver::git_submodules(workspace).iter().map(|sub| {
        let note = if sub.is_blueprint_compiler() {
            " [ignored]"
        } else {
            ""
        };
        match resolve_submodule_url(&base_url, &sub.url) {
            Some(resolved) if resolved != sub.url => {
                format!("{} ({} -> {}){}", sub.path, sub.url, resolved, note)
            }
            _ => format!("{} ({}){}", sub.path, sub.url, note),
        }
    }));

    let summary: Vec<(&str, String)> = vec![
        (
            "Resolved App ID",
            manifest
                .resolve_app_id(workspace)
                .as_deref()
                .unwrap_or("<none>")
                .to_string(),
        ),
        (
            "Command",
            manifest.command.as_deref().unwrap_or("<none>").to_string(),
        ),
        (
            "Buildsystem",
            manifest
                .effective_buildsystem(workspace)
                .as_deref()
                .unwrap_or("<none>")
                .to_string(),
        ),
        (
            "Runtime",
            manifest.runtime.as_deref().unwrap_or("<none>").to_string(),
        ),
        (
            "Runtime Version",
            manifest
                .runtime_version
                .as_deref()
                .unwrap_or("<none>")
                .to_string(),
        ),
        (
            "Meson Name",
            meson_proj.name.as_deref().unwrap_or("<none>").to_string(),
        ),
        (
            "Meson App Version",
            meson_proj
                .version
                .clone()
                .or_else(|| {
                    RepoResolver::current_tag(workspace)
                        .map(|tag| RepoResolver::strip_tag_prefix(&tag).to_string())
                })
                .unwrap_or_else(|| "<none>".to_string()),
        ),
        (
            "License",
            meson_proj
                .license
                .as_deref()
                .unwrap_or("<none>")
                .to_string(),
        ),
        ("Is Noarch", meson_proj.is_noarch().to_string()),
        ("Git Submodules", submodules),
    ];
    print_table("Project Summary", &summary);

    // ---- Level 1: resolved values, exactly as %files / %check / %install will use them ----
    let resolved: Vec<(&str, String)> = vec![
        ("Binary", files_ctx.binary_name.clone()),
        ("Extra Binaries", join_or_none(&files_ctx.extra_binaries)),
        (
            "Data Dir",
            files_ctx
                .pkgdata_dir
                .as_deref()
                .unwrap_or("<none>")
                .to_string(),
        ),
        (
            "Gettext Domain",
            if files_ctx.has_i18n {
                files_ctx.lang_domain().to_string()
            } else {
                "<no i18n>".to_string()
            },
        ),
        ("Desktop", join_or_none(&files_ctx.desktop_files)),
        ("Metainfo", join_or_none(&files_ctx.metainfo_files)),
        ("AppData", join_or_none(&files_ctx.appdata_files)),
        ("GSchemas", join_or_none(&files_ctx.gschema_files)),
        ("D-Bus Services", join_or_none(&files_ctx.dbus_services)),
        ("MIME Files", join_or_none(&files_ctx.mime_files)),
        ("Icons", files_ctx.has_icons.to_string()),
        (
            "Systemd Units",
            format!(
                "user={} system={}",
                files_ctx.has_user_service, files_ctx.has_system_service
            ),
        ),
        ("Licenses", join_or_none(&files_ctx.license_files)),
        ("Docs", join_or_none(&files_ctx.doc_files)),
    ];
    print_table("Resolved Packaging Values", &resolved);

    // ---- Level 2: everything else extracted from the manifest and Meson ----
    if verbosity >= 2 {
        let mut details: Vec<(&str, String)> = vec![
            (
                "Manifest ID",
                manifest.id.as_deref().unwrap_or("<none>").to_string(),
            ),
            (
                "SDK",
                manifest.sdk.as_deref().unwrap_or("<none>").to_string(),
            ),
            (
                "Meson Min Version",
                meson_proj
                    .meson_min_version
                    .as_deref()
                    .unwrap_or("<none>")
                    .to_string(),
            ),
            ("Compiled Languages", join_or_none(&meson_proj.languages)),
            (
                "Compiled Translations",
                meson_proj.has_compiled_translations.to_string(),
            ),
            ("Is Python App", meson_proj.is_python_app.to_string()),
            ("Is GJS App", meson_proj.is_gjs_app.to_string()),
            ("Is GNOME App", meson_proj.modules.has_gnome.to_string()),
            (
                "Meson Imports",
                format!(
                    "i18n={} gnome={} blueprint={}",
                    meson_proj.modules.has_i18n,
                    meson_proj.modules.has_gnome,
                    meson_proj.modules.has_blueprint
                ),
            ),
            ("Subdirs", join_or_none(&meson_proj.modules.subdirs)),
            (
                "Executables",
                join_or_none(&meson_proj.installed_executables),
            ),
            ("pkg-config Deps", join_or_none(&meson_proj.pkgconfig_deps)),
            ("Required Tools", join_or_none(&meson_proj.required_tools)),
            (
                "Post-install Hooks",
                format!(
                    "schemas={} icon-cache={} desktop-db={}",
                    gnome_hooks.glib_compile_schemas,
                    gnome_hooks.gtk_update_icon_cache,
                    gnome_hooks.update_desktop_database
                ),
            ),
            (
                "Meson Tests",
                format!(
                    "desktop={} appstream={} schema={}",
                    meson_proj.tests_desktop_file,
                    meson_proj.tests_appstream_file,
                    meson_proj.tests_schema_file
                ),
            ),
            (
                "Validators",
                format!(
                    "appstreamcli={} appstream-util={}",
                    meson_proj.has_appstreamcli, meson_proj.has_appstream_util
                ),
            ),
            ("Has Cargo.toml", meson_proj.has_cargo_toml.to_string()),
            (
                "Python Build Tool",
                meson_proj.needs_python_build_tool.to_string(),
            ),
        ];

        match &manifest.modules {
            Some(modules) if !modules.is_empty() => {
                for (idx, module) in modules.iter().enumerate() {
                    let label = if idx == 0 { "Flatpak Modules" } else { "" };
                    let desc = match module {
                        crate::manifest::Module::Path(p) => format!("external: {}", p),
                        crate::manifest::Module::Detail(d) => format!(
                            "{} (buildsystem: {})",
                            d.name,
                            d.buildsystem.as_deref().unwrap_or("<none>")
                        ),
                    };
                    details.push((label, desc));
                }
            }
            _ => {
                details.push(("Flatpak Modules", "<none>".to_string()));
            }
        }

        print_table("Build Details", &details);
    }

    // ---- Level 3: options declared in meson.options / meson_options.txt ----
    if verbosity >= 3 && !meson_proj.options.is_empty() {
        let option_rows: Vec<(&str, String)> = meson_proj
            .options
            .iter()
            .map(|opt| (opt.name.as_str(), opt.summary()))
            .collect();
        print_table("Meson Options", &option_rows);
    }
}

/// Joins any collection of strings with ", ", or returns "<none>" if it's empty.
fn join_or_none<I, S>(items: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let joined = items
        .into_iter()
        .map(|s| s.as_ref().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if joined.is_empty() {
        "<none>".to_string()
    } else {
        joined
    }
}

/// Prints a two-column Field/Value table that fits the terminal, in the verbose color.
fn print_table(title: &str, rows: &[(&str, String)]) {
    for line in format_table(title, rows, terminal_width()) {
        print_verbose(&line);
    }
}

/// Terminal width from `$COLUMNS`, falling back to 100.
fn terminal_width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|c| c.parse::<usize>().ok())
        .filter(|&c| c >= 40)
        .unwrap_or(100)
}

/// Wraps `text` to at most `width` characters per line. Comma-separated lists break only
/// between items; other text breaks at spaces. Words longer than a line are hard-split.
fn wrap_text(text: &str, width: usize) -> Vec<String> {
    const KEEP: char = '\u{E000}'; // stands in for a space that must not break

    let width = width.max(1);
    let protected = if text.contains(", ") {
        let items: Vec<&str> = text.split(", ").collect();
        let last = items.len() - 1;
        items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let item = item.trim().replace(' ', &KEEP.to_string());
                if i < last { format!("{item},") } else { item }
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        text.to_string()
    };

    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();

    for word in protected.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();

        while word.len() > width {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            lines.push(word.drain(..width).collect());
        }
        let word: String = word.into_iter().collect();
        if word.is_empty() {
            continue;
        }

        if current.is_empty() {
            current = word;
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(&word);
        } else {
            lines.push(std::mem::take(&mut current));
            current = word;
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines.into_iter().map(|l| l.replace(KEEP, " ")).collect()
}

/// Builds a two-column Field/Value table that fits the terminal, wrapping long values
/// onto continuation rows.
fn format_table(title: &str, rows: &[(&str, String)], total_width: usize) -> Vec<String> {
    let col1_w = rows
        .iter()
        .map(|(k, _)| k.chars().count())
        .max()
        .unwrap_or(5)
        .max("Field".len());
    let natural_w = rows
        .iter()
        .map(|(_, v)| v.chars().count())
        .max()
        .unwrap_or(5)
        .max("Value".len());

    // "| " + col1 + " | " + col2 + " |" = col1 + col2 + 7
    let col2_w = natural_w.min(total_width.saturating_sub(col1_w + 7).max(20));

    let border = format!("+{}+{}+", "-".repeat(col1_w + 2), "-".repeat(col2_w + 2));
    let mut out = vec![
        format!("\n-------------------- {title} --------------------"),
        border.clone(),
        format!("| {:<col1_w$} | {:<col2_w$} |", "Field", "Value"),
        border.clone(),
    ];
    for (field, value) in rows {
        for (i, line) in wrap_text(value, col2_w).iter().enumerate() {
            let label = if i == 0 { *field } else { "" };
            out.push(format!("| {:<col1_w$} | {:<col2_w$} |", label, line));
        }
    }
    out.push(border);
    out
}

fn resolve_submodule_url(base_url: &str, raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("git@")
        || trimmed.starts_with("ssh://")
    {
        return Some(trimmed.to_string());
    }

    let base = base_url.trim_end_matches('/');
    if base.is_empty() {
        return None;
    }

    // Walk `../` segments up the base URL's path components
    let (scheme_host, rest) = base.split_once("://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let mut segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    for part in trimmed.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }

    let resolved_path = segments.join("/");
    if resolved_path.is_empty() {
        Some(format!("{scheme_host}://{host}"))
    } else {
        Some(format!("{scheme_host}://{host}/{resolved_path}"))
    }
}
