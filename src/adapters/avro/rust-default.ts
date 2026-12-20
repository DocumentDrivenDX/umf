// SPDX-License-Identifier: MIT OR Apache-2.0
import type {AvroFieldMetadata,AvroNodeEditProposal,AvroPayload} from './index';
import type {Diagnostic, Document, ExtensionPackage, Json, Validation} from '../../model/types';
import type {NativeJson} from '../json-schema/tree';
import type {Registry} from '../../registry/registry';
import {UmfError} from '../../model/errors';
import {AVRO_EXTENSION, avroPackage} from './package';

type EditAvroNode = (document: Document, path: string, text: string, dependencyId?: string | undefined) => Document;
type ExportAvroBundle = (document: Document) => { schema: string; dependencies: { id: string; schema: string; }[]; source: Document; diagnostics: Diagnostic[]; };
type ExportAvroSchema = (document: Document) => string;
type GetAvroFieldMetadata = (document: Document) => AvroFieldMetadata[];
type GetAvroNode = (document: Document, path: string, dependencyId?: string | undefined) => NativeJson;
type ImportAvroSchema = (text: string, options: { id: string; dependencies?: { id: string; schema: string; }[]; }) => Document;
type InspectAvro = (document: Document) => Validation;
type ProposeAvroNodeEdit = (input: Document, path: string, text: string, dependencyId?: string | undefined) => AvroNodeEditProposal;

/** One native inspection phase inside the alternate umf-r5-avro-candidate report. */
interface CandidateInspection {
  valid: boolean;
  complete: boolean;
  diagnostics: Diagnostic[];
}

/** Opt-in `umf-r5-avro-candidate/0.1.0` envelope returned by the Rust core operation. */
interface RustAvroCandidateReport {
  profile: string;
  status: 'candidate';
  source: Document;
  document: Document;
  edit: {path: string; dependencyId?: string; replacement: NativeJson};
  admission: {source: CandidateInspection; candidate: CandidateInspection};
  nativeInspection: {source: CandidateInspection; candidate: CandidateInspection};
}

