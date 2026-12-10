# Glassbox developer tasks. Run `make` (or `make bootstrap`) after cloning.

XCODEPROJ   := frontend/Glassbox.xcodeproj
DERIVED     := frontend/build/DerivedData
APP         := $(DERIVED)/Build/Products/Debug/Glassbox.app
XCODEBUILD  := xcodebuild -project $(XCODEPROJ) -scheme Glassbox -destination 'platform=macOS' -derivedDataPath $(DERIVED)

.PHONY: bootstrap core core-debug project app run open test test-core test-app lint fmt clean

## bootstrap: build the Rust core and generate the Xcode project (first-time setup)
bootstrap: core project

## core: build the Rust core (release) into frontend/Packages/GlassboxCore
core:
	./scripts/build-core.sh

## core-debug: same, with a debug Rust build (faster compiles)
core-debug:
	PROFILE=debug ./scripts/build-core.sh

## project: generate frontend/Glassbox.xcodeproj from frontend/project.yml (needs xcodegen)
project:
	cd frontend && xcodegen generate

## app: build the macOS app (Debug)
app: core project
	$(XCODEBUILD) -configuration Debug build

## run: build and launch the app
run: app
	open $(APP)

## open: open the project in Xcode
open: project
	open $(XCODEPROJ)

## test: run all Rust and Swift tests
test: test-core test-app

test-core:
	cd core && cargo test --workspace

test-app: core project
	$(XCODEBUILD) test

## lint: rustfmt + clippy (warnings are errors)
lint:
	cd core && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings

fmt:
	cd core && cargo fmt --all

## clean: remove all build output and generated files
clean:
	rm -rf core/target frontend/build $(XCODEPROJ) \
		frontend/Packages/GlassboxCore/GlassboxCoreFFI.xcframework \
		frontend/Packages/GlassboxCore/Sources/GlassboxCore/GlassboxCore.swift \
		frontend/Packages/GlassboxCore/.build
