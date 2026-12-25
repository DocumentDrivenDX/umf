// SPDX-License-Identifier: MIT OR Apache-2.0
//! Truss storage logic as pure functions, reached through the one request dispatch of `umf-core-wire`.

/// The contract versions the shared logic reports (ADR-015 D9), as `(name, version)` in a fixed order.
pub const CONTRACT_VERSIONS: [(&str, &str); 4] = [
    ("storage", "truss.storage/1"),
    ("umfk1", "umf.key-tuple/1"),
    ("recordEvaluation", "umf.record-evaluation/1"),
    ("wire", "CONTRACT-010/1"),
];

#[cfg(test)]
mod tests {
    use super::CONTRACT_VERSIONS;

    #[test]
    fn versions_are_named_once() {
        let mut names: Vec<_> = CONTRACT_VERSIONS.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CONTRACT_VERSIONS.len());
    }
}
