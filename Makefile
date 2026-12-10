# Glassbox developer tasks. Run `make` (or `make bootstrap`) after cloning.

XCODEPROJ   := frontend/Glassbox.xcodeproj
DERIVED     := frontend/build/DerivedData
APP         := $(DERIVED)/Build/Products/Debug/Glassbox.app
RELEASE_APP := $(DERIVED)/Build/Products/Release/Glassbox.app
DIST        := frontend/build/dist
VERSION     := $(shell awk '/MARKETING_VERSION/ {gsub(/"/, "", $$2); print $$2; exit}' frontend/project.yml)
XCODEBUILD  := xcodebuild -project $(XCODEPROJ) -scheme Glassbox -destination 'platform=macOS' -derivedDataPath $(DERIVED)

.PHONY: bootstrap core core-debug project app run open release install dmg test test-core test-app lint fmt clean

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

## release: build an optimized universal app (Apple silicon + Intel) into frontend/build/dist
release: project
	TARGETS="aarch64-apple-darwin x86_64-apple-darwin" ./scripts/build-core.sh
	$(XCODEBUILD) -configuration Release build
	rm -rf $(DIST) && mkdir -p $(DIST)
	ditto $(RELEASE_APP) $(DIST)/Glassbox.app

## install: build a Release app and copy it to /Applications (quits a running copy first)
install: release
	-osascript -e 'quit app "Glassbox"' >/dev/null 2>&1
	rm -rf /Applications/Glassbox.app
	ditto $(DIST)/Glassbox.app /Applications/Glassbox.app
	@echo "Installed /Applications/Glassbox.app"

## dmg: package the Release app as frontend/build/dist/Glassbox-<version>.dmg
dmg: release
	rm -rf $(DIST)/dmg && mkdir -p $(DIST)/dmg
	ditto $(DIST)/Glassbox.app $(DIST)/dmg/Glassbox.app
	ln -s /Applications $(DIST)/dmg/Applications
	hdiutil create -volname Glassbox -srcfolder $(DIST)/dmg -ov -format UDZO $(DIST)/Glassbox-$(VERSION).dmg
	rm -rf $(DIST)/dmg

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
