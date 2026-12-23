// SPDX-License-Identifier: MIT OR Apache-2.0
import type {CoreElementQuery,CoreElementSelection} from '../model/selection-types';
import type {Document} from '../model/types';
import type {Registry} from '../registry/registry';

export interface CoreElementSelectionRustEngine {
 selectCoreElements(source:unknown,query:unknown,registry?:Registry):unknown;
}

export function bindCoreElementSelectionRust(engine:CoreElementSelectionRustEngine) {
 return Object.freeze({
  selectCoreElements(source:Document,query:CoreElementQuery,registry:Registry|undefined=undefined):CoreElementSelection {
   return engine.selectCoreElements(source,query,registry) as CoreElementSelection;
  },
 });
}
