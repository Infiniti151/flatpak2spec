// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::meson::MesonProject;
use crate::sections::build::BuildSection;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/pkgconfig_to_devel.rs"));

/// -devel packages kept as-is because they provide RPM macros or build helpers
const KEEP_AS_DEVEL: &[&str] = &["python3-devel", "ruby-devel"];

pub struct DepsSection;

impl DepsSection {
    pub fn generate(
        meson: &MesonProject,
        _workspace_path: &Path,
        extra_build_requires: &[String],
        extra_requires: &[String],
    ) -> String {
        let mut build_requires = BTreeSet::new();
        let mut requires = BTreeSet::new();

        // 0. Forge macros requirement
        build_requires.insert("forge-srpm-macros".to_string());

        if BuildSection::needs_submodules(_workspace_path) {
            build_requires.insert("git-core".to_string());
        }

        // 1. Core Meson build requirements
        if let Some(version) = &meson.meson_min_version {
            build_requires.insert(format!("meson >= {}", version));
        } else {
            build_requires.insert("meson".to_string());
        }

        // 2. Python/GJS/Ruby detection
        if meson.is_python_app && meson.needs_python_build_tool {
            build_requires.insert("python3-devel".to_string());
        }

        if meson.is_python_app {
            requires.insert("python3".to_string());

            if meson.modules.has_gnome {
                requires.insert("python3-gobject".to_string());
            }
        }

        if meson.is_gjs_app {
            requires.insert("gjs".to_string());
        }

        if meson.is_ruby_gem {
            build_requires.insert("rubygems-devel".to_string());
        } else if meson.is_ruby_app {
            build_requires.insert("ruby-devel".to_string());
            requires.insert("ruby(release)".to_string());
        }

        if meson.has_ruby_extension {
            build_requires.insert("make".to_string());
        }

        // 3. Language compilers
        let mut notes = BTreeSet::new();

        for lang in &meson.languages {
            match lang.to_lowercase().as_str() {
                "c" => {
                    build_requires.insert("gcc".to_string());
                }
                "cpp" => {
                    build_requires.insert("gcc-c++".to_string());
                }
                "objc" => {
                    build_requires.insert("gcc-objc".to_string());
                }
                "objcpp" => {
                    build_requires.insert("gcc-objc++".to_string());
                }
                "fortran" => {
                    build_requires.insert("gcc-gfortran".to_string());
                }
                "d" => {
                    build_requires.insert("gcc-gdc".to_string());
                }
                "cython" => {
                    build_requires.insert("python3-cython".to_string());
                }
                "vala" => {
                    build_requires.insert("valac".to_string());
                }
                "rust" => {
                    build_requires.insert("cargo".to_string());
                }
                "swift" => {
                    build_requires.insert("swift-lang".to_string());
                }
                "cs" => {
                    build_requires.insert("mono-devel".to_string());
                }
                "nasm" => {
                    build_requires.insert("nasm".to_string());
                }
                "cuda" => {
                    notes.insert(
                "# TODO(cuda): No standard Fedora BuildRequires; install NVIDIA CUDA Toolkit from NVIDIA's repo\n\
                 # and expose nvcc/CUDA_PATH in the build environment if building CUDA targets."
            );
                }
                "masm" => {
                    notes.insert(
                "# TODO(masm): MASM (ml64/ml) is Windows/MSVC-specific; no Linux RPM compiler package.\n\
                 # Cross-compile on Windows/MinGW-MSVC or disable MASM sources for native RPM builds."
            );
                }
                _ => {}
            }
        }

        if meson.needs_rb_sys {
            notes.insert(
        "# TODO(rb-sys): Ruby extension built with rb-sys; rubygem-rb_sys is not packaged in Fedora.\n\
         # Vendor or package it separately, or this build will fail."
         );
        }

        if meson.is_rust_project() {
            build_requires.insert("cargo".to_string());
        }

        // 4. Direct pkgconfig dependencies
        for pkg in &meson.pkgconfig_deps {
            build_requires.insert(pkg.clone());
        }

        // 5. Build tools discovered via find_program() in Meson AST
        for tool in &meson.required_tools {
            let rpm_pkg = Self::map_tool_to_rpm_package(tool).unwrap_or(tool.as_str());
            build_requires.insert(rpm_pkg.to_string());
        }

        // 6. Blueprint compiler check
        if meson.modules.has_blueprint {
            build_requires.insert("blueprint-compiler".to_string());
            if meson.modules.has_gnome {
                build_requires.insert("pkgconfig(gtk4)".to_string());
                build_requires.insert("pkgconfig(libadwaita-1)".to_string());
            }
        }

        // 7. Localization tools from Meson
        if meson.modules.has_i18n || meson.has_po_subdir() {
            build_requires.insert("gettext".to_string());
            build_requires.insert("glibc-langpack-en".to_string());
        }

        // GNOME / post-install tool dependencies from Meson
        if meson.modules.gnome_post_install.glib_compile_schemas || !meson.tests_schema_file {
            build_requires.insert("pkgconfig(glib-2.0)".to_string());
        }

        if meson.modules.gnome_post_install.gtk_update_icon_cache {
            build_requires.insert("gtk-update-icon-cache".to_string());
        }

        if meson.modules.gnome_post_install.update_desktop_database || !meson.tests_desktop_file {
            build_requires.insert("desktop-file-utils".to_string());
        }

        // 8. AppStream validator dependencies detected in Meson files
        if meson.has_appstreamcli {
            build_requires.insert("appstream".to_string());
        } else if meson.has_appstream_util {
            build_requires.insert("libappstream-glib".to_string());
        } else {
            build_requires.insert("appstream".to_string());
        }

        // 9. Runtime UI & Theme Requirements
        if meson.is_python_app || meson.is_gjs_app {
            if meson.modules.has_gnome {
                requires.insert("gtk4".to_string());
                requires.insert("libadwaita".to_string());
            }
            requires.insert("hicolor-icon-theme".to_string());
        } else if meson.modules.has_gnome || meson.is_rust_project() {
            requires.insert("hicolor-icon-theme".to_string());
        }

        Self::deduplicate_versioned(&mut build_requires);
        Self::normalize_devel_to_pkgconfig(&mut build_requires);
        Self::deduplicate_versioned(&mut requires);

        for dep in extra_build_requires {
            let trimmed = dep.trim();
            if !trimmed.is_empty() {
                build_requires.insert(trimmed.to_string());
            }
        }

        for dep in extra_requires {
            let trimmed = dep.trim();
            if !trimmed.is_empty() {
                requires.insert(trimmed.to_string());
            }
        }

        let mut output = String::new();

        // BuildRequires block
        if !build_requires.is_empty() {
            let mut sorted_br: Vec<String> = build_requires.into_iter().collect();
            sorted_br.sort_by(|a, b| {
                let rank = |s: &str| -> u8 {
                    if s.starts_with("meson") || s.starts_with("ninja") {
                        0
                    } else if s.starts_with("pkgconfig(") {
                        2
                    } else {
                        1
                    }
                };
                rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
            });

            for req in sorted_br {
                output.push_str(&format!("BuildRequires:  {}\n", req));
            }
        }

        // CUDA/MASM notes
        if !notes.is_empty() {
            if !output.is_empty() {
                output.push('\n');
            }
            for note in notes {
                output.push_str(note);
                output.push('\n');
            }
        }

        // Requires block
        if !requires.is_empty() {
            output.push('\n');
            for req in requires {
                output.push_str(&format!("Requires:       {}\n", req));
            }
        }

        output
    }