/** Pointer segment escaping used by the native inspection profiles (~ -> ~0, / -> ~1). */
function pointerSegment(segment: string): string {
  return segment.replace(/~/g, '~0').replace(/\//g, '~1');
}

/** True when an exact numeric token still fits the host JavaScript integer range. */
function withinExactJsRange(token: string): boolean {
  const digits = token.startsWith('-') ? token.slice(1) : token;
  if (!/^\d+$/.test(digits)) return true;
  return BigInt(digits) <= 9007199254740991n;
}

/**
 * Mirror of the SDK profile's augment_compiler_failures: structural failures
 * the avsc 5.7.9 compiler class refuses are additionally reported as
 * AVRO_VALIDATOR_LIMIT so the bounded profile never claims a compiler ran.
 */
function compilerFailureAugmentation(diagnostics: Diagnostic[]): Diagnostic[] {
  const out: Diagnostic[] = [...diagnostics];
  for (const diagnostic of diagnostics) {
    if (diagnostic.code === 'AVRO_UNRESOLVED_NAME' || diagnostic.code === 'AVRO_DUPLICATE_NAME') {
      out.push({
        code: 'AVRO_VALIDATOR_LIMIT',
        path: diagnostic.path,
        message: 'Native schema could not be interpreted by the bounded validation profile; retained exactly',
        severity: 'warning',
      });
    }
  }
  return out;
}

/**
 * Mirror of the SDK profile's inspect_native_interpretation: scan the retained
 * native trees of the proposal document for integer tokens beyond the host
 * JavaScript range, which stay exact in the native tree but cannot be
 * interpreted here.
 */
function exactTokenFindings(document: Document | undefined): Diagnostic[] {
  const out: Diagnostic[] = [];
  const scan = (node: unknown, path: string): void => {
    if (node === null || typeof node !== 'object') return;
    const tagged = node as {kind?: string; value?: string; items?: unknown[]; members?: Record<string, unknown>};
    if (tagged.kind === 'number') {
      if (!withinExactJsRange(String(tagged.value))) {
        out.push({
          code: 'AVRO_NUMERIC',
          path,
          message: 'Exact native tokens retained; host interpretation is unavailable',
          severity: 'warning',
        });
      }
      return;
    }
    if (tagged.kind === 'array') {
      (tagged.items ?? []).forEach((item, index) => scan(item, `${path}/${index}`));
      return;
    }
    if (tagged.kind === 'object') {
      for (const [key, value] of Object.entries(tagged.members ?? {})) {
        scan(value, `${path}/${pointerSegment(key)}`);
      }
    }
  };
  const payloadRoots: Array<{root?: unknown; dependencies?: unknown[]}> = [];
  for (const module of document?.modules ?? []) {
    if (module.id !== 'schema') continue;
    for (const element of module.elements ?? []) {
      if (element.id !== 'schema') continue;
      const payload = element.extensions?.[AVRO_EXTENSION] as {root?: unknown; dependencies?: unknown[]} | undefined;
      if (payload) payloadRoots.push(payload);
    }
  }
  for (const payload of payloadRoots) {
    scan(payload.root, '/root');
    (payload.dependencies ?? []).forEach((dependency: any, dependencyIndex: number) => {
      scan(dependency?.root ?? dependency, `/dependencies/${dependencyIndex}/root`);
    });
  }
  return out;
}

export interface AvroNativeFamilyEngine {
  avro: {
    import(fields: {source: string; id: string; dependencies?: {id: string; schema: string}[]}): unknown;
    inspect(fields: {document: Document}): unknown;
    inspectPayload(fields: {payload: Json}): unknown;
    fields(fields: {root: NativeJson; dependencies?: {id: string; root: NativeJson}[]}): unknown;
    export(fields: {document: Document}): unknown;
    exportBundle(fields: {document: Document}): unknown;
    getNode(fields: {document: Document; path: string; dependencyId?: string}): unknown;
    editNode(fields: {document: Document; path: string; replacementJson: string; dependencyId?: string}): unknown;
    proposeNodeEdit(fields: {document: Document; path: string; replacementJson: string; dependencyId?: string}): unknown;
  };
}

type NativeErrorGuard = (error: unknown) => boolean;
const CONTROL_CODES = new Set([
  'RESOURCE_LIMIT', 'CANCELLED', 'METER_FAILURE', 'CANCELLATION_CHECK_FAILURE',
  'CLOCK_CAPABILITY_REQUIRED', 'DEADLINE', 'DEADLINE_EXCEEDED',
]);

function avroPayload(document: Document): AvroPayload {
  const schema = document.modules.find((module) => module.id === 'schema');
  const element = schema?.elements.find((entry) => entry.id === 'schema');
  const value = element?.extensions[AVRO_EXTENSION];
  if (!value || typeof value !== 'object') throw new UmfError('AVRO_PAYLOAD', 'Missing Avro payload');
  return value as unknown as AvroPayload;
}

/** Preserve the current synchronous Avro API over the closed Rust family dispatcher. */
export function createAvroRustDefault(
  engine: AvroNativeFamilyEngine,
  isNativeUmfCoreError: NativeErrorGuard = () => false,
  createRegistry: () => Registry,
) {
  const call = <T>(operation: () => unknown): T => {
    try {
      return operation() as T;
    } catch (error) {
      if (!isNativeUmfCoreError(error)) throw error;
      const native = error as {code?: unknown; message?: unknown; path?: unknown};
      if (typeof native.code !== 'string' || CONTROL_CODES.has(native.code)) throw error;
      if (native.code === 'REQUEST' || native.code === 'JSON_SCHEMA_SYNTAX' || native.code.startsWith('AVRO_')) {
        throw new UmfError(native.code, String(native.message ?? ''), typeof native.path === 'string' ? native.path : '');
      }
      throw error;
    }
  };
  const admittedPayload = (document: Document): AvroPayload => {
    // Archive admission and Avro interpretation are separate Rust operations.
    // Reading the root checks the UMF envelope and tagged native tree without
    // turning an unresolved/invalid native schema into a failed archive import.
    call<NativeJson>(() => engine.avro.getNode({document, path: ''}));
    return avroPayload(document);
  };

  return Object.freeze({
    avroRegistry(): Registry {
      return createRegistry().register(avroPackage as unknown as ExtensionPackage, (payload) =>
        call<Diagnostic[]>(() => engine.avro.inspectPayload({payload})),
      );
    },
    inspectAvro(document: Parameters<InspectAvro>[0]): ReturnType<InspectAvro> {
      return call<ReturnType<InspectAvro>>(() => engine.avro.inspect({document}));
    },
    importAvroSchema(
      text: Parameters<ImportAvroSchema>[0],
      options: Parameters<ImportAvroSchema>[1],
    ): ReturnType<ImportAvroSchema> {
      const {id, dependencies} = options;
      const document = call<ReturnType<ImportAvroSchema>>(() => engine.avro.import({source: text, id, ...(dependencies === undefined ? {} : {dependencies})}));
      admittedPayload(document);
      return document;
    },
    getAvroFieldMetadata(document: Parameters<GetAvroFieldMetadata>[0]): AvroFieldMetadata[] {
      const payload = admittedPayload(document);
      return call<AvroFieldMetadata[]>(() => engine.avro.fields({
        root: payload.root,
        ...(payload.dependencies === undefined ? {} : {dependencies: payload.dependencies}),
      }));
    },
    exportAvroSchema(document: Parameters<ExportAvroSchema>[0]): ReturnType<ExportAvroSchema> {
      admittedPayload(document);
      return call<ReturnType<ExportAvroSchema>>(() => engine.avro.export({document}));
    },
    exportAvroBundle(document: Parameters<ExportAvroBundle>[0]): ReturnType<ExportAvroBundle> {
      admittedPayload(document);
      return call<ReturnType<ExportAvroBundle>>(() => engine.avro.exportBundle({document}));
    },
    getAvroNode(
      document: Parameters<GetAvroNode>[0],
      path: Parameters<GetAvroNode>[1],
      dependencyId?: Parameters<GetAvroNode>[2],
    ): ReturnType<GetAvroNode> {
      admittedPayload(document);
      return call<ReturnType<GetAvroNode>>(() => engine.avro.getNode({document, path, ...(dependencyId === undefined ? {} : {dependencyId})}) as NativeJson);
    },
    editAvroNode(
      document: Parameters<EditAvroNode>[0],
      path: Parameters<EditAvroNode>[1],
      text: Parameters<EditAvroNode>[2],
      dependencyId?: Parameters<EditAvroNode>[3],
    ): ReturnType<EditAvroNode> {
      admittedPayload(document);
      return call<ReturnType<EditAvroNode>>(() => engine.avro.editNode({document, path, replacementJson: text, ...(dependencyId === undefined ? {} : {dependencyId})}));
    },
    proposeAvroNodeEdit(
      document: Parameters<ProposeAvroNodeEdit>[0],
      path: Parameters<ProposeAvroNodeEdit>[1],
      text: Parameters<ProposeAvroNodeEdit>[2],
      dependencyId?: Parameters<ProposeAvroNodeEdit>[3],
    ): ReturnType<ProposeAvroNodeEdit> {
      admittedPayload(document);
      const report = call<RustAvroCandidateReport>(() => engine.avro.proposeNodeEdit({document, path, replacementJson: text, ...(dependencyId === undefined ? {} : {dependencyId})}));
      // CONTRACT-007 keeps the opt-in Rust core operation on the alternate
      // umf-r5-avro-candidate/0.1.0 envelope, while this public method ships
      // node-edit-proposal.schema.json with exactly status, source, document,
      // validation and edit members. Map the alternate result onto the shipping
      // proposal schema without re-running an inspector: the report already
      // carries the bounded structural inspection of the candidate tree.
      // validation.valid reports candidate UMF/payload admission, which the
      // proposal schema pins to true because a returned candidate is admitted,
      // not certified (CONTRACT-007); error-severity inspection findings stay
      // visible in diagnostics and keep complete false, so nothing is silently
      // hidden behind the fixed valid member. The SDK profile's compiler-failure
      // augmentation (AVRO_VALIDATOR_LIMIT) and exact-token findings
      // (AVRO_NUMERIC) live above the transport, so mirror them here from the
      // same retained evidence the report carries.
      const inspection = report.nativeInspection.candidate;
      const diagnostics = compilerFailureAugmentation(inspection.diagnostics);
      if (inspection.valid) {
        diagnostics.push(...exactTokenFindings(report.document));
      }
      return {
        status: 'candidate',
        source: report.source,
        document: report.document,
        validation: {
          valid: report.admission.candidate.valid,
          complete: inspection.complete,
          diagnostics,
        },
        edit: report.edit,
      };
    },
  });
}
