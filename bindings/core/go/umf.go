// SPDX-License-Identifier: MIT OR Apache-2.0

// Package umf calls UMF's one dispatch through the C ABI of the native Rust core.
package umf

/*
#include "umf.h"
*/
import "C"

import (
	"encoding/json"
	"errors"
	"fmt"
	"sync"
	"unsafe"
)

// abiVersion is the C ABI shape version this package was written for.
const abiVersion = 1

// ErrABIVersion reports a library whose ABI version differs from this package's.
var ErrABIVersion = errors.New("umf: ABI version mismatch")

// Error is a refusal or a failed call reported by the library.
type Error struct {
	Code    string
	Path    string
	Message string
}

func (e *Error) Error() string {
	if e.Path != "" {
		return fmt.Sprintf("umf: %s at %s: %s", e.Code, e.Path, e.Message)
	}
	return fmt.Sprintf("umf: %s: %s", e.Code, e.Message)
}

type envelope struct {
	Profile string          `json:"profile"`
	Status  string          `json:"status"`
	Result  json.RawMessage `json:"result"`
	Code    string          `json:"code"`
	Path    string          `json:"path"`
	Message string          `json:"message"`
}

var (
	checkOnce sync.Once
	checkErr  error
)

func checkABI() error {
	checkOnce.Do(func() {
		if got := uint32(C.umf_abi_version()); got != abiVersion {
			checkErr = fmt.Errorf("%w: library %d, package %d", ErrABIVersion, got, abiVersion)
		}
	})
	return checkErr
}

// callRaw runs one request and returns the envelope bytes exactly as the library wrote them.
func callRaw(request []byte) ([]byte, error) {
	if err := checkABI(); err != nil {
		return nil, err
	}
	var out *C.uint8_t
	var outLen C.size_t
	var in *C.uint8_t
	if len(request) > 0 {
		in = (*C.uint8_t)(unsafe.Pointer(&request[0]))
	}
	C.umf_call(in, C.size_t(len(request)), &out, &outLen)
	if out == nil {
		return nil, errors.New("umf: the library returned no result")
	}
	raw := C.GoBytes(unsafe.Pointer(out), C.int(outLen))
	C.umf_free(out, outLen)
	return raw, nil
}

// Call runs one request, a JSON object with an "op" member, and returns the
// "result" member of the ok envelope, or an *Error for a refusal.
func Call(request []byte) (json.RawMessage, error) {
	raw, err := callRaw(request)
	if err != nil {
		return nil, err
	}
	var env envelope
	if err := json.Unmarshal(raw, &env); err != nil {
		return nil, fmt.Errorf("umf: unreadable envelope: %w", err)
	}
	if env.Status != "ok" {
		return nil, &Error{Code: env.Code, Path: env.Path, Message: env.Message}
	}
	return env.Result, nil
}