    fn deduplicate_pkgconfig_devel(build_requires: &mut BTreeSet<String>) {
        let present_pkgconfig: HashSet<&str> = build_requires
            .iter()
            .filter(|dep| dep.starts_with("pkgconfig("))
            .map(|dep| dep.split_whitespace().next().unwrap_or(dep.as_str()))
            .collect();

        let devels_to_remove: Vec<&str> = PKGCONFIG_TO_DEVEL
            .iter()
            .filter(|(pc, _)| present_pkgconfig.contains(*pc))
            .map(|(_, devel)| *devel)
            .filter(|devel| !KEEP_AS_DEVEL.contains(devel))
            .collect();

        for devel in devels_to_remove {
            build_requires.remove(devel);
        }
    }

    fn normalize_devel_to_pkgconfig(build_requires: &mut BTreeSet<String>) {
        // 1. Snapshot existing pkgconfig(...) entries so they are always preserved.
        let existing_pkgconfig: HashSet<String> = build_requires
            .iter()
            .filter(|dep| dep.starts_with("pkgconfig("))
            .map(|dep| {
                dep.split_whitespace()
                    .next()
                    .unwrap_or(dep.as_str())
                    .to_string()
            })
            .collect();

        // 2. Collect -devel entries to replace.
        let devel_deps: Vec<String> = build_requires
            .iter()
            .filter(|dep| !dep.starts_with("pkgconfig(") && dep.ends_with("-devel"))
            .cloned()
            .collect();

        for devel in devel_deps {
            if KEEP_AS_DEVEL.contains(&devel.as_str()) {
                continue;
            }

            let canonical_pc = match devel.as_str() {
                "glib2-devel" => Some("pkgconfig(glib-2.0)"),
                "gtk4-devel" => Some("pkgconfig(gtk4)"),
                other => PKGCONFIG_TO_DEVEL
                    .iter()
                    .find(|(_, mapped_devel)| *mapped_devel == other)
                    .map(|(pc, _)| *pc),
            };

            if let Some(pc) = canonical_pc {
                build_requires.remove(&devel);
                // Only insert the canonical pkgconfig if no pkgconfig(...) for this
                // devel package is already present (preserves e.g. pkgconfig(gmodule-2.0)).
                let already_covered = existing_pkgconfig.iter().any(|existing| {
                    PKGCONFIG_TO_DEVEL
                        .iter()
                        .any(|(map_pc, map_devel)| *map_devel == devel && *map_pc == existing)
                });
                if !already_covered {
                    build_requires.insert(pc.to_string());
                }
            }
        }

        // 3. Keep your existing deduplication guard for any remaining overlaps.
        Self::deduplicate_pkgconfig_devel(build_requires);
    }

