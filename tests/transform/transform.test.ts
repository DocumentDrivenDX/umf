// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect, test} from 'bun:test';
import {isDeepStrictEqual} from 'node:util';
import manifest from '../../spec/extensions/transform/package.json';
import schema from '../../spec/extensions/transform/schema.json';
import {Registry} from '../../src/registry/registry';
import {readDocument, writeDocument} from '../../src/model/document';
import {validateDocument} from '../../src/validation/document';
import type {Document, ExtensionPackage} from '../../src/model/types';

const TRANSFORM_ID = 'umf.transform';

const transformRegistry = () => new Registry().register(manifest as ExtensionPackage);

const validDocument = (): Document => ({
  umf: '0.10.0',
  id: 'orders-pipeline',
  vocabularies: {
    [TRANSFORM_ID]: {version: '0.1.0'},
    future: {version: '2.0.0'},
  },
  modules: [
    {
      id: 'orders_curated',
      namespace: 'analytics.orders',
      extensions: {
        [TRANSFORM_ID]: {
          stage: 'curated',
          source: {
            kind: 'delimited',
            location: 's3://example-bucket/landing/orders/',
            pattern: '*.csv',
            secretReference: {scope: 'ingest-secrets', key: 'landing-ro'},
            delimiter: ',',
            header: true,
            encoding: 'utf-8',
            projection: ['order_id', 'ordered_on', 'total_amount'],
            futureSourceMeta: {compression: 'gzip'},
          },
          ingestion: {
            mode: 'merge',
            keyFields: [{module: 'orders_curated', element: 'order_id'}],
            exclusionRules: ['status != "VOID"'],
            postUpsertRules: ['refresh_stats'],
            partitionBy: ['ordered_on'],
          },
          dependencies: [
            'orders_raw',
            {module: 'customers_curated', element: 'Customer', role: 'lookup'},
          ],
          output: {
            format: 'delta',
            schemaName: 'curated',
            tableName: 'orders',
          },
          futureModuleExtension: {retained: true},
        },
        future: {customPipelineHint: 'preserve-me'},
      },
      elements: [
        {
          id: 'order_id',
          kind: 'field',
          scalarType: 'string',
          extensions: {},
        },
        {
          id: 'ordered_on',
          kind: 'field',
          scalarType: 'date',
          extensions: {
            [TRANSFORM_ID]: {
              castFormat: {
                pattern: 'yyyy-MM-dd',
                dialect: 'spark-datetime',
                failurePolicy: 'reject',
              },
              fallbackFormats: [
                {pattern: 'MM/dd/yyyy', dialect: 'spark-datetime'},
                'yyyyMMdd',
              ],
              derivation: {
                expression: 'coalesce(src_a_date, src_b_date)',
                candidates: [
                  {
                    sourceRef: {module: 'orders_raw_a', element: 'order_date'},
                    priority: 1,
                    condition: 'order_date IS NOT NULL',
                  },
                  {
                    sourceRef: {module: 'orders_raw_b', element: 'created_date'},
                    priority: 2,
                  },
                ],
                joinVia: 'order_id',
                survivorship: {
                  strategy: 'highest_priority',
                  orderBy: 'ingested_at DESC',
                  priorityOrder: ['orders_raw_a', 'orders_raw_b'],
                },
              },
              futureElementMeta: {lineageTag: 'v1'},
            },
            future: {domainHint: 'calendar-date'},
          },
        },
      ],
    },
  ],
});

test('transform package manifest matches standalone schema and validates module and element payloads across JSON and YAML', () => {
  expect(isDeepStrictEqual(manifest.schema, schema)).toBe(true);
  const registry = transformRegistry();
  const source = validDocument();

  const validation = validateDocument(source, registry);
  expect(validation.valid).toBe(true);

  for (const format of ['json', 'yaml'] as const) {
    const roundTripped = readDocument(writeDocument(source, format), format);
    expect(roundTripped).toEqual(source);
    expect(validateDocument(roundTripped, registry).valid).toBe(true);
  }
});

test('invalid stage, source kind, survivorship strategy, scope, and missing required fields fail validation', () => {
  const registry = transformRegistry();

  const invalidModulePayloads: unknown[] = [
    {},
    {source: {kind: 'parquet'}}, // missing required stage
    {stage: 'bronze'}, // invalid stage
    {stage: 'raw', source: {location: 's3://bucket/a'}}, // missing required source.kind
    {stage: 'raw', source: {kind: 'xml'}}, // invalid source.kind
    {stage: 'ingested', ingestion: {keyFields: ['id']}}, // missing required ingestion.mode
    {stage: 'ingested', ingestion: {mode: 'upsert'}}, // invalid ingestion.mode
    {stage: 'curated', castFormat: 'yyyy-MM-dd'}, // mixing module and element keys
  ];

  for (const payload of invalidModulePayloads) {
    const doc = validDocument();
    doc.modules[0]!.extensions[TRANSFORM_ID] = payload as Document['modules'][number]['extensions'][string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }

  const invalidElementPayloads: unknown[] = [
    {},
    {castFormat: ''}, // empty pattern string
    {castFormat: {dialect: 'spark-datetime'}}, // missing required pattern
    {derivation: {}}, // empty derivation
    {derivation: {candidates: [{priority: 1}]}}, // missing required sourceRef
    {derivation: {survivorship: {orderBy: 'ts'}}}, // missing required strategy
    {derivation: {survivorship: {strategy: 'magic'}}}, // invalid strategy
    {stage: 'curated', castFormat: 'yyyy-MM-dd'}, // mixing module and element keys
  ];

  for (const payload of invalidElementPayloads) {
    const doc = validDocument();
    doc.modules[0]!.elements[1]!.extensions[TRANSFORM_ID] = payload as Document['modules'][number]['elements'][number]['extensions'][string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }

  const wrongScope = validDocument();
  wrongScope.extensions = {[TRANSFORM_ID]: {stage: 'raw'}};
  const scopeResult = validateDocument(wrongScope, registry);
  expect(scopeResult.valid).toBe(false);
  expect(scopeResult.diagnostics.some(d => d.code === 'EXTENSION_SCOPE')).toBe(true);
});

test('unknown vocabularies and unknown extension members are preserved losslessly', () => {
  const registry = transformRegistry();
  const source = validDocument();

  for (const format of ['json', 'yaml'] as const) {
    const restored = readDocument(writeDocument(source, format), format);
    expect(restored.vocabularies.future).toEqual({version: '2.0.0'});
    expect(restored.modules[0]!.extensions.future).toEqual({customPipelineHint: 'preserve-me'});
    expect(restored.modules[0]!.elements[1]!.extensions.future).toEqual({domainHint: 'calendar-date'});

    const modTransform = restored.modules[0]!.extensions[TRANSFORM_ID] as Record<string, unknown>;
    expect(modTransform.futureModuleExtension).toEqual({retained: true});
    const elTransform = restored.modules[0]!.elements[1]!.extensions[TRANSFORM_ID] as Record<string, unknown>;
    expect(elTransform.futureElementMeta).toEqual({lineageTag: 'v1'});

    const result = validateDocument(restored, registry);
    expect(result.valid).toBe(true);
    expect(result.complete).toBe(false);
  }
});
