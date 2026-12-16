APP := dist/Moru.app
CONTENTS := $(APP)/Contents

.PHONY: app
app:
	MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --locked --release --target-dir target -p moru
	mkdir -p "$(CONTENTS)/MacOS" "$(CONTENTS)/Resources"
	install -m 755 target/release/moru "$(CONTENTS)/MacOS/moru"
	install -m 644 packaging/Moru.icns "$(CONTENTS)/Resources/Moru.icns"
	install -m 644 packaging/Info.plist "$(CONTENTS)/Info.plist"
	codesign --force --sign - "$(APP)"

# Check commits locally (commit-msg, pre-push), the same way CI does (see CONTRIBUTING.md).
.PHONY: hooks
hooks:
	git config core.hooksPath .githooks
