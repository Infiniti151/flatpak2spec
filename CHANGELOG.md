# Changelog

## [0.5.1] - 2026-12-25

### 🚀 Features
- (**appstream**) Add detection for AppStream validation tool (`appstreamcli`/`appstream-util`) to add the correct `BuildRequires` dependency (`appstream`/`libappstream-glib`)- (**changelog**) Improve changelog extraction by adding `appdata.xml` and forge release notes as secondary sources in addition to `metainfo.xml`- (**cli**) Make `-r`/`--repo` CLI flag multi-arg to enable processing of multiple repos in parallel- (**cli**) Add `-B`/`--build-requires` CLI flag to add external `BuildRequires`- (**cli**) Add `-R`/`--requires` CLI flag to add external `Requires`- (**cli**) Add `-t`/`--tag` CLI flag to enable checking out a particular tag for local/remote repo- (**cli**) Add `-j`/`--job` CLI flag to control the number of parallel jobs for multiple repos- (**cli**) Add `-m`/`--macros` CLI flag to use custom macros from a local/remote macros file- (**completions**) Add completions for bash, fish, and zsh- (**deps**) Add devel to pkgconfig dependency translation with exceptions for `python3-devel` and `ruby-devel`- (**gjs**) Add GJS project detection- (**gnome**) Add detection for GNOME help pages (`--with-gnome`)- (**meson**) Add `cargo.toml` (if present) as a secondary source for `Name`, `Version`, and `License` in case meson uses dynamic `project()` arguments- (**meson**) Add detection for non-executable binary in meson and automatic `sed` fix in `%install`- (**meson**) Add automatic compiler injection in `BuildRequires` for remaining meson langs (`objc`, `objcpp`, `fortran`, `d`, `cython`, `swift`, `cs`, and `nasm`)- (**meson**) Add automatic notes generation for meson `cuda` and `masm` langs as Fedora doesn't provide a compiler for those in the standard repos- (**mime**) Add detection for MIME files- (**output**) Add timed output to get the workspace and spec processing time- (**python**) Improve Python project detection- (**ruby**) Add detection for Ruby and RubyGems projects- (**ruby**) Add detection for Ruby extensions made with GCC, G++, or Cargo/rustc- (**spec**) Add GJS and Ruby to `noarch` detection- (**spec**) Add `%conf` section directive to handle build configurations- (**verbose**) Add three levels of verbose output (`-v`: Project Summary and Resolved Packaging Values, `-vv`: Build Details, `-vvv`: Meson Options)- (**warnings**) Add warning messages

### 🐛 Bug Fixes
- (**check**) Improve check for `gschema.xml` in `%check`- (**check**) Only add tests for desktop, gschema, and appstream files if they don't exist in meson- (**codeberg**) Improve URL handling for Codeberg to prevent `%forgesetup` errors caused by title case repo names- (**detect**) Improve check for datadir- (**detect**) Add check for `appdata.xml`- (**errors**) Improve error handling- (**gettext**) Improve `%find_lang` `gettext` domain detection (either name or app_id)- (**git**) Avoid false positive git submodule detection in projects which use it only for `blueprint-compiler` which is already available in `BuildRequires`- (**git**) Improve git configuration which now avoids interactive credential prompts, uses configured credential helpers, and always prints in English which enables spec generation for private repos- (**meson**) Prevent `Name` from not being lowercase when meson uses dynamic `project()` arguments- (**python**) Avoid Python project false positives caused by Python scripts in non-src folders like build-aux- (**rpm**) Replace `%forgesetup` with `%forgeautosetup -p1` as it handles automatic patching- (**rust**) Remove automatic dependency injection (`gtk4-devel`, `pango-devel`, etc.) for Rust projects as RPM automatic dependency generator already detects those

### 🚜 Refactoring
- (**http**) Replace `curl` with `ureq` for HTTP requests

### 🎨 Styling & Formatting
- (**output**) Add emojis to terminal output to distinguish each step clearly

### 📚 Documentation
- (**readme**) Update usage block and add examples for verbose output and custom macros

### 📦 Build System


### ⚙️ Continuous Integration
- (**deps**) Bump the github-actions-dependencies group with 2 updates- (**deps**) Bump the github-actions-dependencies group across 1 directory with 4 updates- (**deps**) Bump dtolnay/rust-toolchain- (**deps**) Bump softprops/action-gh-release- (**pr-checks**) Add workflow to run REUSE and Clippy lint for PRs- (**release**) Move env vars to job level and shift release tag to autocommit

