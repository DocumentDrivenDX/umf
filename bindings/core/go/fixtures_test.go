// SPDX-License-Identifier: MIT OR Apache-2.0

package umf

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"testing"
)

// hasLoneSurrogateEscape reports whether the raw JSON text carries a \uXXXX escape
// that is an unpaired surrogate. The C ABI's JSON face refuses lone surrogates
// (JSON_LONE_SURROGATE: JSON cannot carry them), so a case whose text holds one
// cannot travel through this transport. The Rust corpus loop, which moves cases as
// UTF-16 value trees, still runs them.
func hasLoneSurrogateEscape(raw []byte) bool {
	for i := 0; i+5 < len(raw); {
		if raw[i] != '\\' {
			i++
			continue
		}
		if raw[i+1] == '\\' {
			i += 2
			continue
		}
		if raw[i+1] != 'u' {
			i += 2
			continue
		}
		unit, err := strconv.ParseUint(string(raw[i+2:i+6]), 16, 32)
		if err != nil {
			i++
			continue
		}
		if unit >= 0xD800 && unit <= 0xDBFF {
			if i+11 < len(raw) && raw[i+6] == '\\' && raw[i+7] == 'u' {
				if low, err := strconv.ParseUint(string(raw[i+8:i+12]), 16, 32); err == nil && low >= 0xDC00 && low <= 0xDFFF {
					i += 12
					continue
				}
			}
			return true
		}
		if unit >= 0xDC00 && unit <= 0xDFFF {
			return true
		}
		i += 6
	}
	return false
}

type fixtureCase struct {
	Kind      string                     `json:"kind"`
	ID        string                     `json:"id"`
	Operation json.RawMessage            `json:"operation"`
	Input     json.RawMessage            `json:"input"`
	Resources map[string]json.RawMessage `json:"resources"`
}

type fixtureFile struct {
	Resources map[string]json.RawMessage `json:"resources"`
	Cases     []json.RawMessage          `json:"cases"`
}

// members returns the text between the braces of a JSON object, so a request is built
// without reordering or rewriting the fixture's own members.
func members(object json.RawMessage) string {
	text := strings.TrimSpace(string(object))
	if len(text) < 2 || text[0] != '{' {
		return ""
	}
	return strings.TrimSpace(text[1 : len(text)-1])
}

func readResources(t *testing.T, root string, paths map[string]json.RawMessage) string {
	names := make([]string, 0, len(paths))
	for name := range paths {
		names = append(names, name)
	}
	sort.Strings(names)
	var out []string
	for _, name := range names {
		var path string
		if err := json.Unmarshal(paths[name], &path); err != nil {
			t.Fatalf("resource %s is not a path: %v", name, err)
		}
		body, err := os.ReadFile(filepath.Join(root, "..", path))
		if err != nil {
			t.Fatal(err)
		}
		key, _ := json.Marshal(name)
		out = append(out, string(key)+":"+strings.TrimSpace(string(body)))
	}
	return "{" + strings.Join(out, ",") + "}"
}

