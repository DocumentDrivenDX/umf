// SPDX-License-Identifier: MIT OR Apache-2.0
//! Truss storage logic as pure functions, reached through the one request dispatch of `umf-core-wire`.

/// The exact-value transport contract version Truss's CONTRACT-010 declares (ADR-015 D9).
pub const WIRE_CONTRACT_VERSION: &str = "truss-value/0.1.0";

#[cfg(test)]
mod tests {
    use super::WIRE_CONTRACT_VERSION;

    #[test]
    fn wire_version_is_the_contract_value() {
        assert_eq!(WIRE_CONTRACT_VERSION, "truss-value/0.1.0");
    }
}
