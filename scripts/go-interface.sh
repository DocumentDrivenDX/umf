#!/usr/bin/env bash
# Builds the C ABI library for this platform into the ignored lib/ directory of the Go
# package, prints its sizes and the native-static-libs list, then runs go vet and go test.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
os="$(go env GOOS)"
arch="$(go env GOARCH)"
dest="$root/bindings/core/go/lib/${os}_${arch}"
features="native-postgresql"

cd "$root"
cargo build --profile release-c --locked -p umf-core-c --features "$features"
mkdir -p "$dest"
cp target/release-c/libumf_core_c.a "$dest/libumf_core_c.a"
# Fat LTO leaves LLVM bitcode in an ELF archive, and the Go toolchain refuses any archive in
# #cgo LDFLAGS that carries a .llvmbc section. The machine code is complete without it.
if [ "$os" = linux ]; then
  objcopy --remove-section .llvmbc "$dest/libumf_core_c.a"
fi

echo "library ${os}_${arch} unstripped bytes: $(wc -c < "$dest/libumf_core_c.a")"
stripped="$(mktemp)"
cp "$dest/libumf_core_c.a" "$stripped"
strip -S "$stripped"
echo "library ${os}_${arch} stripped bytes: $(wc -c < "$stripped")"
gzip -c "$stripped" | wc -c | sed "s/^ *//; s/^/library ${os}_${arch} stripped gzipped bytes: /"
rm -f "$stripped"
# Printed for the record: the link_*.go files name these libraries, less -lpg_query (bundled
# in the archive) and the implicit -lSystem -lc on darwin.
cargo rustc --profile release-c --locked -p umf-core-c --features "$features" --crate-type staticlib -- --print native-static-libs 2>&1 | grep 'native-static-libs' || true

cd "$root/bindings/core/go"
export GOWORK=off
go vet ./...
go test -count=1 ./...
