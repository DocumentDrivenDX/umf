// SPDX-License-Identifier: MIT OR Apache-2.0
import {expect, test} from 'bun:test';
import {isDeepStrictEqual} from 'node:util';
import manifest from '../../spec/extensions/quality/package.json';
import schema from '../../spec/extensions/quality/schema.json';
import {Registry} from '../../src/registry/registry';
import {readDocument, writeDocument} from '../../src/model/document';
import {validateDocument} from '../../src/validation/document';
import type {Document, ExtensionPackage} from '../../src/model/types';

const QUALITY_ID = 'umf.quality';

const qualityRegistry = () => new Registry().register(manifest as ExtensionPackage);

type ModuleExtensions = NonNullable<Document['modules'][number]['extensions']>;

const moduleExtensions = (doc: Document, index: number): ModuleExtensions => {
  const extensions = doc.modules[index]?.extensions;
  if (!extensions) throw new Error(`Module at index ${index} must carry extensions`);
  return extensions;
};

const validDocument = (): Document => ({
  umf: '0.10.0',
  id: 'orders-quality',
  vocabularies: {
    [QUALITY_ID]: {version: '0.1.0'},
    future: {version: '1.0.0'},
  },
  modules: [
    {
      id: 'orders',
      namespace: 'analytics.orders',
      extensions: {
        [QUALITY_ID]: {
          expectations: [
            {
              id: 'orders-row-count',
              expectationType: 'expect_table_row_count_to_be_between',
              kwargs: {min_value: 1, max_value: 1000000},
              stage: 'ingested',
              severity: 'error',
              tags: ['completeness', 'volume'],
              description: 'Ensure table is non-empty after ingestion',
              meta: {owner: 'data-platform'},
            },
            {
              id: 'orders-unique-key',
              expectationType: 'expect_compound_columns_to_be_unique',
              kwargs: {column_list: ['order_id']},
              stage: 'any',
              severity: 'critical',
            },
          ],
          baseline: {
            generatedBy: 'umf-quality-profiler',
            profileVersion: '0.1.0',
            generatedAt: '2026-12-08T00:00:00Z',
          },
          futureSuiteField: {retained: true},
        },
        future: {customQualitySetting: 'keep'},
      },
      elements: [
        {
          id: 'order_id',
          kind: 'field',
          scalarType: 'string',
          extensions: {
            [QUALITY_ID]: {
              expectations: [
                {
                  id: 'order-id-not-null',
                  expectationType: 'expect_column_values_to_not_be_null',
                  kwargs: {},
                  stage: 'raw',
                  severity: 'info',
                },
                {
                  id: 'order-id-pattern',
                  expectationType: 'expect_column_values_to_match_regex',
                  kwargs: {regex: '^ORD-[0-9]+$'},
                  stage: 'curated',
                  severity: 'warning',
                },
              ],
              contextualNullability: {
                raw_landing: true,
                ingested_snapshot: false,
                curated_export: false,
              },
              futureElementField: {preserved: 1},
            },
          },
        },
      ],
    },
  ],
});

test('quality package manifest matches standalone schema and validates suites and contextual nullability across JSON and YAML', () => {
  expect(isDeepStrictEqual(manifest.schema, schema)).toBe(true);
  const registry = qualityRegistry();
  const source = validDocument();

  const validation = validateDocument(source, registry);
  expect(validation.valid).toBe(true);

  for (const format of ['json', 'yaml'] as const) {
    const roundTripped = readDocument(writeDocument(source, format), format);
    expect(roundTripped).toEqual(source);
    expect(validateDocument(roundTripped, registry).valid).toBe(true);
  }
});

test('invalid severity, stage, contextualNullability values, scope, and missing expectationType fail validation', () => {
  const registry = qualityRegistry();

  const invalidModulePayloads: unknown[] = [
    {},
    {
      expectations: [
        {
          id: 'missing-type',
          kwargs: {},
        },
      ],
    },
    {
      expectations: [
        {
          id: 'bad-severity',
          expectationType: 'expect_column_values_to_not_be_null',
          kwargs: {},
          severity: 'fatal',
        },
      ],
    },
    {
      expectations: [
        {
          id: 'bad-stage',
          expectationType: 'expect_column_values_to_not_be_null',
          kwargs: {},
          stage: 'gold',
        },
      ],
    },
    {
      expectations: [
        {
          expectationType: 'expect_column_values_to_not_be_null',
          kwargs: {},
        },
      ], // missing id
    },
  ];

  for (const payload of invalidModulePayloads) {
    const doc = validDocument();
    moduleExtensions(doc, 0)[QUALITY_ID] = payload as ModuleExtensions[string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }

  const invalidElementPayloads: unknown[] = [
    {contextualNullability: {batch_ingest: 'false'}}, // non-boolean value
    {contextualNullability: {'': true}}, // empty context key
  ];

  for (const payload of invalidElementPayloads) {
    const doc = validDocument();
    doc.modules[0]!.elements[0]!.extensions[QUALITY_ID] = payload as Document['modules'][number]['elements'][number]['extensions'][string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }

  const wrongScope = validDocument();
  wrongScope.extensions = {
    [QUALITY_ID]: {
      expectations: [
        {
          id: 'doc-level',
          expectationType: 'expect_table_row_count_to_be_between',
          kwargs: {min_value: 1},
        },
      ],
    },
  };
  const scopeResult = validateDocument(wrongScope, registry);
  expect(scopeResult.valid).toBe(false);
  expect(scopeResult.diagnostics.some(d => d.code === 'EXTENSION_SCOPE')).toBe(true);
});

test('unknown vocabularies and unknown quality members are preserved losslessly', () => {
  const registry = qualityRegistry();
  const source = validDocument();

  for (const format of ['json', 'yaml'] as const) {
    const restored = readDocument(writeDocument(source, format), format);
    expect(restored.vocabularies.future).toEqual({version: '1.0.0'});
    expect(moduleExtensions(restored, 0).future).toEqual({customQualitySetting: 'keep'});

    const modQuality = moduleExtensions(restored, 0)[QUALITY_ID] as Record<string, unknown>;
    expect(modQuality.futureSuiteField).toEqual({retained: true});
    const elQuality = restored.modules[0]!.elements[0]!.extensions[QUALITY_ID] as Record<string, unknown>;
    expect(elQuality.futureElementField).toEqual({preserved: 1});

    const result = validateDocument(restored, registry);
    expect(result.valid).toBe(true);
    expect(result.complete).toBe(false);
  }
});
