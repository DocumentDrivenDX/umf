// SPDX-License-Identifier: MIT OR Apache-2.0
import type {Json,Diagnostic} from '../../model/types';
import type {SecurityAccessResult} from './evaluate';

export interface SecurityPolicyV2LegacyAccess {
 source:Json;subset:'legacy-body-0.1';authority:false;
 result:SecurityAccessResult;diagnostics:readonly Diagnostic[];
}
