// SPDX-License-Identifier: MIT OR Apache-2.0

package umf

import (
	"encoding/json"
	"errors"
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
