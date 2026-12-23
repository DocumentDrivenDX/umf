import manifest from '../../spec/extensions/avro-relationships/package.json';
import type {ExtensionPackage} from '../model/types';

export const AVRO_RELATIONSHIPS_EXTENSION='umf.avro.relationships';
export const avroRelationshipsPackage=manifest as unknown as ExtensionPackage;
