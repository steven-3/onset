export PATH := $(HOME)/.cargo/bin:$(PATH)
# The make that ships with macOS (3.81) runs a simple recipe line without a shell and looks the
# command up on its own PATH, not the one exported above. Name cargo by its full path so the
# targets work from a shell that does not have cargo on PATH.
CARGO ?= $(shell command -v cargo 2>/dev/null || echo $(HOME)/.cargo/bin/cargo)
INFLECT_HOME ?= $(CURDIR)/target/e2e-home
INFLECT_MODELS_DIR ?= $(shell ./scripts/models-dir.sh)
SPIKE_MANIFEST ?= $(CURDIR)/.audit/fixtures/stt/manifest.json
BENCH_WARM_REPEATS ?= 10
BENCH_COLD_REPEATS ?= 3

# check-windows lints the Windows build of the crates that need no Windows SDK. It runs nothing.
# check-windows-wine runs the Windows executables under Wine inside a Linux Lima VM.
WINE_BIN_DIR ?=
GATE_TAG ?=
.PHONY: gate blood helpers check check-lint check-tests check-helpers check-windows check-windows-helpers check-windows-tests check-windows-wine windows-cross windows-installer build stt-worker llm-worker fixtures bench bench-quick bench-full apple ios-core check-ios doctor tokens parity parity-gen

tokens:
	python3 scripts/generate-tokens.py

parity:
	python3 scripts/parity.py --check

parity-gen:
	python3 scripts/parity.py --generate

# The port to Blood, held against the Rust it replaces. Not part of `check`: the iPhone app uses it, and
# the Mac app only its helper (docs/HELPER.md). `make blood MODULE=core.settings` compares one module, or all that start with a name.
blood:
	./scripts/check-blood.sh $(MODULE)

# The two model helpers in Blood, built and checked with broken input. They go to target/helpers.
helpers:
	./scripts/build-helpers.sh

check: check-lint check-tests

# Runs nothing, so with LINT_TARGET it can lint for another system. CI lints for the Mac on Linux.
LINT_TARGET ?=
check-lint:
	python3 scripts/generate-tokens.py --check
	python3 scripts/parity.py --check
	python3 scripts/tests.py
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --workspace --all-targets $(if $(LINT_TARGET),--target $(LINT_TARGET)) -- -D warnings

check-tests:
	$(CARGO) test --workspace

# Every check for all apps, one line each. See scripts/gate.sh. The iPhone check is skipped, and
# says so, without Xcode or Blood, and the Wine check without the
# `onset-wine` VM.
gate:
	./scripts/gate.sh "$(GATE_TAG)"

# `check` does not compile the inference code inside the two model helpers. This does. It builds
# the model runtimes, so the first run takes minutes.
check-helpers:
	$(CARGO) clippy -p inflect-stt --features native --all-targets -- -D warnings
	$(CARGO) clippy -p inflect-llm --features local-llama-worker --all-targets -- -D warnings
	@if [ -d "$(INFLECT_MODELS_DIR)" ] && command -v say >/dev/null && command -v ffmpeg >/dev/null; then \
		./fixtures/generate.sh --missing; \
	fi
	$(CARGO) test -p inflect-stt --features native -- --show-output
	$(CARGO) test -p inflect-llm --features local-llama-worker --bin inflect-llm-worker

check-windows:
	./scripts/check-windows.sh

check-windows-helpers:
	./scripts/check-windows-helpers.sh

check-windows-tests:
	./scripts/check-windows-tests.sh

windows-cross:
	./scripts/build-windows-cross.sh

# The Windows setup program, target/windows-cross/Onset-Setup-<version>.exe, built with NSIS
# (brew install makensis) from the folder windows-cross makes. WINDOWS_BUNDLE names another folder.
WINDOWS_BUNDLE ?=
windows-installer:
	./scripts/build-windows-installer.sh "$(WINDOWS_BUNDLE)"

check-windows-wine:
	./scripts/check-windows-wine.sh "$(WINE_BIN_DIR)"

stt-worker:
	$(CARGO) build --release -p inflect-stt --features native --bin inflect-stt-worker

llm-worker:
	$(CARGO) build --release -p inflect-llm --features local-llama-worker --bin inflect-llm-worker

build: stt-worker llm-worker
	$(CARGO) build --release --workspace

fixtures:
	./fixtures/generate.sh

bench: bench-quick

bench-quick: build
	INFLECT_HOME="$(INFLECT_HOME)" INFLECT_MODELS_DIR="$(INFLECT_MODELS_DIR)" \
		INFLECT_PASTEBOARD=app.inflect.bench \
		./target/release/inflect bench fixtures \
		--session \
		--warm-repeats "$(BENCH_WARM_REPEATS)" \
		--cold-repeats "$(BENCH_COLD_REPEATS)" \
		--report target/e2e-report

bench-full: build
	INFLECT_HOME="$(INFLECT_HOME)" INFLECT_MODELS_DIR="$(INFLECT_MODELS_DIR)" \
		INFLECT_PASTEBOARD=app.inflect.bench \
		./target/release/inflect bench fixtures "$(SPIKE_MANIFEST)" \
		--session \
		--warm-repeats "$(BENCH_WARM_REPEATS)" \
		--cold-repeats "$(BENCH_COLD_REPEATS)" \
		--report target/e2e-report

doctor:
	$(CARGO) build --release -p inflect-cli
	INFLECT_HOME="$(INFLECT_HOME)" ./target/release/inflect doctor

apple:
	./scripts/build-apple.sh

# The text engine and its Swift side, for the iPhone app and for its tests on the Mac. In Blood, or
# with ONSET_TEXT_ENGINE=rust in Rust.
ios-core:
	./scripts/build-ios-core.sh

# Tests what the iPhone app and its keyboard share, on this Mac, and compiles both for a device and
# for the simulator, unsigned. It launches nothing.
check-ios:
	./scripts/check-ios.sh
