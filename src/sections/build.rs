// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use super::files::FilesContext;
use crate::meson::MesonProject;
use crate::repository::RepoResolver;
use crate::utils::check_file_extension;
use std::path::Path;

pub struct BuildSection;

impl BuildSection {
    /// Returns true if the workspace has git submodules other than `blueprint-compiler`.
    pub fn needs_submodules(workspace_path: &Path) -> bool {
        RepoResolver::git_submodules(workspace_path)
            .iter()
            .any(|sub| !sub.is_blueprint_compiler())
    }

    pub fn generate(meson: &MesonProject, files: &FilesContext, workspace_path: &Path) -> String {
        let mut section = String::new();

        // %prep
        section.push_str("%prep\n");
        if Self::needs_submodules(workspace_path) {
            section.push_str(concat!(
                "%forgesetup\n\n",
                "# Re-initialize git context for forge tarballs to resolve submodules\n",
                "if [ ! -d \".git\" ]; then\n",
                "    git init -q\n",
                "    git remote add origin %{forgeurl}\n",
                "    git fetch -q --depth 1 origin %{tag}\n",
                "    git checkout -q -f FETCH_HEAD\n",
                "fi\n",
                "git submodule update --init --recursive\n\n",
                "%autopatch -p1\n",
            ));
        } else {
            section.push_str("%forgeautosetup -p1\n");
        }

        section.push('\n');

        //%conf
        section.push_str("%conf\n");
        section.push_str("%meson\n\n");

        // %build
        section.push_str("%build\n");
        section.push_str("%meson_build\n\n");

        // %install
        section.push_str("%install\n");
        section.push_str("%meson_install\n");
        if meson.has_non_exec_binary {
            section.push_str(
                "\n# Ensure bindir launcher is executable (upstream configure_file install_mode lacks executable bits)\n",
            );
            section.push_str(&format!(
                "chmod 0755 %{{buildroot}}%{{_bindir}}/{}\n",
                files.binary_name
            ));
        }
        if files.has_i18n {
            if meson.modules.has_gnome_help {
                section.push_str(&format!(
                    "\n%find_lang {} --with-gnome\n",
                    files.lang_domain()
                ));
            } else {
                section.push_str(&format!("\n%find_lang {}\n", files.lang_domain()));
            }
        }
        if meson.is_python_app {
            section.push_str(&format!(
                "%py3_shebang_fix %{{buildroot}}%{{_bindir}}/{}",
                files.binary_name
            ));
            if let Some(dir) = &meson.pkgdata_dir {
                section.push_str(&format!(" %{{buildroot}}%{{_datadir}}/{dir}/"));
            }
            section.push('\n');
        }
        section.push('\n');

        // %check
        section.push_str("%check\n");
        section.push_str("%meson_test\n");

        if !files.desktop_files.is_empty() && !meson.tests_desktop_file {
            section.push_str(&format!(
                "desktop-file-validate {}\n",
                buildroot_paths(&files.desktop_files, "%{_datadir}/applications", ".desktop")
            ));
        }

        if !meson.tests_appstream_file {
            let validator_cmd = if meson.has_appstream_util && !meson.has_appstreamcli {
                "appstream-util validate-relax --nonet"
            } else {
                "appstreamcli validate --no-net --explain"
            };

            if !files.metainfo_files.is_empty() {
                section.push_str(&format!(
                    "{validator_cmd} {}\n",
                    buildroot_paths(&files.metainfo_files, "%{_metainfodir}", ".metainfo.xml")
                ));
            }

            if !files.appdata_files.is_empty() {
                section.push_str(&format!(
                    "{validator_cmd} {}\n",
                    buildroot_paths(&files.appdata_files, "%{_datadir}/appdata", ".appdata.xml")
                ));
            }
        }

        if check_file_extension(workspace_path, ".gschema.xml") && !meson.tests_schema_file {
            section.push_str("glib-compile-schemas --dry-run --strict %{buildroot}%{_datadir}/glib-2.0/schemas/\n");
        }

        section.push('\n');

        section
    }
}

/// Builds a space-separated list of `%{buildroot}<dir>/<stem><ext>` paths.
fn buildroot_paths(stems: &[String], dir: &str, ext: &str) -> String {
    stems
        .iter()
        .map(|stem| format!("%{{buildroot}}{dir}/{stem}{ext}"))
        .collect::<Vec<_>>()
        .join(" ")
}
