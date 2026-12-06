.PHONY: build test verify install uninstall package clean

build:
	cargo build --release -p pl-cli

test:
	cargo test

verify:
	./scripts/verify.sh

install:
	./scripts/install.sh

uninstall:
	./scripts/install.sh --uninstall

package:
	./scripts/package.sh

clean:
	cargo clean
	rm -rf dist
