// SPDX-License-Identifier: MIT OR Apache-2.0
import type {Json,Validation} from '../../model/types';

export interface SecurityInspection extends Validation {source:Json;resolution?:Json}