### 🛠️ Dependencies

- (**deps**) Bump clap from 4.6.6 to 4.6.7 in the app-dependencies group
- (**deps**) Bump serde_json
- (**deps**) Bump roxmltree
- (**deps**) Bump the app-dependencies group with 2 updates
- (**deps**) Bump the app-dependencies group with 3 updates
- (**deps**) Update Cargo dependencies

### 🧹 Chores
- (**changelog**) Use commit_groups to preserve parser order- (**changelog**) Skip uncategorized commits- (**changelog**) Only keep the latest message for a dependency update- (**release**) Fix cargo command in release workflow and update changelog formatting- (**reuse**) Add REUSE configuration and lint step
## [0.4.0] - 2026-09-04

### ⚙️ Continuous Integration
- (**changelog**) Update git-cliff configuration for scope grouping
- (**dependabot**) Add dependabot for cargo
- (**deps**) Change dependabot commit prefix
- (**deps**) Bump dtolnay/rust-toolchain
- (**release**) Fix spec file changelog formatting
- (**release**) Use ssh-asset-signer action to sign tarballs instead of expect implementation
- (**release**) Remove orphan step

### 🐛 Bug Fixes
- (**files**) Make datadir dependency check more robust
- (**manifest**) Correctly resolve app_id to avoid double-suffixed metainfo names
- (**release**) Use the correct git-cliff action
- (**spec**) Use correct detected tag prefix in %global tag
- (**spec**) Use glob patterns in %files section for artifacts
- (**version**) Fetch latest released version from Flathub AppStream API
- (**workspace**) Checkout repository to the latest fetched release tag

### 💡 Other Changes
- (**deps**) Bump clap from 4.6.4 to 4.6.5 in the app-dependencies group
- (**deps**) Bump dtolnay/rust-toolchain
- (**deps**) Bump clap from 4.6.5 to 4.6.6 in the app-dependencies group

### 📚 Documentation
- (**changelog**) Update the full changelog in git-cliff format
- (**readme**) Add instructions to download tarball and sig
- (**readme**) Add build attestation verification section
- (**repository**) Update doc comments
- (**spec**) Fix changelog entries
- (**spec**) Format %description section correctly

### 🚀 Features
- (**cli**) Automatically create missing target directories for -o flag
- (**deps**) Parse Cargo.toml to detect GTK4, Libadwaita, and GStreamer dependencies
- (**release**) Add artifact caching to optimize build process

### 🛠️ Dependencies
- (**deps**) Bump clap from 4.6.4 to 4.6.5 in the app-dependencies group
- (**deps**) Bump clap from 4.6.5 to 4.6.6 in the app-dependencies group
- (**deps**) Update cargo dependencies
## [0.3.0] - 2026-08-03

### 🚀 Features
- (**files**) Expand doc scanning targets to include AUTHORS, CONTRIBUTORS, and TODO
- (**manifest**) Resolve external `Module::Path` and `Source::Path` files dynamically

### 🐛 Bug Fixes
- (**manifest**) Sanitize app_id and resolve external path references
- (**manifest**) Strip `.devel` and `.Devel` suffixes during App ID sanitization
- (**files**) Perform exact stem and extension matching for docs and licenses

### 🎨 Styling & Formatting
- (**manifest**) Collapse nested if blocks to satisfy Clippy lints cleanly

### 📚 Documentation
- (**readme**) Add signature verification instructions
- (**readme**) Fix formatting

### ⚙️ Continuous Integration
- (**ci**) Use git-cliff for automated changelog generation
- (**ci**) Add SSH asset signing for release packages
- (**deps**) Bump the github-actions-dependencies group with 2 updates

### 🧹 Chores
- Update spec file formatting and commit step
- Update workflow for better version handling

## [0.2.0] - 2026-08-01

### 🚀 Features
- Support Git submodule resolution and tracking

### 💡 Other Changes
- Improve forge integration via `forge-srpm-macros`
- Enhance Python environment detection

## [0.1.0] - 2026-07-31

### 🚀 Features
- Support remote and local repository parsing
- Parse Flatpak manifests, AppStream metadata, and Meson configurations
- Extract project changelogs to generate RPM `%changelog` entries
- Detect release versions and format forge download URLs dynamically
- Detect asset-only projects to assign `BuildArch: noarch`
- Generate idiomatic Fedora RPM spec files with standard macros
- Optimize output for Copr, GitHub Actions, and `mock` chroots
- Initial release