    /// Maps binary tool names discovered via `find_program()` to standard RPM package names.
    fn map_tool_to_rpm_package(tool: &str) -> Option<&'static str> {
        match tool {
            // GLib tools -> glib2-devel
            "glib-compile-schemas" | "glib-compile-resources" | "gdbus-codegen" => {
                Some("glib2-devel")
            }

            // AppStream validation tools
            "appstream-util" => Some("libappstream-glib"),
            "appstreamcli" => Some("appstream"),

            // Other mismatched binaries
            "desktop-file-validate" => Some("desktop-file-utils"),
            "git" => Some("git-core"),
            "msgfmt" | "msgmerge" | "xgettext" => Some("gettext"),

            // Anything not listed here falls through to tool.clone()
            _ => None,
        }
    }

    fn base_dep_name(dep: &str) -> &str {
        let trimmed = dep.trim();
        let end = trimmed
            .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '<'))
            .unwrap_or(trimmed.len());
        trimmed[..end].trim()
    }

    fn deduplicate_versioned(deps: &mut BTreeSet<String>) {
        let versioned_bases: HashSet<String> = deps
            .iter()
            .filter_map(|dep| {
                let trimmed = dep.trim();
                let base = Self::base_dep_name(trimmed);
                if !base.is_empty() && trimmed != base {
                    Some(base.to_string())
                } else {
                    None
                }
            })
            .collect();

        if versioned_bases.is_empty() {
            return;
        }

        deps.retain(|dep| !versioned_bases.contains(dep.trim()));
    }
}
