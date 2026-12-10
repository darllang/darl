# Everyday tasks and the release steps; CI runs the same checks.

.PHONY: build release all help lint test doc bindings bindings-test editors-test release-checks pre-publish publish

# The `darl` binary, from the darl package. A plain `make` builds it
# unoptimized, for development.
build: ## Build target/debug/darl (the default)
	cargo build -p darl --locked

# The `darl` binary, optimized.
release: ## Build an optimized target/release/darl
	cargo build -p darl --release --locked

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
# binary would write its docs over the `darl` library's, and no darl-c for
# its `darl` C library.
doc: ## Build the library docs
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --lib --exclude darl-c --all-features --no-deps --locked

# Where binding builds and tests write, under target/.
BINDINGS_OUT := target/bindings
LIBRARY_DIR := $(CURDIR)/target/debug

# Every language binding: the C library, which Go and Ruby load, the Python
# wheel, and the WebAssembly module with its Node and browser glue. Needs
# maturin and a wasm-bindgen command matching darl-wasm's pinned version.
bindings: ## Build the C, Python, and JavaScript bindings
	cargo build -p darl-c --locked
	cd bindings/python && maturin build --quiet --out $(CURDIR)/$(BINDINGS_OUT)/wheels
	cargo build -p darl-wasm --target wasm32-unknown-unknown --release --locked
	wasm-bindgen --target nodejs --out-dir bindings/js/pkg \
		target/wasm32-unknown-unknown/release/darl_wasm.wasm
	wasm-bindgen --target web --out-dir bindings/js/pkg-web \
		target/wasm32-unknown-unknown/release/darl_wasm.wasm

# Each binding's tests, against the libraries `bindings` built. Every step
# but Python and JavaScript loads libdarl.so, so they run as written on
# Linux. Perl needs FFI::Platypus on PERL5LIB, R needs jsonlite and testthat,
# and PHP needs its FFI extension.
# Every language binding with tests, each run by bindings-test-<language>.
BINDING_LANGUAGES := c go ruby python js java csharp swift ocaml haskell d perl zig nim lua dart r julia elixir php

bindings-test: bindings ## Test every language binding
	$(MAKE) --no-print-directory $(addprefix bindings-test-,$(BINDING_LANGUAGES))

# One binding's tests, against the libraries `bindings` built. CI runs
# each in its own job.
.PHONY: $(addprefix bindings-test-,$(BINDING_LANGUAGES))

bindings-test-c:
	mkdir -p $(BINDINGS_OUT)
	cc -Wall -Wextra -Werror -std=c99 -I bindings/c bindings/c/example.c \
		-L $(LIBRARY_DIR) -ldarl -o $(BINDINGS_OUT)/c-example
	LD_LIBRARY_PATH=$(LIBRARY_DIR) $(BINDINGS_OUT)/c-example >/dev/null

bindings-test-go:
	cd bindings/go && CGO_LDFLAGS="-L$(LIBRARY_DIR)" LD_LIBRARY_PATH=$(LIBRARY_DIR) go test ./...

bindings-test-ruby:
	DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so ruby -w bindings/ruby/test/test_darl.rb

bindings-test-python:
	python3 -m pip install --quiet --no-deps --upgrade --target $(BINDINGS_OUT)/python \
		$(BINDINGS_OUT)/wheels/darl-$(VERSION)-*.whl
	cd bindings/python/tests && PYTHONPATH=$(CURDIR)/$(BINDINGS_OUT)/python python3 -m unittest

bindings-test-js:
	cd bindings/js && node --test test/darl.test.js
	cd bindings/js && bun test test/darl.test.js
	deno test --no-check --allow-read --allow-write --allow-env --allow-sys bindings/js/test/darl.test.js
	deno test --no-check --allow-read bindings/js/test/web.test.mjs

bindings-test-java:
	DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so mvn --quiet --batch-mode -f bindings/java/pom.xml test

