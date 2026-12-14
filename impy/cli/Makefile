# Packaging for the Impy skill: the binary the skill text calls must match this source.
.PHONY: build test package
export PACKAGE_DIR

build:
	cargo build --release
	mkdir -p ../bin
	cp target/release/impy ../bin/impy

# The release build comes first: the skill-text test compares bin/impy with it.
test: build
	cargo test

package: build
	test -n "$$PACKAGE_DIR"
	mkdir "$$PACKAGE_DIR"
	mkdir "$$PACKAGE_DIR/bin" "$$PACKAGE_DIR/evals"
	cp ../SKILL.md "$$PACKAGE_DIR/"
	cp -R ../references "$$PACKAGE_DIR/"
	cp ../bin/impy "$$PACKAGE_DIR/bin/"
	cp ../evals/VALIDATION.md "$$PACKAGE_DIR/evals/"
