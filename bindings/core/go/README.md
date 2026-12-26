# UMF Go interface

cgo over the C ABI of the native Rust core (`bindings/core/c`, header `umf.h`). One
function, `Call(request []byte) (json.RawMessage, error)`, over the one dispatch. Built
and tested with `scripts/go-interface.sh`, which needs Go with `CGO_ENABLED=1`, a C
compiler and Rust. The library is built into `lib/`, which is not tracked.

The Go package reaches every operation in the dispatch through the JSON face. Operations
that need a compiler-extension callback refuse, because the face registers none.

## Conformance

`fixtures_test.go` is the Go fixture loop: it runs every operation case under `UMF_FIXTURES_DIR`
through `fixtures/compare` and writes the SHA-256 of each result envelope to `UMF_DIGEST_FILE`, in
case order. `scripts/go-interface.sh` sets both; without `UMF_FIXTURES_DIR` the loop skips.

## Library size and link libraries

Built with `--profile release-c` (fat LTO, one codegen unit, `crate-type = ["staticlib"]`
only: an `rlib` beside the staticlib turns LTO off and the archive is over 100 MB) and the
`native-postgresql` feature, as `scripts/go-interface.sh` prints. Every operation in the
shared dispatch is reachable, so these sizes include the core.

| Platform | Unstripped | `strip -S` | Gzipped stripped | `native-static-libs` |
| --- | --- | --- | --- | --- |
| darwin/arm64 | 23,866,376 | 18,198,336 | 5,805,608 | `-lpg_query -liconv -framework CoreFoundation -lSystem -lc -lm` |
| linux/amd64 | see job log | see job log | see job log | `-lpg_query -lgcc_s -lutil -lrt -lpthread -lm -ldl -lc` |
| linux/arm64 | first scheduled run | first scheduled run | first scheduled run | first scheduled run |

`-lpg_query` is bundled inside the archive, so the link files do not name it.

The archive bundles libpg_query, whose C symbols (`palloc`, `pg_query_*` and others) are global.
A Go program that also links another copy of libpg_query, such as a Go PostgreSQL parser
binding, fails at link time with duplicate symbols. `scripts/check-abi-symbols.sh` checks only the
library's own object and the `umf_` and `weft_` prefixes.
