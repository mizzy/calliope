# Command Line ToolsだけではSwiftPMがSwift Testingのマクロプラグインを自動で見つけられない。
TESTING_PLUGINS = $(shell dirname "$$(xcrun --find swiftc)")/../lib/swift/host/plugins/testing
APP = out/Calliope.app
INSTALL_DIR = $(HOME)/Library/Input Methods
LSREGISTER = /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
MOZC_COMMIT = 83e3c2bc7dd937cdfaeefc12dffce68a1e4a58bb
MOZC_SOURCE_DIR = .dict-src/$(MOZC_COMMIT)
MOZC_FILES = dictionary00.txt dictionary01.txt dictionary02.txt dictionary03.txt dictionary04.txt \
	dictionary05.txt dictionary06.txt dictionary07.txt dictionary08.txt dictionary09.txt \
	connection_single_column.txt id.def README.txt LICENSE
DICT = out/dict/calliope.dict

.PHONY: build test dict-src bundle install uninstall clean
.DELETE_ON_ERROR:

build:
	swift build -c release
	cargo build --release --locked

dict-src:
	mkdir -p "$(MOZC_SOURCE_DIR)"
	@set -e; for file in $(MOZC_FILES); do \
		if [ ! -f "$(MOZC_SOURCE_DIR)/$$file" ]; then \
			if [ "$$file" = LICENSE ]; then source=LICENSE; \
			else source=src/data/dictionary_oss/$$file; fi; \
			curl --fail --location --silent --show-error \
				"https://raw.githubusercontent.com/google/mozc/$(MOZC_COMMIT)/$$source" \
				-o "$(MOZC_SOURCE_DIR)/$$file.tmp"; \
			mv "$(MOZC_SOURCE_DIR)/$$file.tmp" "$(MOZC_SOURCE_DIR)/$$file"; \
		fi; \
	done
	@cd "$(MOZC_SOURCE_DIR)" || exit 1; \
	checks=$$(shasum -a 256 -c "$(CURDIR)/dict/SHA256SUMS"); status=$$?; printf '%s\n' "$$checks"; \
	if [ "$$status" -ne 0 ]; then \
		for file in $(MOZC_FILES); do case "$$checks" in *"$$file: FAILED"*) rm -f -- "./$$file";; esac; done; \
		echo "Removed failed dictionary cache files; run make again."; exit 1; \
	fi

# 毎回検証して変換する。ダウンロード済みの原本はcleanでも残す。
$(DICT): dict-src
	mkdir -p "$(@D)"
	cargo run --release --locked -p calliope-dict --bin calliope-dict-build -- "$(MOZC_SOURCE_DIR)" "$@"

test: $(DICT)
	cargo build --locked
	CALLIOPE_DICTIONARY_PATH="$(CURDIR)/$(DICT)" cargo test --locked
	CALLIOPE_SERVER_PATH="$(CURDIR)/target/debug/calliope-server" swift test -Xswiftc -plugin-path -Xswiftc "$(TESTING_PLUGINS)"

bundle: build $(DICT)
	rm -rf "$(APP)"
	mkdir -p "$(APP)/Contents/MacOS"
	cp Info.plist "$(APP)/Contents/Info.plist"
	cp "$$(swift build -c release --show-bin-path)/CalliopeIME" "$(APP)/Contents/MacOS/CalliopeIME"
	cp target/release/calliope-server "$(APP)/Contents/MacOS/calliope-server"
	cp -R Resources "$(APP)/Contents/Resources"
	mkdir -p "$(APP)/Contents/Resources/dict" "$(APP)/Contents/Resources/licenses/mozc"
	cp "$(DICT)" "$(APP)/Contents/Resources/dict/calliope.dict"
	cp "$(MOZC_SOURCE_DIR)/LICENSE" "$(MOZC_SOURCE_DIR)/README.txt" "$(APP)/Contents/Resources/licenses/mozc/"
	codesign --force --sign - "$(APP)/Contents/MacOS/calliope-server"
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
	rm -rf .build out target
