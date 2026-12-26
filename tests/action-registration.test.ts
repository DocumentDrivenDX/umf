// SPDX-License-Identifier: MIT OR Apache-2.0
import {test,expect} from 'bun:test';
import cases from '../fixtures/action-registration/cases.json';
import type {Document} from '../src/model/types';
import {Registry,registerActions,validateDocument} from '../src/index-node-v4';

test.each(cases)('registerActions diagnostics match the shared case $name',({document,diagnostics})=>{
 expect(validateDocument(document as unknown as Document,registerActions(new Registry())).diagnostics).toEqual(diagnostics as never);
});
