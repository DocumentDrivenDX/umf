//go:build linux && amd64 && cgo

package umf

/*
#cgo LDFLAGS: ${SRCDIR}/lib/linux_amd64/libumf_core_c.a -lm -ldl -lpthread -lrt -lutil -lgcc_s -lc
*/
import "C"
