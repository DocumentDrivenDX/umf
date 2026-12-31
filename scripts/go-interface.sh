#!/usr/bin/env bash
# Builds the C ABI library for this platform into the ignored lib/ directory of the Go
# package, checks its exported symbols, prints its sizes and the native-static-libs list, then
# runs go vet and go test under the race detector.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
os="$(go env GOOS)"
arch="$(go env GOARCH)"
dest="$root/bindings/core/go/lib/${os}_${arch}"
features="native-postgresql truss app"

cd "$root"
cargo build --profile release-c --locked -p umf-core-c --features "$features"
mkdir -p "$dest"
cp target/release-c/libumf_core_c.a "$dest/libumf_core_c.a"
# The archive holds the prebuilt compiler_builtins objects as shipped, and they carry LLVM
# bitcode (ELF .llvmbc and .llvmcmd, Mach-O __LLVM,__bitcode and __LLVM,__cmdline). The Go
# toolchain refuses an archive with those sections in #cgo LDFLAGS (isDisallowedLTOSection in
# cmd/go/internal/work/security.go). No profile setting removes them; the machine code is
# complete without them. Windows has no link file, so it never reaches this step.
objcopy="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/rust-objcopy"
if ! "$objcopy" --version >/dev/null 2>&1; then
  echo "rust-objcopy is missing: run 'rustup component add llvm-tools'" >&2
  exit 1
fi
if [ "$os" = darwin ]; then
  "$objcopy" --remove-section __LLVM,__bitcode --remove-section __LLVM,__cmdline "$dest/libumf_core_c.a"
else
  "$objcopy" --remove-section .llvmbc --remove-section .llvmcmd "$dest/libumf_core_c.a"
fi
"$root/scripts/check-abi-symbols.sh" "$dest/libumf_core_c.a"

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
export UMF_FIXTURES_DIR="$root/fixtures"
export UMF_DIGEST_FILE="${UMF_DIGEST_FILE:-$root/target/go-digests-${os}_${arch}.txt}"
go vet ./...
go test -race -count=1 ./...
