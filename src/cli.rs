// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Result, bail};
use clap::Parser;
use std::ffi::OsString;
use std::path::PathBuf;

/// A single repository input paired with an optional Git tag override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoTarget {
    pub repo: String,
    pub tag: Option<String>,
}

#[derive(Parser, Debug)]
#[command(
    name = "flatpak2spec",
    author = "Infiniti151",
    version,
    about = "Generates an RPM spec file from a Flatpak application repository"
)]
pub struct Cli {
    /// Path or URL to a Flatpak application repository (repeat or list several to process them in parallel)
    #[arg(short, long, value_name = "PATH_OR_URL", num_args = 1.., required = true)]
    pub repo: Vec<String>,

    /// Git tag to check out for the preceding -r/--repo (instead of detecting the latest release)
    #[arg(short, long, value_name = "TAG")]
    pub tag: Vec<String>,

    /// Maximum number of repositories to process in parallel when more than one is given, capped at repo count (default: CPU count, fallback 4)
    #[arg(short, long, value_name = "N")]
    pub jobs: Option<usize>,

    /// Path or raw URL to a custom RPM macro definitions file (e.g., macros.desktop)
    #[arg(short, long = "macros", value_name = "FILE_OR_URL")]
    pub macros_file: Option<String>,

    /// Bug tracker URL for the BugURL spec field (optional)
    #[arg(short, long, value_name = "URL")]
    pub bug_url: Option<String>,

    /// Packager name for the %changelog section (optional)
    #[arg(short, long, value_name = "PACKAGER")]
    pub packager: Option<String>,

    /// Packager email for the %changelog section (optional)
    #[arg(short, long, value_name = "EMAIL")]
    pub email: Option<String>,

    /// Output file path, or directory when several repositories are given (defaults to stdout)
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// Extra BuildRequires entries (space-separated or repeated, e.g., for Copr or private repos)
    #[arg(short = 'B', long, value_name = "DEP", num_args = 1..)]
    pub build_requires: Vec<String>,

    /// Extra runtime Requires entries (space-separated or repeated, e.g., for Copr or private repos)
    #[arg(short = 'R', long, value_name = "DEP", num_args = 1..)]
    pub requires: Vec<String>,

    /// Verbose output: -v summary and resolved packaging values, -vv adds build details, -vvv adds Meson options
    #[arg(short, long, action = clap::ArgAction::Count)]
    pub verbose: u8,
}

impl Cli {
    /// Resolves packager name with fallback
    pub fn packager_name(&self) -> &str {
        self.packager.as_deref().unwrap_or("Packager")
    }

    /// Resolves packager email with fallback
    pub fn packager_email(&self) -> &str {
        self.email.as_deref().unwrap_or("packager@localhost")
    }

    /// Pairs each `-t`/`--tag` with the immediately preceding `-r`/`--repo`.
    pub fn repo_targets(&self) -> Result<Vec<RepoTarget>> {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();

        let mut targets: Vec<RepoTarget> = Vec::new();
        let mut in_repo_values = false;
        let mut i = 0;

        while i < args.len() {
            let arg = &args[i];

            if arg == "--" {
                break;
            }

            if arg == "-r" || arg == "--repo" {
                in_repo_values = true;
                i += 1;
                if i < args.len() && !args[i].starts_with('-') {
                    targets.push(RepoTarget {
                        repo: args[i].clone(),
                        tag: None,
                    });
                    i += 1;
                }
                continue;
            }

            if let Some(val) = arg.strip_prefix("--repo=") {
                in_repo_values = true;
                targets.push(RepoTarget {
                    repo: val.to_string(),
                    tag: None,
                });
                i += 1;
                continue;
            }

            if arg == "-t" || arg == "--tag" {
                in_repo_values = false;
                i += 1;
                let Some(tag_val) = args.get(i) else {
                    bail!("--tag requires a value");
                };
                let Some(last) = targets.last_mut() else {
                    bail!("--tag ('{}') must follow a -r/--repo argument", tag_val);
                };
                if last.tag.is_some() {
                    bail!(
                        "multiple --tag values provided for repository '{}'",
                        last.repo
                    );
                }
                last.tag = Some(tag_val.clone());
                i += 1;
                continue;
            }

            if let Some(tag_val) = arg.strip_prefix("--tag=") {
                in_repo_values = false;
                let Some(last) = targets.last_mut() else {
                    bail!("--tag ('{}') must follow a -r/--repo argument", tag_val);
                };
                if last.tag.is_some() {
                    bail!(
                        "multiple --tag values provided for repository '{}'",
                        last.repo
                    );
                }
                last.tag = Some(tag_val.to_string());
                i += 1;
                continue;
            }

            if arg.starts_with('-') {
                in_repo_values = false;
                // Skip the value of known value-taking options so it isn't mistaken for a repo
                if matches!(
                    arg.as_str(),
                    "-B" | "--build-requires"
                        | "-R"
                        | "--requires"
                        | "-j"
                        | "--jobs"
                        | "-m"
                        | "--macros"
                        | "-b"
                        | "--bug-url"
                        | "-p"
                        | "--packager"
                        | "-e"
                        | "--email"
                        | "-o"
                        | "--output"
                ) {
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }

            if in_repo_values {
                targets.push(RepoTarget {
                    repo: arg.clone(),
                    tag: None,
                });
            }
            i += 1;
        }

        // Fallback if args were constructed programmatically without matching raw argv
        if targets.is_empty() && !self.repo.is_empty() {
            for (idx, repo) in self.repo.iter().enumerate() {
                targets.push(RepoTarget {
                    repo: repo.clone(),
                    tag: self.tag.get(idx).cloned(),
                });
            }
        }

        Ok(targets)
    }

    /// Checks option combinations that clap can't express.
    pub fn validate(&self) -> Result<()> {
        if self.jobs == Some(0) {
            bail!("--jobs must be at least 1");
        }
        for dep in self.build_requires.iter().chain(self.requires.iter()) {
            if dep.trim().is_empty() {
                bail!("--build-requires and --requires entries must not be empty");
            }
        }
        if self.repo.len() > 1
            && let Some(out) = &self.output
            && (out.is_file() || out.extension().is_some_and(|e| e == "spec"))
        {
            bail!(
                "-o must be a directory when generating specs for several repositories (got '{}')",
                out.display()
            );
        }
        let _ = self.repo_targets()?;
        Ok(())
    }

    /// Resolves where to write the spec:
    /// - No `-o`: `None` (print to stdout).
    /// - `multi` (several repositories): `-o` is always a directory: `<dir>/<default_name>.spec`.
    /// - An existing directory, or a path ending in a separator: `<dir>/<default_name>.spec`.
    /// - Anything else is a file path; `.spec` is appended unless it already ends with it
    ///   (`set_extension` would turn `app-1.8` into `app-1.spec`).
    ///
    /// Nothing is created on disk here; the caller creates parent directories when writing.
    pub fn output_path(&self, default_name: &str, multi: bool) -> Option<PathBuf> {
        let path = self.output.clone()?;

        let is_dir = multi
            || path.is_dir()
            || path
                .to_str()
                .is_some_and(|s| s.ends_with('/') || s.ends_with('\\'));

        if is_dir {
            return Some(path.join(format!("{default_name}.spec")));
        }

        if path.extension().is_some_and(|e| e == "spec") {
            Some(path)
        } else {
            let mut name: OsString = path.into_os_string();
            name.push(".spec");
            Some(PathBuf::from(name))
        }
    }
}
