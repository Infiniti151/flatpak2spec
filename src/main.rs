// SPDX-FileCopyrightText: 2026 Infiniti151
// SPDX-License-Identifier: GPL-3.0-or-later

mod cli;
mod macros;
mod manifest;
mod meson;
mod report;
mod repository;
mod sections;
mod spec;
mod utils;

use anyhow::{Result, anyhow, bail};
use clap::Parser;
use cli::{Cli, RepoTarget};
use macros::MacroMap;
use manifest::FlatpakManifest;
use meson::MesonProject;
use repository::RepoResolver;
use spec::SpecGenerator;
use std::collections::HashMap;
use std::fs;
use std::io::IsTerminal;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use utils::{print_error, print_info, print_success};

#[derive(Debug, Default, Clone, Copy)]
struct Timing {
    workspace: Duration,
    processing: Duration,
}

fn add_duration(target: &AtomicU64, duration: Duration) {
    let nanos = duration.as_nanos().min(u64::MAX as u128) as u64;
    target.fetch_add(nanos, Ordering::Relaxed);
}

fn main() {
    if let Err(err) = run() {
        print_error(&format!("{:#}", err));
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    cli.validate()?;
    let started = Instant::now();

    // Blank line between the command and output (skipped when stdout is redirected)
    if std::io::stdout().is_terminal() {
        println!();
    }

    let raw_targets = cli.repo_targets()?;
    let repos = unique_repos(&raw_targets)?;

    // Custom macros are loaded once and shared by every job
    let custom_macros = match cli.macros_file.as_deref() {
        Some(source) => {
            print_info(&format!("🧩 Loading custom macros from {}...", source));
            Some(MacroMap::from_source(source)?)
        }
        None => None,
    };

    // A single repository runs inline; several run in parallel
    let mut timing = Timing::default();
    let result = match repos.as_slice() {
        [target] => process_repo(target, &cli, custom_macros.as_ref(), false).map(|t| {
            timing = t;
        }),
        _ => run_parallel(&repos, &cli, custom_macros.as_ref(), &mut timing),
    };

    let suffix = if repos.len() > 1 { " cumulative" } else { "" };
    print_info(&format!(
        "\n⏱️  Total time: {} ({} workspace, {} processing{suffix})",
        format_duration(started.elapsed()),
        format_duration(timing.workspace),
        format_duration(timing.processing),
    ));
    result
}

/// Formats a duration for humans: `850 ms`, `3.8 s`, `1m 12s`.
fn format_duration(duration: Duration) -> String {
    let secs = duration.as_secs_f64();
    if secs < 1.0 {
        format!("{} ms", duration.as_millis())
    } else if secs < 59.95 {
        format!("{secs:.1} s")
    } else {
        let total = secs.round() as u64;
        format!("{}m {}s", total / 60, total % 60)
    }
}

/// Removes duplicate inputs and rejects different repositories that would share a workspace
/// directory (`<tmp>/flatpak2spec_workspace/<repo-name>`), since parallel jobs would clash.
fn unique_repos(inputs: &[RepoTarget]) -> Result<Vec<RepoTarget>> {
    let is_url =
        |s: &str| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("git@");
    let normalize = |s: &str| s.trim_end_matches('/').trim_end_matches(".git").to_string();

    let mut repos: Vec<RepoTarget> = Vec::new();
    let mut workspace_owner: HashMap<String, String> = HashMap::new();

    for target in inputs {
        let norm = normalize(&target.repo);
        if let Some(existing) = repos.iter().find(|r| normalize(&r.repo) == norm) {
            if existing.tag != target.tag {
                bail!(
                    "'{}' was provided multiple times with different tags ({:?} vs {:?});                      process different tags in separate runs",
                    target.repo,
                    existing.tag,
                    target.tag
                );
            }
            continue;
        }
        if is_url(&target.repo) {
            let name = RepoResolver::extract_repo_name(Path::new(&target.repo), &target.repo);
            if let Some(other) = workspace_owner.get(&name) {
                bail!(
                    "'{}' and '{}' would use the same workspace directory ('{}');                      process them in separate runs",
                    other,
                    target.repo,
                    name
                );
            }
            workspace_owner.insert(name, target.repo.clone());
        }
        repos.push(target.clone());
    }
    Ok(repos)
}

/// Processes several repositories at once with a small pool of worker threads.
/// Each job's output is captured and printed as one block when the job finishes.
fn run_parallel(
    repos: &[RepoTarget],
    cli: &Cli,
    macros: Option<&MacroMap>,
    timing: &mut Timing,
) -> Result<()> {
    let total = repos.len();
    let workers = cli
        .jobs
        .unwrap_or_else(|| {
            thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
        })
        .clamp(1, total);

    print_info(&format!(
        "🚀 Processing {total} repositories ({workers} at a time)"
    ));

    let spinner = utils::start_spinner(&format!("Processing 0/{total} (0 active)..."));
    let next = AtomicUsize::new(0);
    let active = AtomicUsize::new(0);
    let workspace_nanos = AtomicU64::new(0);
    let processing_nanos = AtomicU64::new(0);
    // Guards the output so job blocks never interleave: (finished count, failed repos)
    let state: Mutex<(usize, Vec<String>)> = Mutex::new((0, Vec::new()));

    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, Ordering::SeqCst);
                    let Some(target) = repos.get(idx) else { break };
                    let label = match &target.tag {
                        Some(tag) => format!("{} @ {}", target.repo, tag),
                        None => target.repo.clone(),
                    };

                    let running = active.fetch_add(1, Ordering::SeqCst) + 1;
                    let done_now = state.lock().unwrap_or_else(|e| e.into_inner()).0;
                    spinner.set_message(format!(
                        "Processing {done_now}/{total} ({running} active)..."
                    ));

                    utils::start_capture();
                    let result =
                        catch_unwind(AssertUnwindSafe(|| process_repo(target, cli, macros, true)))
                            .unwrap_or_else(|_| {
                                Err(anyhow!("internal error while processing {label}"))
                            });
                    let remaining = active.fetch_sub(1, Ordering::SeqCst) - 1;

                    match &result {
                        Ok(job_timing) => {
                            add_duration(&workspace_nanos, job_timing.workspace);
                            add_duration(&processing_nanos, job_timing.processing);
                        }
                        Err(err) => {
                            print_error(&format!("{:#}", err));
                        }
                    }
                    let lines = utils::take_capture();

                    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                    state.0 += 1;
                    let completed = state.0;
                    let failed_ref = &mut state.1;

                    // Header and job output are printed together, above the spinner
                    let mut block = vec![(
                        utils::Stream::Out,
                        format!("\n━━━━━━ [{completed}/{total}] {label} ━━━━━━"),
                    )];
                    block.extend(lines);
                    utils::replay(block);
                    spinner.set_message(format!(
                        "Processing {completed}/{total} ({remaining} active)..."
                    ));

                    if result.is_err() {
                        failed_ref.push(label);
                    }
                }
            });
        }
    });

    drop(spinner);

    timing.workspace += Duration::from_nanos(workspace_nanos.load(Ordering::Relaxed));
    timing.processing += Duration::from_nanos(processing_nanos.load(Ordering::Relaxed));

    let (_, failed) = state.into_inner().unwrap_or_else(|e| e.into_inner());
    if failed.is_empty() {
        print_success(&format!("\n✅ All {total} repositories processed"));
        Ok(())
    } else {
        bail!(
            "{} of {} repositories failed: {}",
            failed.len(),
            total,
            failed.join(", ")
        )
    }
}

