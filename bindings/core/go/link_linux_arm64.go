//go:build linux && arm64 && cgo

package umf

/*
#cgo LDFLAGS: ${SRCDIR}/lib/linux_arm64/libumf_core_c.a -lm -ldl -lpthread -lrt -lutil -lgcc_s -lc
*/
import "C"
