// SPDX-License-Identifier: MIT OR Apache-2.0
/** Intel Macs are dropped (ADR-006, amendment of 2026-12-12): every Node and Bun entry of the package stops here. */
export function refuseIntelMac(platform = process.platform, arch = process.arch) {
  if (platform === 'darwin' && arch === 'x64') {
    throw new Error('Intel Macs are not supported by UMF; on an Apple silicon Mac, use the arm64 build of Node or Bun.');
  }
}
