// SPDX-License-Identifier: MIT OR Apache-2.0
import manifest from '../../../spec/extensions/postgresql/package.json';
import type {ExtensionPackage} from '../../model/types';

export const POSTGRESQL_EXTENSION = 'umf.postgresql';
export const postgresqlPackage = manifest as unknown as ExtensionPackage;
