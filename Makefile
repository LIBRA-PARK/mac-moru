APP := dist/Moruoo.app
CONTENTS := $(APP)/Contents

.PHONY: app
app:
	MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --locked --release --target-dir target -p moruoo
	mkdir -p "$(CONTENTS)/MacOS"
	install -m 755 target/release/moruoo "$(CONTENTS)/MacOS/moruoo"
	install -m 644 packaging/Info.plist "$(CONTENTS)/Info.plist"
	codesign --force --sign - "$(APP)"
