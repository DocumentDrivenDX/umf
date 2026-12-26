//go:build !cgo || !((linux && (amd64 || arm64)) || (darwin && arm64))

package umf

// This package needs cgo (CGO_ENABLED=1 and a C compiler) on linux/amd64,
// linux/arm64 or darwin/arm64. Either cgo is off or this platform has no library.
var _ = unsupportedPlatformOrCgoDisabled
