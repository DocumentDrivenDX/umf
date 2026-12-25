#!/usr/bin/env bash
# Fails unless the C ABI archive exports exactly umf_abi_version, umf_call and umf_free from the
# umf-core-c object, and no other global symbol anywhere in it starts with umf_ or weft_.
set -euo pipefail

archive="${1:?usage: check-abi-symbols.sh <libumf_core_c.a>}"
expected=$'umf_abi_version\numf_call\numf_free'

# Strip the leading underscore Mach-O adds to C symbols.
listing="$(nm -g --defined-only -A "$archive" 2>/dev/null | sed -E 's/ _?([^ ]+)$/ \1/')"

own="$(printf '%s\n' "$listing" | grep -E 'umf_core_c-[0-9a-f]+\.[^:]*\.o:' | awk '{print $NF}' | grep -v -E '^_?(ZN|R)' | sort -u || true)"
if [ "$own" != "$expected" ]; then
  echo "exported symbols of the umf-core-c object differ from the ABI:" >&2
  echo "expected:" >&2; echo "$expected" >&2
  echo "found:" >&2; echo "$own" >&2
  exit 1
fi

stray="$(printf '%s\n' "$listing" | awk '{print $NF}' | grep -E '^(umf|weft)_' | sort -u | grep -v -x -F "$expected" || true)"
if [ -n "$stray" ]; then
  echo "unexpected umf_ or weft_ symbols in the archive:" >&2
  echo "$stray" >&2
  exit 1
fi
echo "exported symbols ok: $(echo "$expected" | tr '\n' ' ')"
