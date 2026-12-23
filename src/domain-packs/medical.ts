// SPDX-License-Identifier: MIT OR Apache-2.0
export type MedicalRow = Record<string, string | boolean | null>;
export type MedicalTables = Record<string, MedicalRow[]>;
export interface MedicalTerminologyRecord {
  system: string; release: string; code: string; display?: string; [key: string]: unknown;
}