func TestFixtureCorpus(t *testing.T) {
	root := os.Getenv("UMF_FIXTURES_DIR")
	if root == "" {
		t.Skip("UMF_FIXTURES_DIR is not set; the shared corpus is not available outside a checkout")
	}
	var files []string
	err := filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
		if err == nil && !entry.IsDir() && strings.HasSuffix(path, ".cases.json") {
			files = append(files, path)
		}
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	sort.Strings(files)
	var digests []string
	var failures []string
	ran := 0
	for _, file := range files {
		body, err := os.ReadFile(file)
		if err != nil {
			t.Fatal(err)
		}
		var document fixtureFile
		if err := json.Unmarshal(body, &document); err != nil {
			t.Fatalf("%s: %v", file, err)
		}
		for _, raw := range document.Cases {
			var c fixtureCase
			if err := json.Unmarshal(raw, &c); err != nil {
				t.Fatalf("%s: %v", file, err)
			}
			if c.Kind != "operation" {
				continue
			}
			if hasLoneSurrogateEscape(raw) {
				t.Logf("skipping %s#%s: the JSON face refuses lone surrogates; the Rust corpus runs it", file, c.ID)
				continue
			}
			id := fmt.Sprintf("%s#%s", file, c.ID)
			request := `{"op":` + string(c.Operation)
			if input := members(c.Input); input != "" {
				request += "," + input
			}
			paths := document.Resources
			if c.Resources != nil {
				paths = c.Resources
			}
			if paths != nil {
				request += `,"resources":` + readResources(t, root, paths)
			}
			request += "}"
			observed, err := callRaw([]byte(request))
			if err != nil {
				t.Fatalf("%s: %v", id, err)
			}
			sum := sha256.Sum256(observed)
			digests = append(digests, hex.EncodeToString(sum[:])+"  "+id)
			text, _ := json.Marshal(string(observed))
			verdict, err := callRaw([]byte(`{"op":"fixtures/compare","case":` + string(raw) + `,"observed":` + string(text) + `}`))
			if err != nil {
				t.Fatalf("%s: %v", id, err)
			}
			ran++
			var envelope struct {
				Status string `json:"status"`
				Result struct {
					Pass        bool            `json:"pass"`
					Differences json.RawMessage `json:"differences"`
				} `json:"result"`
			}
			if err := json.Unmarshal(verdict, &envelope); err != nil {
				t.Fatalf("%s: %v", id, err)
			}
			if envelope.Status != "ok" {
				failures = append(failures, id+": comparison refused "+string(verdict))
			} else if !envelope.Result.Pass {
				failures = append(failures, id+": "+string(envelope.Result.Differences))
			}
		}
	}
	if ran == 0 {
		t.Fatal("no operation case ran")
	}
	if path := os.Getenv("UMF_DIGEST_FILE"); path != "" {
		if err := os.WriteFile(path, []byte(strings.Join(digests, "\n")+"\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if len(failures) > 0 {
		t.Fatalf("%d of %d cases failed:\n%s", len(failures), ran, strings.Join(failures, "\n"))
	}
	t.Logf("%d operation cases passed", ran)
}

type edgeCase struct {
	ID       string `json:"id"`
	Request  string `json:"request"`
	Envelope string `json:"envelope"`
	Status   string `json:"status"`
	Code     string `json:"code"`
	Path     string `json:"path"`
}

func TestJSONFaceEdgeCases(t *testing.T) {
	runEdgeCases(t, nil)
}

// TestJSONFaceDepthOnAGoroutineThread runs the depth cases, including the ones an
// operation walks, on a locked goroutine, whose thread has the smaller native stack.
func TestJSONFaceDepthOnAGoroutineThread(t *testing.T) {
	done := make(chan struct{})
	go func() {
		defer close(done)
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		runEdgeCases(t, func(id string) bool { return strings.HasPrefix(id, "depth-") })
	}()
	<-done
}

func runEdgeCases(t *testing.T, keep func(id string) bool) {
	root := os.Getenv("UMF_FIXTURES_DIR")
	if root == "" {
		t.Skip("UMF_FIXTURES_DIR is not set")
	}
	body, err := os.ReadFile(filepath.Join(root, "json-face", "edge-cases.json"))
	if err != nil {
		t.Fatal(err)
	}
	var document struct {
		Cases []edgeCase `json:"cases"`
	}
	if err := json.Unmarshal(body, &document); err != nil {
		t.Fatal(err)
	}
	if len(document.Cases) == 0 {
		t.Fatal("no edge cases")
	}
	for _, c := range document.Cases {
		if keep != nil && !keep(c.ID) {
			continue
		}
		got, err := callRaw([]byte(c.Request))
		if err != nil {
			t.Errorf("%s: %v", c.ID, err)
			continue
		}
		if c.Envelope != "" {
			if !bytes.Equal(got, []byte(c.Envelope)) {
				t.Errorf("%s: envelope\n got %s\nwant %s", c.ID, got, c.Envelope)
			}
			continue
		}
		var refusal struct {
			Status string `json:"status"`
			Code   string `json:"code"`
			Path   string `json:"path"`
		}
		if err := json.Unmarshal(got, &refusal); err != nil {
			t.Fatalf("%s: %v", c.ID, err)
		}
		if c.Status == "ok" {
			if refusal.Status != "ok" {
				t.Errorf("%s: got %s, want an ok envelope", c.ID, got)
			}
			continue
		}
		if refusal.Status != "error" || refusal.Code != c.Code || (c.Path != "" && refusal.Path != c.Path) {
			t.Errorf("%s: got %s, want code %s at %q", c.ID, got, c.Code, c.Path)
		}
	}
}
