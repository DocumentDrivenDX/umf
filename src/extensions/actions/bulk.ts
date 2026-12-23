import type {ActionPlanArtifact,ActionPlanDiagnostic} from './plan-types';
export interface BulkOutcomeValidation {valid:boolean;source:ActionPlanArtifact;diagnostics:ActionPlanDiagnostic[]}
