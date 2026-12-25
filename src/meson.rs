// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::utils;
use anyhow::Result;
use regex::Regex;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

const COMPILED_LANGUAGES: &[&str] = &[
    "c", "cpp", "cuda", "cython", "d", "objc", "objcpp", "fortran", "cs", "swift", "vala", "rust",
    "nasm", "masm",
];

#[derive(Debug, Clone, Default)]
pub struct GnomePostInstall {
    pub glib_compile_schemas: bool,
    pub gtk_update_icon_cache: bool,
    pub update_desktop_database: bool,
}

#[derive(Debug, Clone, Default)]
pub struct MesonModules {
    pub has_i18n: bool,
    pub has_gnome: bool,
    pub has_gnome_help: bool,
    pub has_blueprint: bool,
    pub gnome_post_install: GnomePostInstall,
    pub subdirs: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MesonInstalledOutputs {
    pub desktop_stems: Vec<String>,
    pub metainfo_stems: Vec<String>,
    pub appdata_stems: Vec<String>,
    pub gschema_stems: Vec<String>,
    pub dbus_service_stems: Vec<String>,
    pub mime_files: Vec<String>,
}

/// One `option()` declared in the root `meson.options` / `meson_options.txt`.
#[derive(Debug, Clone, Default)]
pub struct MesonOption {
    pub name: String,
    /// The option's `type:` (boolean, string, combo, integer, array, feature, ...).
    pub kind: String,
    /// The `value:` default, as written (`false`, `[]`, `'auto'` without quotes, ...).
    pub default: Option<String>,
    pub description: Option<String>,
    /// Allowed values from `choices:`.
    pub choices: Vec<String>,
}

impl MesonOption {
    /// One-line summary for logging, e.g. `boolean | default: false | Building for Flatpak`.
    pub fn summary(&self) -> String {
        let mut parts = vec![if self.kind.is_empty() {
            "<no type>".to_string()
        } else {
            self.kind.clone()
        }];
        parts.push(format!(
            "default: {}",
            self.default.as_deref().unwrap_or("<unset>")
        ));
        if !self.choices.is_empty() {
            parts.push(format!("choices: {}", self.choices.join("|")));
        }
        if let Some(desc) = &self.description {
            parts.push(desc.clone());
        }
        parts.join(" | ")
    }
}

#[derive(Debug, Clone, Default)]
pub struct MesonProject {
    pub name: Option<String>,
    pub version: Option<String>,
    pub license: Option<String>,
    pub languages: Vec<String>,
    pub pkgconfig_deps: BTreeSet<String>,
    pub required_tools: BTreeSet<String>,
    pub installed_executables: BTreeSet<String>,
    pub meson_min_version: Option<String>,
    pub modules: MesonModules,
    pub installed_outputs: MesonInstalledOutputs,
    pub has_compiled_translations: bool,
    pub has_non_exec_binary: bool,
    pub has_appstreamcli: bool,
    pub has_appstream_util: bool,
    pub has_cargo_toml: bool,
    pub tests_desktop_file: bool,
    pub tests_appstream_file: bool,
    pub tests_schema_file: bool,
    pub needs_python_build_tool: bool,
    pub is_python_app: bool,
    pub is_gjs_app: bool,
    pub is_ruby_app: bool,
    pub is_ruby_gem: bool,
    pub has_ruby_extension: bool,
    pub needs_rb_sys: bool,
    /// App directory under datadir.
    pub pkgdata_dir: Option<String>,
    /// Options declared in the root `meson.options` / `meson_options.txt`.
    pub options: Vec<MesonOption>,
    /// First argument of `i18n.gettext()`, exactly as written in the Meson file.
    gettext_arg: Option<String>,
    /// Simple `name = value` assignments (strings, other names, `meson.project_name()`).
    string_vars: HashMap<String, String>,
}

impl MesonProject {
    pub fn parse_from_workspace(workspace_path: &Path) -> Result<Self> {
        let mut project = Self {
            has_cargo_toml: Self::detect_cargo_toml(workspace_path),
            is_ruby_gem: Self::detect_gemspec(workspace_path),
            ..Self::default()
        };

        // 1. Scan primary workspace files
        let mut meson_files = utils::find_matching_files(workspace_path, &["meson.build"]);
        let root_meson = workspace_path.join("meson.build");
        let subprojects_dir = workspace_path.join("subprojects");

        // Subprojects are handled separately; the root file goes first so the name is known.
        meson_files.retain(|path| !path.starts_with(&subprojects_dir));
        meson_files.sort_by_key(|path| path != &root_meson);

        for file_path in meson_files {
            if let Ok(content) = fs::read_to_string(&file_path) {
                let is_root = file_path == root_meson;
                project.parse_content(&content, is_root);
            }
        }

        project.options = Self::parse_options(workspace_path);

        // 2a. Scan Python and GJS source files for GI signals
        let has_source_gi = utils::find_matching_files(workspace_path, &[".py", ".js"])
            .into_iter()
            .filter_map(|path| fs::read_to_string(path).ok())
            .any(|src| Self::has_gi_signal(&src));

        project.is_python_app = utils::has_src_python_files(workspace_path);
        project.update_gnome_flag(has_source_gi);

        // 2b. Ruby sources
        if project.is_ruby_gem
            || !utils::find_files_with_suffix(workspace_path, &[".rb", ".rb.in"]).is_empty()
            || !utils::find_files_named(workspace_path, &["gemfile"]).is_empty()
        {
            project.is_ruby_app = true;
        }

        // 2c. Ruby native extensions: translate extconf.rb into `languages`
        for extconf in utils::find_files_named(workspace_path, &["extconf.rb"]) {
            project.has_ruby_extension = true;

            let Some(dir) = extconf.parent() else {
                continue;
            };
            let has = |sfx: &[&str]| !utils::find_files_with_suffix(dir, sfx).is_empty();

            if has(&[".c"]) {
                push_unique(&mut project.languages, "c");
            }
            if has(&[".cc", ".cpp", ".cxx"]) {
                push_unique(&mut project.languages, "cpp");
            }

            let uses_rb_sys = fs::read_to_string(&extconf)
                .map(|s| s.contains("rb_sys") || s.contains("create_rust_makefile"))
                .unwrap_or(false);
            if uses_rb_sys {
                project.needs_rb_sys = true;
            }
            if uses_rb_sys || dir.join("Cargo.toml").exists() {
                push_unique(&mut project.languages, "rust");
            }
        }

        // 3. Extract app-level license strictly from the root workspace
        if project.license.is_none() && utils::has_metainfo_file(workspace_path) {
            project.license = Self::extract_license_from_metainfo(workspace_path);
        }

        // 4. Scan subprojects (e.g., subprojects/magpie) and translations
        if subprojects_dir.is_dir() {
            project.parse_subproject_dependencies(&subprojects_dir);
        }

        let needs_cargo_license = project.license.as_deref().is_none_or(|l| {
            let trimmed = l.trim();
            trimmed.is_empty() || (trimmed.starts_with('@') && trimmed.ends_with('@'))
        });

        if project.has_cargo_toml
            && (project.name.is_none() || project.version.is_none() || needs_cargo_license)
            && let Some(cargo_path) = Self::find_cargo_manifest(workspace_path)
            && let Ok(cargo_content) = fs::read_to_string(&cargo_path)
        {
            let (cargo_name, cargo_version, cargo_license) =
                Self::parse_cargo_package_metadata(&cargo_content);

            if project.name.is_none() {
                project.name = cargo_name.map(|n| Self::normalize_project_name(&n));
            }
            if project.version.is_none() {
                project.version = cargo_version;
            }
            if needs_cargo_license && cargo_license.is_some() {
                project.license = cargo_license;
            }
        }

        project.has_compiled_translations = project.has_compiled_translations(workspace_path, None);

        Ok(project)
    }