bindings-test-csharp:
	DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so dotnet test --nologo bindings/csharp/tests/DarlLang.Tests

bindings-test-swift:
	LD_LIBRARY_PATH=$(LIBRARY_DIR) swift test -Xlinker -L$(LIBRARY_DIR)

bindings-test-ocaml:
	LIBRARY_PATH=$(LIBRARY_DIR) LD_LIBRARY_PATH=$(LIBRARY_DIR) dune test --root bindings/ocaml

bindings-test-haskell:
	cd bindings/haskell && LD_LIBRARY_PATH=$(LIBRARY_DIR) cabal test --extra-lib-dirs=$(LIBRARY_DIR)

bindings-test-d:
	LIBRARY_PATH=$(LIBRARY_DIR) LD_LIBRARY_PATH=$(LIBRARY_DIR) dub test --root bindings/d

bindings-test-perl:
	DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so prove -I bindings/perl/lib bindings/perl/t

bindings-test-zig:
	cd bindings/zig && zig build test -Ddarl-lib-dir=$(LIBRARY_DIR)

bindings-test-nim:
	cd bindings/nim && DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so nimble test

bindings-test-lua:
	cd bindings/lua && luarocks --tree $(CURDIR)/$(BINDINGS_OUT)/lua make \
		DARL_INCDIR=$(CURDIR)/bindings/c DARL_LIBDIR=$(LIBRARY_DIR)
	cd bindings/lua && luarocks --tree $(CURDIR)/$(BINDINGS_OUT)/lua test

bindings-test-dart:
	cd bindings/dart && DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so dart test

bindings-test-r:
	mkdir -p $(BINDINGS_OUT)/r
	LIBRARY_PATH=$(LIBRARY_DIR) LD_LIBRARY_PATH=$(LIBRARY_DIR) R CMD INSTALL --preclean --clean \
		--no-docs --library=$(BINDINGS_OUT)/r bindings/r
	R_LIBS=$(CURDIR)/$(BINDINGS_OUT)/r LD_LIBRARY_PATH=$(LIBRARY_DIR) Rscript -e \
		'testthat::test_dir("bindings/r/tests/testthat", package = "darl", load_package = "installed", stop_on_failure = TRUE)'

bindings-test-julia:
	DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so julia --project=bindings/julia -e 'using Pkg; Pkg.test()'

bindings-test-elixir:
	cd bindings/elixir && mix test

bindings-test-php:
	composer --working-dir=bindings/php install --quiet
	DARL_LIBRARY=$(LIBRARY_DIR)/libdarl.so bindings/php/vendor/bin/phpunit -c bindings/php/phpunit.xml.dist

# The version being released, read from the workspace Cargo.toml.
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

# The editor packages: the tree-sitter grammar's corpus and highlight tests,
# which regenerate the parser first, and the VS Code extension's TextMate
# grammar. Needs npm and a C compiler.
editors-test: ## Test the tree-sitter grammar and the VS Code extension
	cd editors/tree-sitter-darl && npm install --no-audit --no-fund --silent \
		&& npx tree-sitter generate && npx tree-sitter test
	cd editors/vscode && npm install --no-audit --no-fund --silent && npm test

# The crates other crates depend on, each pinned to VERSION in the workspace
# Cargo.toml.
INTERNAL_CRATES := darl-core darl-json darl-kdl darl-load darl-toml darl-yaml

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
	@printf 'Publish darl-core, darl-json, darl-kdl, darl-load, darl-toml, darl-yaml, and darl %s to crates.io and push tag v%s? [y/N] ' \
		"$(VERSION)" "$(VERSION)"; \
		read answer; \
		case "$$answer" in \
			[yY]|[yY][eE][sS]) ;; \
			*) echo "publish: cancelled"; exit 1 ;; \
		esac
	@cargo publish --workspace
	@git tag -a "v$(VERSION)" -m "darl $(VERSION)"
	@git push origin "v$(VERSION)"
