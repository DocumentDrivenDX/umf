// SPDX-License-Identifier: MIT OR Apache-2.0

package umf

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"runtime"
	"strings"
	"sync"
	"testing"
)

func TestHello(t *testing.T) {
	raw, err := Call([]byte(`{"op":"core/hello"}`))
	if err != nil {
		t.Fatal(err)
	}
	var hello struct {
		Version  string   `json:"version"`
		Profiles []string `json:"profiles"`
	}
	if err := json.Unmarshal(raw, &hello); err != nil {
		t.Fatal(err)
	}
	if hello.Version == "" || len(hello.Profiles) != 2 {
		t.Fatalf("unexpected hello: %s", raw)
	}
}

func TestRefusal(t *testing.T) {
	_, err := Call([]byte(`{"op":"nope","resources":{}}`))
	var refusal *Error
	if !errors.As(err, &refusal) || refusal.Code == "ABI_REQUEST" {
		t.Fatalf("expected a refusal, not a bad call, got %v", err)
	}
}

func TestBadCall(t *testing.T) {
	_, err := Call(nil)
	var refusal *Error
	if !errors.As(err, &refusal) || refusal.Code != "ABI_REQUEST" {
		t.Fatalf("expected ABI_REQUEST, got %v", err)
	}
}

func TestBadCallCodes(t *testing.T) {
	for name, request := range map[string][]byte{
		"empty":        {},
		"invalid utf8": {0xff, 0xfe},
		"not json":     []byte("not json"),
		"trailing":     []byte(`{"op":"core/hello"} x`),
		"over limit":   bytes.Repeat([]byte(" "), 64*1024*1024+1),
	} {
		_, err := Call(request)
		var refusal *Error
		if !errors.As(err, &refusal) || refusal.Code != "ABI_REQUEST" {
			t.Errorf("%s: expected ABI_REQUEST, got %v", name, err)
		}
	}
}

func TestConcurrentCalls(t *testing.T) {
	var group sync.WaitGroup
	for worker := 0; worker < 16; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 100; i++ {
				if _, err := Call([]byte(`{"op":"core/hello"}`)); err != nil {
					t.Error(err)
					return
				}
				if _, err := Call([]byte(`{"op":"nope"}`)); err == nil {
					t.Error("expected a refusal")
					return
				}
			}
		}()
	}
	group.Wait()
}

const maxDepth = 127

func nested(depth int) []byte {
	return []byte(`{"op":"core/hello","x":` + strings.Repeat("[", depth) + "1" + strings.Repeat("]", depth) + "}")
}

// The deepest request the core reads runs on a locked thread created for a goroutine.
func TestDeepRequestOnGoroutineThread(t *testing.T) {
	done := make(chan error)
	go func() {
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		if _, err := Call(nested(maxDepth - 1)); err != nil {
			done <- err
			return
		}
		_, err := Call(nested(maxDepth))
		var refusal *Error
		if !errors.As(err, &refusal) || refusal.Code != "ABI_REQUEST" {
			done <- fmt.Errorf("expected ABI_REQUEST for an over-deep request, got %v", err)
			return
		}
		done <- nil
	}()
	if err := <-done; err != nil {
		t.Fatal(err)
	}
}