    /// Parses the root-level `meson.options` (Meson >= 1.1) or `meson_options.txt`.
    fn parse_options(workspace_path: &Path) -> Vec<MesonOption> {
        let Some(content) = ["meson.options", "meson_options.txt"]
            .iter()
            .find_map(|name| fs::read_to_string(workspace_path.join(name)).ok())
        else {
            return Vec::new();
        };

        let content = strip_comments(&content);
        let call_re = Regex::new(r"\boption\s*\(").unwrap();
        let kwarg_re = Regex::new(r"(?s)^\s*([A-Za-z_]\w*)\s*:\s*(.*)$").unwrap();

        let mut options = Vec::new();
        for mat in call_re.find_iter(&content) {
            let Some(body) = call_body(&content[mat.end()..]) else {
                continue;
            };
            let mut args = split_top_level(body).into_iter();

            // First positional argument is the option name
            let Some(name) = args.next().map(unquote).filter(|n| !n.is_empty()) else {
                continue;
            };
            let mut option = MesonOption {
                name,
                ..MesonOption::default()
            };

            for arg in args {
                let Some(cap) = kwarg_re.captures(arg) else {
                    continue;
                };
                let value = cap[2].trim();
                match &cap[1] {
                    "type" => option.kind = unquote(value),
                    "value" => option.default = Some(unquote(value)),
                    "description" => option.description = Some(unquote(value)),
                    "choices" => {
                        option.choices =
                            split_top_level(value.trim_start_matches('[').trim_end_matches(']'))
                                .into_iter()
                                .map(unquote)
                                .collect();
                    }
                    _ => {}
                }
            }
            options.push(option);
        }
        options
    }