fn process_repo(
    target: &RepoTarget,
    cli: &Cli,
    custom_macros: Option<&MacroMap>,
    multi: bool,
) -> Result<Timing> {
    let mut timing = Timing::default();

    // 1. Prepare Workspace
    match &target.tag {
        Some(tag) => print_info(&format!(
            "📁 Preparing workspace for {} (tag: {})...",
            target.repo, tag
        )),
        None => print_info(&format!("📁 Preparing workspace for {}...", target.repo)),
    }
    let prep_started = Instant::now();
    let workspace = RepoResolver::prepare_workspace(&target.repo, target.tag.as_deref())?;
    timing.workspace = prep_started.elapsed();
    print_info(&format!("🧰 Workspace ready at: {}", workspace.display()));

    let proc_started = Instant::now();

    // 2. Load Manifest & Meson Metadata
    print_info("📄 Loading and validating Flatpak manifest...");
    let manifest = FlatpakManifest::load_from_workspace(&workspace)?;

    print_info("⚙️  Parsing Meson build configuration...");
    let meson_proj = MesonProject::parse_from_workspace(&workspace)?;

    if cli.verbose > 0 {
        report::print_metadata(cli.verbose, &workspace, &manifest, &meson_proj);
    }

    // 3. Generate Complete Spec Content
    print_info("\n🛠️  Generating RPM spec file...");
    let spec_content = SpecGenerator::generate(
        &manifest,
        &meson_proj,
        &workspace,
        cli,
        custom_macros,
        target.tag.as_deref(),
    );

    // 4. Output Handling (Write to file or stdout)
    let app_name = meson_proj.name.clone().unwrap_or_else(|| {
        manifest
            .get_app_id()
            .and_then(|id| id.split('.').next_back())
            .unwrap_or("app")
            .to_string()
    });

    match cli.output_path(&app_name, multi) {
        Some(out_path) => {
            if let Some(parent) = out_path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)?;
            }
            fs::write(&out_path, &spec_content)?;
            print_success(&format!(
                "\n✅ Successfully wrote spec file to: {}",
                out_path.display()
            ));
        }
        None => {
            print_success("\n====================== GENERATED SPEC ======================");
            print_success(&spec_content);
            print_success("============================================================");
        }
    }

    timing.processing = proc_started.elapsed();
    Ok(timing)
}
