import type {Json,Validation} from '../../model/types';

export interface SecurityInspection extends Validation {source:Json;resolution?:Json}
