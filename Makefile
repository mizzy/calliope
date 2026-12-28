# SwiftPM on Command Line Tools without Xcode does not find the Swift Testing macro plugin by itself.
TESTING_PLUGINS = $(shell dirname "$$(xcrun --find swiftc)")/../lib/swift/host/plugins/testing
APP = out/Calliope.app
INSTALL_DIR = $(HOME)/Library/Input Methods
LSREGISTER = /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

.PHONY: build test bundle install uninstall clean

build:
	swift build -c release

test:
	swift test -Xswiftc -plugin-path -Xswiftc "$(TESTING_PLUGINS)"

bundle: build
	rm -rf "$(APP)"
	mkdir -p "$(APP)/Contents/MacOS"
	cp Info.plist "$(APP)/Contents/Info.plist"
	cp "$$(swift build -c release --show-bin-path)/CalliopeIME" "$(APP)/Contents/MacOS/CalliopeIME"
	cp -R Resources "$(APP)/Contents/Resources"
	codesign --force --sign - "$(APP)"

install: bundle
	mkdir -p "$(INSTALL_DIR)"
	rm -rf "$(INSTALL_DIR)/Calliope.app"
	mv "$(APP)" "$(INSTALL_DIR)/Calliope.app"
	pkill -x CalliopeIME || true
	"$(LSREGISTER)" -f "$(INSTALL_DIR)/Calliope.app"

uninstall:
	pkill -x CalliopeIME || true
	-"$(LSREGISTER)" -u "$(INSTALL_DIR)/Calliope.app"
	rm -rf "$(INSTALL_DIR)/Calliope.app"

clean:
	rm -rf .build out
