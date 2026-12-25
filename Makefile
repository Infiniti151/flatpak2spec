# SPDX-FileCopyrightText: 2026 Infiniti151
# SPDX-License-Identifier: GPL-3.0-or-later

NAME ?= flatpak2spec
CARGO ?= cargo
ARCH ?= $(shell uname -m)
# Build profile: `release` (default) or `debug`, e.g. `make install PROFILE=debug`.
PROFILE ?= release
PREFIX ?= $(HOME)/.local
BINDIR ?= $(PREFIX)/bin
DESTDIR ?=
TARGET_DIR ?= $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR),target)
DATADIR ?= $(PREFIX)/share
BASH_COMP_DIR := $(DESTDIR)$(DATADIR)/bash-completion/completions
FISH_COMP_DIR := $(DESTDIR)$(DATADIR)/fish/vendor_completions.d
ZSH_COMP_DIR := $(DESTDIR)$(DATADIR)/zsh/site-functions

# Quiet by default (only the log lines and cargo's own output); `make V=1` shows every command.
ifeq ($(V),1)
Q :=
else
Q := @
endif

# Supported architectures: x86_64 and aarch64 (ARM64).
# Use TARGET from the environment/CLI if set; otherwise infer from ARCH.
ifdef TARGET
RUST_TARGET := $(TARGET)
else ifeq ($(ARCH),x86_64)
RUST_TARGET := x86_64-unknown-linux-gnu
else ifneq ($(filter $(ARCH),aarch64 arm64),)
RUST_TARGET := aarch64-unknown-linux-gnu
else
$(error Unsupported ARCH '$(ARCH)'. Use ARCH=x86_64, ARCH=aarch64, or pass TARGET=<triple>)
endif

ifeq ($(PROFILE),release)
PROFILE_FLAG := --release
else ifeq ($(PROFILE),debug)
PROFILE_FLAG :=
else
$(error Unsupported PROFILE '$(PROFILE)'. Use PROFILE=release or PROFILE=debug)
endif

ALL_TARGETS := x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu

BINARY := $(TARGET_DIR)/$(RUST_TARGET)/$(PROFILE)/$(NAME)
INSTALL_PATH := $(DESTDIR)$(BINDIR)/$(NAME)

.PHONY: lint build install uninstall clean

lint:
	@echo "🔎 Running clippy ($(NAME), $(PROFILE), $(RUST_TARGET))..."
	$(Q)$(CARGO) clippy --target $(RUST_TARGET) $(PROFILE_FLAG) --all-targets --features completions -- -D warnings

build:
	@echo "🔨 Building $(NAME) ($(PROFILE), $(RUST_TARGET))..."
	$(Q)$(CARGO) build $(PROFILE_FLAG) --target $(RUST_TARGET) --features completions
	@echo "✅ Built $(BINARY)"

install: build
	@echo "📦 Installing $(NAME) ($(PROFILE) build) to $(INSTALL_PATH)..."
	$(Q)comp_file=$$( \
		for root in \
			"$(TARGET_DIR)/$(RUST_TARGET)/$(PROFILE)/build" \
			"$(TARGET_DIR)/$(PROFILE)/build"; do \
			[ -d "$$root" ] || continue; \
			find "$$root" -path "*/$(NAME)*/out/$(NAME).bash" -printf '%T@ %p\n' 2>/dev/null; \
		done | sort -nr | head -n 1 | cut -d' ' -f2- \
	); \
	OUT_DIR="$${comp_file%/*}"; \
	if [ -z "$$comp_file" ] || [ ! -f "$$OUT_DIR/$(NAME).fish" ] || [ ! -f "$$OUT_DIR/_$(NAME)" ]; then \
		echo "❌ Could not locate Cargo OUT_DIR for $(NAME) completions (checked: $$OUT_DIR)"; \
		exit 1; \
	fi; \
	install -Dm755 "$(BINARY)" "$(INSTALL_PATH)"; \
	install -Dm644 "$$OUT_DIR/$(NAME).bash" "$(BASH_COMP_DIR)/$(NAME)"; \
	install -Dm644 "$$OUT_DIR/$(NAME).fish" "$(FISH_COMP_DIR)/$(NAME).fish"; \
	install -Dm644 "$$OUT_DIR/_$(NAME)" "$(ZSH_COMP_DIR)/_$(NAME)"
	@echo "✅ Installed"
	@if [ "$(PREFIX_NORM)" != "/usr" ] && [ "$(PREFIX_NORM)" != "/usr/local" ] && command -v zsh >/dev/null 2>&1; then \
		echo -e "\nℹ️  Zsh note: ensure '$(ZSH_COMP_DIR)' is in your fpath before compinit [e.g. fpath=($(ZSH_COMP_DIR) \$$fpath)] and rebuild ~/.zcompdump* if needed."; \
	fi

uninstall:
	@if [ -e "$(INSTALL_PATH)" ]; then \
		echo "🗑️  Uninstalling $(NAME) from $(INSTALL_PATH)..."; \
		rm -f "$(INSTALL_PATH)"; \
		rm -f "$(BASH_COMP_DIR)/$(NAME)" \
		      "$(FISH_COMP_DIR)/$(NAME).fish" \
		      "$(ZSH_COMP_DIR)/_$(NAME)"; \
		echo "✅ Uninstalled"; \
	else \
		echo "ℹ️  Nothing to uninstall: $(INSTALL_PATH) does not exist"; \
	fi

# Removes only flatpak2spec's own build artifacts, for both profiles and both supported targets,
# including plain `cargo build` / `cargo run` output. Each combination needs its own `cargo clean`.
# A plain `cargo clean` would delete the whole target directory, which is shared with every other
# project when CARGO_TARGET_DIR is set.
clean:
	@echo "🧹 Cleaning $(NAME) build artifacts (debug and release)..."
	$(Q)$(CARGO) clean -q --package $(NAME)
	$(Q)$(CARGO) clean -q --package $(NAME) --release
	$(Q)for target in $(ALL_TARGETS); do \
		$(CARGO) clean -q --package $(NAME) --target $$target; \
		$(CARGO) clean -q --package $(NAME) --release --target $$target; \
	done
	@echo "✅ Cleaned"