export declare function selectRuntime(platform?: string, arch?: string, env?: Record<string, string | undefined>): 'native' | 'wasm';
export declare const NATIVE_ONLY_OPERATIONS: readonly string[];
export declare function refuseNativeOnly(UmfError: new (code: string, message: string) => Error, operation: string): () => never;
export declare function loadLoaderContractValidator(): Promise<{createValidator: unknown}>;
export declare function loadPublicApi(): Promise<Record<string, unknown>>;