    /// Recursively collects dependencies across subprojects without modifying top-level app metadata.
    fn parse_subproject_dependencies(&mut self, subprojects_dir: &Path) {
        let subproject_mesons = Self::find_all_subproject_meson_files(subprojects_dir);
        let app_pkgdata_dir = self.pkgdata_dir.clone();
        let app_gettext_arg = self.gettext_arg.clone();

        for file_path in subproject_mesons {
            if let Ok(content) = fs::read_to_string(&file_path) {
                self.parse_content(&content, false);
            }
        }

        // A subproject's data directory doesn't belong to the app.
        self.pkgdata_dir = app_pkgdata_dir;
        self.gettext_arg = app_gettext_arg;
    }

    fn find_all_subproject_meson_files(dir: &Path) -> Vec<PathBuf> {
        let mut matches = Vec::new();
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

                if name.starts_with('.') || name == "build" || name == "_build" {
                    continue;
                }

                if path.is_dir() {
                    matches.extend(Self::find_all_subproject_meson_files(&path));
                } else if name == "meson.build" {
                    matches.push(path);
                }
            }
        }
        matches
    }

    fn parse_content(&mut self, content: &str, is_root: bool) {
        if is_root {
            // Extract project name
            let name_re = Regex::new(r#"(?i)project\s*\(\s*['"]([^'"]+)['"]"#).unwrap();
            if let Some(caps) = name_re.captures(content) {
                let raw_name = &caps[1];
                let clean_name = if raw_name.contains('.') {
                    raw_name
                        .split('.')
                        .next_back()
                        .unwrap_or(raw_name)
                        .to_lowercase()
                } else {
                    raw_name.to_lowercase()
                };
                self.name = Some(clean_name);
            }

            // Extract minimum meson version
            let meson_ver_re =
                Regex::new(r#"(?i)meson_version\s*:\s*['"]\s*(?:>=)?\s*([^'"]+)['"]"#).unwrap();
            if let Some(caps) = meson_ver_re.captures(content) {
                self.meson_min_version = Some(caps[1].trim().to_string());
            }

            // Extract the project version (`meson_version` can't match: `_` is a word character)
            let version_re = Regex::new(r#"\bversion\s*:\s*['"]([^'"]+)['"]"#).unwrap();
            let project_start = Regex::new(r"\bproject\s*\(").unwrap();
            if let Some(mat) = project_start.find(content)
                && let Some(body) = call_body(&content[mat.end()..])
                && let Some(caps) = version_re.captures(body)
            {
                self.version = Some(caps[1].trim().to_string());
            }

            // Extract license
            let lic_re = Regex::new(r#"(?i)license\s*:\s*['"]([^'"]+)['"]"#).unwrap();
            if let Some(caps) = lic_re.captures(content) {
                self.license = Some(caps[1].to_string());
            }

            // Extract positional language args after project name, excluding keyword args
            let project_call_re = Regex::new(r"\bproject\s*\(").unwrap();
            if let Some(mat) = project_call_re.find(content)
                && let Some(args_str) = call_body(&content[mat.end()..])
            {
                let string_re = Regex::new(r#"['"]([^'"]+)['"]"#).unwrap();

                let mut positional: Vec<String> = Vec::new();
                for string_mat in string_re.find_iter(args_str) {
                    let prefix = args_str[..string_mat.start()].trim_end();
                    if prefix.ends_with(':') {
                        continue;
                    }
                    let val = string_mat
                        .as_str()
                        .trim_matches('\'')
                        .trim_matches('"')
                        .trim();
                    positional.push(val.to_string());
                }

                if positional.len() > 1 {
                    self.languages = positional[1..]
                        .iter()
                        .filter(|s| {
                            !s.chars().any(|c| c.is_ascii_digit())
                                && COMPILED_LANGUAGES.contains(&s.to_lowercase().as_str())
                        })
                        .cloned()
                        .collect();
                } else {
                    self.languages.clear();
                }
            }
        }

        // add_languages() calls (any meson.build, not just the root)
        let add_lang_re = Regex::new(r"\badd_languages\s*\(").unwrap();
        let string_re = Regex::new(r#"['"]([^'"]+)['"]"#).unwrap();
        for mat in add_lang_re.find_iter(content) {
            if let Some(args) = call_body(&content[mat.end()..]) {
                for s in string_re.find_iter(args) {
                    if args[..s.start()].trim_end().ends_with(':') {
                        continue; // keyword value, not a language
                    }
                    let lang = s
                        .as_str()
                        .trim_matches(|c| c == '\'' || c == '"')
                        .to_lowercase();
                    if !lang.chars().any(|c| c.is_ascii_digit())
                        && COMPILED_LANGUAGES.contains(&lang.as_str())
                    {
                        push_unique(&mut self.languages, &lang);
                    }
                }
            }
        }

        self.detect_pkgdata_dir(content);
        self.detect_gettext(content);

        // --- Extract Executables & Custom Targets ---

        // 1. Native executables
        let exe_re = Regex::new(r#"(?s)executable\s*\(\s*['"]([^'"]+)['"]"#).unwrap();
        for cap in exe_re.captures_iter(content) {
            let exe_name = cap[1].to_string();

            if let Some(mat) = cap.get(0) {
                let start = mat.start();
                let sample = &content[start..content.len().min(start + 500)];

                let is_explicit_no_install = sample.contains("install : false")
                    || sample.contains("install: false")
                    || sample.contains("build_by_default : false");

                if !is_explicit_no_install {
                    self.installed_executables.insert(exe_name);
                }
            }
        }

        // 2. Custom targets
        let custom_target_re = Regex::new(r"\bcustom_target\s*\(").unwrap();
        let custom_output_re = Regex::new(
            r#"output\s*:\s*(?:\[\s*)?['"]([^'"]+)['"](?:\s*\.\s*format\s*\(([^)]*)\))?"#,
        )
        .unwrap();
        let bindir_re = Regex::new(r"install_dir\s*:[^,\n]*bindir").unwrap();

        for mat in custom_target_re.find_iter(content) {
            let Some(block) = call_body(&content[mat.end()..]) else {
                continue;
            };

            let is_installed = block.contains("install : true")
                || block.contains("install: true")
                || block.contains("install_dir");

            if is_installed && let Some(out_cap) = custom_output_re.captures(block) {
                let format_args = out_cap.get(2).map(|m| m.as_str()).unwrap_or("");
                let out_name = Self::normalize_meson_output_expr(&out_cap[1], format_args);

                if out_name != "@OUTPUT@" && bindir_re.is_match(block) {
                    self.installed_executables.insert(out_name.clone());
                }
                self.record_installed_output(block, &out_name);
            }
        }

        // 3. Configured / merged files (configure_file, i18n.merge_file, install_data)
        let config_re = Regex::new(r"\b(?:configure_file|i18n\.merge_file)\s*\(").unwrap();
        let output_expr_re =
            Regex::new(r#"output\s*:\s*['"]([^'"]+)['"](?:\s*\.\s*format\s*\(([^)]*)\))?"#)
                .unwrap();
        let assign_prefix_re = Regex::new(r"([A-Za-z_]\w*)\s*=\s*$").unwrap();

        let mut configured_vars: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();

        for mat in config_re.find_iter(content) {
            let Some(block) = call_body(&content[mat.end()..]) else {
                continue;
            };
            let Some(out_cap) = output_expr_re.captures(block) else {
                continue;
            };

            let raw_out = out_cap[1].trim();
            let format_args = out_cap.get(2).map(|m| m.as_str()).unwrap_or("");
            let normalized = Self::normalize_meson_output_expr(raw_out, format_args);

            let is_installed = block.contains("install : true")
                || block.contains("install: true")
                || block.contains("install_dir");

            if is_installed {
                self.record_installed_output(block, &normalized);
            }

            if let Some(var_cap) = assign_prefix_re.captures(&content[..mat.start()]) {
                configured_vars.insert(var_cap[1].to_string(), normalized);
            }
        }

        // Check if binary is non-executable
        if Self::has_non_executable_bindir_file(content) {
            self.has_non_exec_binary = true;
        }

        // Handle `install_data(var_name, install_dir: ...)` for variables from configure_file/merge_file
        let install_data_re = Regex::new(r"\binstall_data\s*\(").unwrap();
        let first_arg_re = Regex::new(r"^\s*([A-Za-z_]\w*)").unwrap();
        for mat in install_data_re.find_iter(content) {
            let Some(block) = call_body(&content[mat.end()..]) else {
                continue;
            };
            if !block.contains("install_dir") {
                continue;
            }
            if let Some(arg_cap) = first_arg_re.captures(block)
                && let Some(out_name) = configured_vars.get(&arg_cap[1])
            {
                self.record_installed_output(block, out_name);
            }
        }

        // Extract subdirs
        let subdir_re = Regex::new(r#"(?i)subdir\s*\(\s*['"]([^'"]+)['"]\s*\)"#).unwrap();
        for cap in subdir_re.captures_iter(content) {
            let sub = cap[1].trim().to_string();
            if !self.modules.subdirs.contains(&sub) {
                self.modules.subdirs.push(sub);
            }
        }

        // Runtime Python checks
        let has_python_import =
            content.contains("import('python')") || content.contains("import('python3')");
        let has_python_dep =
            content.contains("dependency('python") || content.contains("dependency('python3");
        let has_python_inst = content.contains("python.find_installation");

        if has_python_import || has_python_dep || has_python_inst {
            self.is_python_app = true;
        }

        // Build-time Python
        let has_python_script = content
            .lines()
            .map(|line| line.split('#').next().unwrap_or(""))
            .any(|line| {
                (line.contains(".py'") || line.contains(".py\""))
                    && (line.contains("find_program")
                        || line.contains("custom_target")
                        || line.contains("run_command")
                        || line.contains("post_install"))
            });

        if has_python_script || content.contains("find_program('python3')") {
            self.needs_python_build_tool = true;
        }

        // GJS detection
        let has_gjs_prog =
            content.contains("find_program('gjs'") || content.contains("find_program(\"gjs\"");
        let has_gjs_imports = content.contains("imports.gi")
            || content.contains("gi://Gtk")
            || content.contains("gi://Adw");

        if has_gjs_prog || has_gjs_imports {
            self.is_gjs_app = true;
        }

        // Ruby detection
        if content.contains("find_program('ruby'") || content.contains("find_program(\"ruby\"") {
            self.is_ruby_app = true;
        }

        // Imported modules
        let import_re = Regex::new(r#"(?i)\w+\s*=\s*import\s*\(\s*['"]([^'"]+)['"]\s*\)"#).unwrap();
        for cap in import_re.captures_iter(content) {
            match cap[1].to_lowercase().as_str() {
                "i18n" => self.modules.has_i18n = true,
                "gnome" => self.modules.has_gnome = true,
                "python" | "python3" => {
                    self.is_python_app = true;
                    self.needs_python_build_tool = true;
                }
                _ => {}
            }
        }

        // Pkgconfig dependencies
        let dep_re = Regex::new(
            r#"(?i)dependency\s*\(\s*['"]([^'"]+)['"](?:\s*,\s*version\s*:\s*['"]\s*(?:>=)?\s*([^'"]+)['"])?"#,
        )
        .unwrap();

        for cap in dep_re.captures_iter(content) {
            let dep_name = &cap[1];

            let dep_str = if let Some(ver) = cap.get(2) {
                format!("pkgconfig({}) >= {}", dep_name, ver.as_str().trim())
            } else {
                format!("pkgconfig({})", dep_name)
            };
            self.pkgconfig_deps.insert(dep_str);
        }

        // find_program requirements
        let prog_re = Regex::new(r#"(?i)find_program\s*\(\s*['"]([^'"]+)['"]"#).unwrap();
        for cap in prog_re.captures_iter(content) {
            let prog_name = &cap[1];

            let is_script = prog_name.ends_with(".py")
                || prog_name.ends_with(".sh")
                || prog_name.ends_with(".pl")
                || prog_name.ends_with(".rb");

            if !prog_name.contains('/')
                && !prog_name.starts_with('.')
                && !prog_name.starts_with("python")
                && !is_script
            {
                self.required_tools.insert(prog_name.to_string());
            }
        }

        // Check blueprint compiler
        if content.contains("blueprint-compiler") {
            self.modules.has_blueprint = true;
        }

        // Check GNOME Yelp help docs (e.g., help/meson.build)
        if content.contains("gnome.yelp(") || content.contains("gnome.yelp (") {
            self.modules.has_gnome_help = true;
            self.modules.has_gnome = true;
        }

        self.update_gnome_flag(Self::has_gi_signal(content));

        // AppStream validation tools in Meson files (e.g., data/meson.build)
        if content.contains("appstreamcli") {
            self.has_appstreamcli = true;
        }
        if content.contains("appstream-util") {
            self.has_appstream_util = true;
        }

        let lower_content = content.to_lowercase();
        if lower_content.contains("test(") {
            if content.contains("desktop-file-validate")
                || lower_content.contains("validate desktop")
            {
                self.tests_desktop_file = true;
            }
            if self.has_appstreamcli
                || self.has_appstream_util
                || lower_content.contains("validate appstream")
                || lower_content.contains("validate-appdata")
            {
                self.tests_appstream_file = true;
            }
            if content.contains("glib-compile-schemas") || lower_content.contains("validate schema")
            {
                self.tests_schema_file = true;
            }
        }

        // Parse gnome.post_install options
        if self.modules.has_gnome {
            let post_install_re = Regex::new(r"(?s)gnome\.post_install\s*\((.*?)\)").unwrap();
            if let Some(caps) = post_install_re.captures(content) {
                let block = &caps[1];
                let bool_arg = |key: &str| {
                    Regex::new(&format!(r#"{}\s*:\s*(true|false)"#, key))
                        .ok()
                        .and_then(|re| re.captures(block))
                        .map(|c| &c[1] == "true")
                        .unwrap_or(false)
                };

                self.modules.gnome_post_install = GnomePostInstall {
                    glib_compile_schemas: bool_arg("glib_compile_schemas"),
                    gtk_update_icon_cache: bool_arg("gtk_update_icon_cache"),
                    update_desktop_database: bool_arg("update_desktop_database"),
                };
            }
        }
    }

    /// Returns true if the translation directory has `.po` catalogs and a non-empty `LINGUAS`.
    fn has_compiled_translations(&self, workspace_path: &Path, po_dir: Option<&Path>) -> bool {
        let resolved_dir = match po_dir {
            Some(dir) => dir.to_path_buf(),
            None if workspace_path.join("po").is_dir() => workspace_path.join("po"),
            None if self.has_subdir("po-body") && workspace_path.join("po-body").is_dir() => {
                workspace_path.join("po-body")
            }
            None => return false,
        };

        if !resolved_dir.is_dir() {
            return false;
        }

        if utils::find_matching_files(&resolved_dir, &[".po"]).is_empty() {
            return false;
        }

        let Ok(content) = fs::read_to_string(resolved_dir.join("LINGUAS")) else {
            return false;
        };

        content.lines().any(|line| {
            let without_comment = line.split('#').next().unwrap_or("");
            !without_comment.trim().is_empty()
        })
    }

    /// Returns true if an installed `configure_file()` targeting `bindir` lacks world-executable mode.
    fn has_non_executable_bindir_file(content: &str) -> bool {
        let cleaned = strip_comments(content);
        let call_re = Regex::new(r"\bconfigure_file\s*\(").unwrap();
        let install_re = Regex::new(r"\binstall\s*:\s*true\b").unwrap();

        for mat in call_re.find_iter(&cleaned) {
            let Some(block) = call_body(&cleaned[mat.end()..]) else {
                continue;
            };

            let targets_bindir = block.contains("bindir");
            let is_installed = install_re.is_match(block);

            if !targets_bindir || !is_installed {
                continue;
            }

            if let Some(mode_pos) = block.find("install_mode") {
                let after = &block[mode_pos..];
                let is_world_exec = after.contains("rwxr-xr-x") || after.contains("r-xr-xr-x");
                if !is_world_exec {
                    return true;
                }
            } else {
                return true;
            }
        }
        false
    }

    /// Records the app's directory under datadir, as a spec macro.
    fn detect_pkgdata_dir(&mut self, content: &str) {
        if self.pkgdata_dir.is_some() {
            return;
        }

        let re = Regex::new(
            r#"(?:get_option\(\s*['"]datadir['"]\s*\)|\bdatadir\b)\s*[/,]\s*(?:(meson\.project_name\(\))|['"]([^'"]+)['"]|([A-Za-z_]\w*))"#,
        )
        .unwrap();
        let project_name = self.name.as_deref().unwrap_or_default();

        let found = re.captures_iter(content).find_map(|cap| {
            if cap.get(1).is_some() {
                return Some("%{name}");
            }
            if let Some(lit) = cap.get(2) {
                // Skips applications, metainfo, icons, etc.
                return lit
                    .as_str()
                    .eq_ignore_ascii_case(project_name)
                    .then_some("%{name}");
            }
            let var = cap[3].to_lowercase();
            if var.contains("app_id") || var.contains("application_id") {
                Some("%{app_id}")
            } else if var.contains("project_name") || var.contains("package_name") {
                Some("%{name}")
            } else {
                None
            }
        });

        self.pkgdata_dir = found.map(str::to_string);
    }

    /// Records the `i18n.gettext()` domain argument and any simple variable assignments.
    fn detect_gettext(&mut self, content: &str) {
        let assign_re = Regex::new(
            r#"(?m)^\s*([A-Za-z_]\w*)\s*=\s*(meson\.project_name\(\)|'[^']*'|"[^"]*"|[A-Za-z_]\w*)\s*(?:#.*)?$"#,
        )
        .unwrap();
        for cap in assign_re.captures_iter(content) {
            self.string_vars
                .entry(cap[1].to_string())
                .or_insert_with(|| cap[2].to_string());
        }

        if self.gettext_arg.is_some() {
            return;
        }
        let call_re = Regex::new(r"\bi18n\.gettext\s*\(").unwrap();
        let arg_re =
            Regex::new(r#"^\s*(meson\.project_name\(\)|'[^']*'|"[^"]*"|[A-Za-z_]\w*)"#).unwrap();
        if let Some(mat) = call_re.find(content)
            && let Some(body) = call_body(&content[mat.end()..])
            && let Some(cap) = arg_re.captures(body)
        {
            self.gettext_arg = Some(cap[1].to_string());
        }
    }

    /// The gettext domain, with `__MESON_NAME__` / `__APP_ID__` placeholders where it refers
    /// to the project name or app id. `None` if there is no `i18n.gettext()` or it can't be traced.
    pub fn gettext_domain(&self) -> Option<String> {
        let mut expr = self.gettext_arg.clone()?;
        // Follow `a = b` chains (bounded, so cycles can't hang).
        for _ in 0..8 {
            if expr == "meson.project_name()" {
                return Some("__MESON_NAME__".to_string());
            }
            if let Some(lit) = expr
                .strip_prefix('\'')
                .and_then(|e| e.strip_suffix('\''))
                .or_else(|| expr.strip_prefix('"').and_then(|e| e.strip_suffix('"')))
            {
                return Some(lit.to_string());
            }
            if let Some(next) = self.string_vars.get(&expr) {
                expr = next.clone();
                continue;
            }
            let lower = expr.to_lowercase();
            if lower.contains("app_id") || lower.contains("application_id") {
                return Some("__APP_ID__".to_string());
            }
            return None;
        }
        None
    }

    fn normalize_meson_output_expr(raw_output: &str, format_args: &str) -> String {
        let mut out = raw_output.trim().to_string();

        let args: Vec<&str> = if format_args.trim().is_empty() {
            Vec::new()
        } else {
            format_args.split(',').map(|a| a.trim()).collect()
        };

        for (idx, arg) in args.iter().enumerate() {
            let token = if arg.contains("app_id") {
                "__APP_ID__"
            } else if arg.contains("project_name") {
                "__MESON_NAME__"
            } else {
                continue;
            };
            out = out.replace(&format!("@{idx}@"), token);
        }

        if out.contains("@0@") {
            out = out.replace("@0@", "__APP_ID__");
        }

        out
    }

    fn record_installed_output(&mut self, block: &str, output_name: &str) {
        let lower_block = block.to_lowercase();

        if let Some(stem) = output_name.strip_suffix(".desktop") {
            push_unique(&mut self.installed_outputs.desktop_stems, stem);
        } else if let Some(stem) = output_name.strip_suffix(".metainfo.xml") {
            push_unique(&mut self.installed_outputs.metainfo_stems, stem);
        } else if let Some(stem) = output_name.strip_suffix(".appdata.xml") {
            push_unique(&mut self.installed_outputs.appdata_stems, stem);
        } else if let Some(stem) = output_name.strip_suffix(".gschema.xml") {
            push_unique(&mut self.installed_outputs.gschema_stems, stem);
        } else if let Some(stem) = output_name.strip_suffix(".service") {
            if lower_block.contains("dbus-1") || lower_block.contains("dbus-services") {
                push_unique(&mut self.installed_outputs.dbus_service_stems, stem);
            }
        } else if output_name.to_lowercase().ends_with(".mime.xml") {
            push_unique(&mut self.installed_outputs.mime_files, output_name);
        }
    }

    fn extract_license_from_metainfo(workspace_path: &Path) -> Option<String> {
        let re = Regex::new(r"<project_license>(.*?)</project_license>").ok()?;
        let files = utils::find_matching_files(workspace_path, &["metainfo.xml", "appdata.xml"]);

        for path in files {
            if let Ok(content) = fs::read_to_string(path)
                && let Some(caps) = re.captures(&content)
            {
                let lic = caps[1].trim().to_string();
                if !lic.is_empty() {
                    return Some(lic);
                }
            }
        }
        None
    }

    fn detect_cargo_toml(workspace_path: &Path) -> bool {
        if workspace_path.join("Cargo.toml").exists()
            || workspace_path.join("src/Cargo.toml").exists()
        {
            return true;
        }

        let subprojects_dir = workspace_path.join("subprojects");
        if subprojects_dir.is_dir()
            && let Ok(entries) = fs::read_dir(subprojects_dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && path.join("Cargo.toml").exists() {
                    return true;
                }
            }
        }

        false
    }

    fn find_cargo_manifest(workspace_path: &Path) -> Option<PathBuf> {
        [
            workspace_path.join("Cargo.toml"),
            workspace_path.join("src/Cargo.toml"),
        ]
        .into_iter()
        .find(|candidate| candidate.is_file())
    }

    fn normalize_project_name(raw_name: &str) -> String {
        let trimmed = raw_name.trim();
        let stem = trimmed.split('.').next_back().unwrap_or(trimmed);
        stem.to_lowercase()
    }

    fn parse_cargo_package_metadata(
        cargo_content: &str,
    ) -> (Option<String>, Option<String>, Option<String>) {
        let mut in_package = false;
        let mut name = None;
        let mut version = None;
        let mut license = None;

        let key_val_re =
            Regex::new(r#"^\s*(name|version|license)\s*=\s*['"]([^'"]+)['"]"#).unwrap();

        for line in cargo_content.lines() {
            let trimmed = line.split('#').next().unwrap_or("").trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                in_package = trimmed == "[package]";
                continue;
            }
            if !in_package {
                continue;
            }
            if let Some(caps) = key_val_re.captures(trimmed) {
                let val = caps[2].trim().to_string();
                match &caps[1] {
                    "name" if name.is_none() => name = Some(val),
                    "version" if version.is_none() => version = Some(val),
                    "license" if license.is_none() => license = Some(val),
                    _ => {}
                }
            }
        }

        (name, version, license)
    }

    fn detect_gemspec(workspace_path: &Path) -> bool {
        fs::read_dir(workspace_path)
            .map(|entries| {
                entries
                    .flatten()
                    .any(|e| e.path().extension().is_some_and(|ext| ext == "gemspec"))
            })
            .unwrap_or(false)
    }

    fn has_gi_signal(content: &str) -> bool {
        content.contains("import gi")
            || content.contains("from gi.repository")
            || content.contains("gi.require_version(\"Gtk\"")
            || content.contains("gi.require_version('Gtk'")
            || content.contains("gi.require_version(\"Adw\"")
            || content.contains("gi.require_version('Adw'")
            || content.contains("imports.gi")
            || content.contains("gi://Gtk")
            || content.contains("gi://Adw")
    }

    fn update_gnome_flag(&mut self, has_gi: bool) {
        let has_gtk4_or_adw_dep = self.pkgconfig_deps.iter().any(|dep| {
            dep.starts_with("pkgconfig(gtk4)") || dep.starts_with("pkgconfig(libadwaita-1)")
        });

        if has_gi || has_gtk4_or_adw_dep || self.modules.has_blueprint {
            self.modules.has_gnome = true;
        }
    }

    pub fn has_subdir(&self, name: &str) -> bool {
        self.modules
            .subdirs
            .iter()
            .any(|s| s.eq_ignore_ascii_case(name))
    }

    pub fn has_po_subdir(&self) -> bool {
        self.has_subdir("po") || self.has_subdir("po-body")
    }

    pub fn is_rust_project(&self) -> bool {
        self.has_cargo_toml
            || self
                .languages
                .iter()
                .any(|lang| lang.eq_ignore_ascii_case("rust"))
    }

    pub fn is_noarch(&self) -> bool {
        !self.is_rust_project()
            && !self
                .languages
                .iter()
                .any(|lang| COMPILED_LANGUAGES.contains(&lang.to_lowercase().as_str()))
    }
}

/// Removes `#` comments from Meson source, leaving `#` inside strings alone.
fn strip_comments(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for line in content.lines() {
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut end = line.len();
        for (i, c) in line.char_indices() {
            if let Some(q) = quote {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            } else if c == '\'' || c == '"' {
                quote = Some(c);
            } else if c == '#' {
                end = i;
                break;
            }
        }
        out.push_str(&line[..end]);
        out.push('\n');
    }
    out
}

/// Splits call arguments on top-level commas (ignoring commas in strings, lists and calls).
fn split_top_level(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut escaped, mut start) = (0usize, None::<u8>, false, 0usize);
    for (i, b) in body.bytes().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'"' => quote = Some(b),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(body[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(body[start..].trim());
    parts.retain(|p| !p.is_empty());
    parts
}

/// Strips one pair of surrounding quotes from a simple string literal; otherwise returns
/// the expression with whitespace collapsed (`[]`, `'a' + 'b'`, `true`, ...).
fn unquote(value: &str) -> String {
    let value = value.trim();
    if let Some(first) = value.chars().next()
        && (first == '\'' || first == '"')
        && value.len() >= 2
        && value.ends_with(first)
        && !value[1..value.len() - 1].contains(first)
    {
        return value[1..value.len() - 1].to_string();
    }
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Returns the text up to the `)` that closes an already-opened call,
/// ignoring parentheses inside strings and comments.
fn call_body(rest: &str) -> Option<&str> {
    let (mut depth, mut quote, mut escaped, mut comment) = (1usize, None::<u8>, false, false);
    for (i, b) in rest.bytes().enumerate() {
        if comment {
            comment = b != b'\n';
            continue;
        }
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'"' => quote = Some(b),
            b'#' => comment = true,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[..i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if !trimmed.is_empty() && !list.iter().any(|existing| existing == trimmed) {
        list.push(trimmed.to_string());
    }
}
