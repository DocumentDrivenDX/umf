import manifest from '../../spec/extensions/sqlserver-cardinality/package.json';
import type {ExtensionPackage} from '../model/types';

export const SQLSERVER_CARDINALITY_EXTENSION='umf.sqlserver.cardinality';
export const sqlserverCardinalityPackage=manifest as unknown as ExtensionPackage;
