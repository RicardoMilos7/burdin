export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type CarrotCallErrorCode = 'CONFIGURATION' | 'ARGUMENTS' | 'INPUT_LIMIT'
    | 'OUTPUT_LIMIT' | 'SPAWN' | 'TIMEOUT' | 'CARROT_ERROR' | 'RESULT' | 'IO';

export declare class CarrotCallError extends Error {
    readonly code: CarrotCallErrorCode;
    constructor(code: CarrotCallErrorCode, message: string, cause?: unknown);
}

export declare class CarrotModule {
    constructor(executable: string, options?: { timeoutMs?: number });
    bind(name: string): (args?: object) => Promise<Json>;
    call(name: string, args?: object): Promise<Json>;
}

export interface ExportSchema {
    version: 1;
    language: 'javascript';
    module: string;
    functions: ReadonlyArray<{
        name: string;
        parameters: ReadonlyArray<{ name: string; type: string }>;
        result: string;
    }>;
}

export declare function createBindings(executable: string, schema: ExportSchema,
    options?: { timeoutMs?: number }): Readonly<Record<string, (args?: object) => Promise<Json>>>;
