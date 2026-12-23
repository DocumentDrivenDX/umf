import manifest from '../../spec/extensions/tablespec-relationships/package.json';
import type {ExtensionPackage} from '../model/types';

export const TABLESPEC_RELATIONSHIPS_EXTENSION='umf.tablespec.relationships';
export const tableSpecRelationshipsPackage=manifest as unknown as ExtensionPackage;
