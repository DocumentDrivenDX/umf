# UMF Go interface

cgo over the C ABI of the native Rust core (`bindings/core/c`, header `umf.h`). One
function, `Call(request []byte) (json.RawMessage, error)`, over the one dispatch. Built
and tested with `scripts/go-interface.sh`, which needs Go with `CGO_ENABLED=1`, a C
compiler and Rust. The library is built into `lib/`, which is not tracked.

The Go package serves the operations the JSON face registers; slice 1 registers
`core/hello` only and refuses every other operation with `OPERATION_NOT_ON_JSON_FACE`.

## Library size and link libraries

Release profile as the workspace defines it, feature `native-postgresql`, measured by
the script (`go-interface` job logs print the same lines for every platform):

| Platform | Unstripped | `strip -S` | Gzipped stripped | `native-static-libs` |
| --- | --- | --- | --- | --- |
| darwin/arm64 | 115,242,152 | 96,207,264 | 25,800,357 | `-lpg_query -liconv -framework CoreFoundation -lSystem -lc -lm` |
| linux/amd64 | see job log | see job log | see job log | see job log |
| linux/arm64 | see job log | see job log | see job log | see job log |

The workspace sets no `[profile.release]`, so the archive is over GitHub's 100 MB
per-file limit unstripped and close to it stripped. The release slice needs a size
decision (LTO, one codegen unit) before libraries are committed anywhere.
