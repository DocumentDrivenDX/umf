import manifest from '../../spec/extensions/tablespec-cardinality/package.json';
import type {ExtensionPackage} from '../model/types';

export const TABLESPEC_CARDINALITY_EXTENSION='umf.tablespec.cardinality';
export const tableSpecCardinalityPackage=manifest as unknown as ExtensionPackage;
