#!/usr/bin/env bash
# Fails unless the umf-core-c object of the C ABI archive (built with the release-c profile)
# exports exactly umf_abi_version, umf_call, umf_free and rust_eh_personality, and no other global
# symbol anywhere in the archive starts with umf_ or weft_.
# DW.ref.* are ELF-only exception-table references to rust_eh_personality and are ignored.
# Scope: the archive also carries about 2,000 C globals from the bundled libpg_query (palloc,
# pg_query_* and others), so "every global starts with umf_" cannot hold for any archive; only
# the own object and the umf_/weft_ prefixes are checked.
set -euo pipefail

archive="${1:?usage: check-abi-symbols.sh <libumf_core_c.a>}"
abi=$'umf_abi_version\numf_call\numf_free'
expected="$(printf '%s\n%s\n' "$abi" rust_eh_personality | sort)"

# Strip the leading underscore Mach-O adds to C symbols.
listing="$(nm -g --defined-only -A "$archive" 2>/dev/null | sed -E 's/ _?([^ ]+)$/ \1/')"

own="$(printf '%s\n' "$listing" | grep -E 'umf_core_c-[0-9a-f]+\.[^:]*\.o:' | awk '{print $NF}' | grep -v -E '^_?(ZN|R)|^DW\.ref\.' | sort -u || true)"
if [ "$own" != "$expected" ]; then
  echo "exported symbols of the umf-core-c object differ from the ABI:" >&2
  echo "expected:" >&2; echo "$expected" >&2
  echo "found:" >&2; echo "$own" >&2
  exit 1
fi

stray="$(printf '%s\n' "$listing" | awk '{print $NF}' | grep -E '^(umf|weft)_' | sort -u | grep -v -x -F "$abi" || true)"
if [ -n "$stray" ]; then
  echo "unexpected umf_ or weft_ symbols in the archive:" >&2
  echo "$stray" >&2
  exit 1
fi
echo "exported symbols ok: $(echo "$expected" | tr '\n' ' ')"
