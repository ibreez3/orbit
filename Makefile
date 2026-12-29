DMG_PATH ?= release/Hostwren-local-AppleSilicon.dmg
VOLUME_NAME ?= Hostwren

build-rs:
	@./scripts/build-rust.sh

build-app: build-rs
	@./scripts/build-app.sh

build-dmg: build-app
	@APP_PATH="$$(cd orbit-app && xcodebuild -project Orbit.xcodeproj -scheme Orbit -configuration Release -showBuildSettings | grep -m1 "BUILT_PRODUCTS_DIR" | awk '{print $$3}')/Hostwren.app"; \
	./scripts/build-dmg.sh "$$APP_PATH" "$(DMG_PATH)" "$(VOLUME_NAME)"

build-testing-plugin:
	@./scripts/build-testing-plugin.sh --install

check-fast:
	@python3 scripts/check.py --fast

check:
	@python3 scripts/check.py --all

install-hooks:
	@chmod +x .githooks/pre-push && git config core.hooksPath .githooks && echo "Installed optional pre-push hook (.githooks/pre-push)"
