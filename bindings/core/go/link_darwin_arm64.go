//go:build darwin && arm64 && cgo

package umf

/*
#cgo LDFLAGS: ${SRCDIR}/lib/darwin_arm64/libumf_core_c.a -liconv -framework CoreFoundation -lm
*/
import "C"
