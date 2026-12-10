# Everyday tasks and the release steps; CI runs the same checks.

.PHONY: build release all help lint test doc release-checks pre-publish publish

# The `darl` binary, from the darl-cli package. A plain `make` builds it
# unoptimized, for development.
build: ## Build target/debug/darl (the default)
	cargo build -p darl-cli --locked

# The `darl` binary, optimized.
release: ## Build an optimized target/release/darl
	cargo build -p darl-cli --release --locked

all: lint test doc ## Run lint, test, and doc

# Each target with its `##` description.
help: ## List the targets
	@awk 'BEGIN { FS = ":.*## " } /^[a-z-]+:.*## / { printf "  %-16s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

# Formatting and lints, warnings failing.
lint: ## Check formatting and run clippy
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

# Every test, with every feature on.
test: ## Run every test
	cargo test --workspace --all-features --locked

# The library documentation, warnings failing. `--lib` because the `darl`
# binary would write its docs over the `darl` library's.
doc: ## Build the library docs
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --lib --all-features --no-deps --locked

# The version being released, read from the workspace Cargo.toml.
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

# The crates other crates depend on, each pinned to VERSION in the workspace
# Cargo.toml.
INTERNAL_CRATES := darl darl-json darl-kdl darl-load darl-toml darl-yaml

# What both pre-publish and publish check first: a clean tree, every internal
# dependency matching VERSION, no tag for it yet, then the lints, the tests,
# and the docs.
release-checks: ## Check the tree is ready to release
	@test -z "$$(git status --porcelain)" || \
		{ echo "release: commit or stash the changes first"; exit 1; }
	@for crate in $(INTERNAL_CRATES); do \
		grep -qE "^$$crate = \{ .*version = \"$(VERSION)\" \}" Cargo.toml || \
			{ echo "release: set $$crate version = \"$(VERSION)\" in the workspace Cargo.toml"; exit 1; }; \
	done
	@! git rev-parse -q --verify "refs/tags/v$(VERSION)" >/dev/null || \
		{ echo "release: tag v$(VERSION) exists; bump the version in Cargo.toml"; exit 1; }
	$(MAKE) all

# Everything a release must pass, without uploading: the release checks, the
# files each package holds, and a dry-run publish of every crate in
# dependency order.
pre-publish: release-checks ## Check a release without uploading
	cargo package --workspace --list
	cargo publish --workspace --dry-run

# Uploads VERSION of every crate to crates.io in dependency order once the
# release checks pass and you confirm, then tags the commit and pushes the
# tag. No dry run first: `cargo publish` packages and builds each crate
# before it uploads. A published version cannot be replaced, only yanked.
# If an upload fails partway, finish with `cargo publish -p <crate>` for the
# crates not yet on crates.io.
publish: release-checks ## Publish to crates.io after you confirm
	@printf 'Publish darl, darl-json, darl-kdl, darl-load, darl-toml, darl-yaml, and darl-cli %s to crates.io and push tag v%s? [y/N] ' \
		"$(VERSION)" "$(VERSION)"; \
		read answer; \
		case "$$answer" in \
			[yY]|[yY][eE][sS]) ;; \
			*) echo "publish: cancelled"; exit 1 ;; \
		esac
	@cargo publish --workspace
	@git tag -a "v$(VERSION)" -m "darl $(VERSION)"
	@git push origin "v$(VERSION)"
