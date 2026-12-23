import {createPreparedJsonSchemaEngine} from '../../bindings/core/node/index.js';
import {createValidator as createRustFacade} from './loader-contract-validator';
export function createValidator(strict=true){return createRustFacade(createPreparedJsonSchemaEngine(),strict);}
