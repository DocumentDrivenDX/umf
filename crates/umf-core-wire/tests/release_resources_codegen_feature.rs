// SPDX-License-Identifier: MIT OR Apache-2.0
#![cfg(feature = "codegen")]

#[test]
fn accessor_is_reachable_through_the_codegen_feature() {
    let mut ctx = umf_core::Context::catalog();
    let resources = umf_codegen::CodegenResources::release(&mut ctx).unwrap();
    let _engine = umf_codegen::CodegenEngine::new(&resources);
    umf_codegen::CodegenResources::release_with_sagas(&mut ctx).unwrap();
    assert_eq!(umf_codegen::release_resources().len(), 10);
    assert_eq!(umf_codegen::release_manifest_sha256().len(), 64);
}
