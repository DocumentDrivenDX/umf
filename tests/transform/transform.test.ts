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

type ModuleExtensions = NonNullable<Document['modules'][number]['extensions']>;

const moduleExtensions = (doc: Document, index: number): ModuleExtensions => {
  const extensions = doc.modules[index]?.extensions;
  if (!extensions) throw new Error(`Module at index ${index} must carry extensions`);
  return extensions;
};

const validDocument = (): Document => ({
  umf: '0.10.0',
  id: 'orders-pipeline',
  vocabularies: {
    [TRANSFORM_ID]: {version: '0.2.0'},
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
    moduleExtensions(doc, 0)[TRANSFORM_ID] = payload as ModuleExtensions[string];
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
    expect(moduleExtensions(restored, 0).future).toEqual({customPipelineHint: 'preserve-me'});
    expect(restored.modules[0]!.elements[1]!.extensions.future).toEqual({domainHint: 'calendar-date'});

    const modTransform = moduleExtensions(restored, 0)[TRANSFORM_ID] as Record<string, unknown>;
    expect(modTransform.futureModuleExtension).toEqual({retained: true});
    const elTransform = restored.modules[0]!.elements[1]!.extensions[TRANSFORM_ID] as Record<string, unknown>;
    expect(elTransform.futureElementMeta).toEqual({lineageTag: 'v1'});

    const result = validateDocument(restored, registry);
    expect(result.valid).toBe(true);
    expect(result.complete).toBe(false);
  }
});

// 0.2.0: members the umf-transform compiler reads to shape curated and gold models.
const compilerDocument = (): Document => ({
  umf: '0.10.0',
  id: 'orders-gold',
  vocabularies: {[TRANSFORM_ID]: {version: '0.2.0'}},
  modules: [
    {
      id: 'orders_ingested',
      namespace: 'analytics.orders',
      extensions: {
        [TRANSFORM_ID]: {
          stage: 'ingested',
          nodeId: 'ingested_orders',
          output: {tableName: 'orders'},
          source: {
            kind: 'parquet',
            relation: 'raw_orders',
            orderBy: ['_load_ts', 'ingested_at'],
            external: true,
          },
          columns: [
            {name: 'order_total', sourceColumn: 'TOTAL', castFormat: '#,##0.00', fallbackFormats: ['0.00']},
            {name: 'order_day', expression: 'CAST(ordered_at AS DATE)'},
          ],
          foreignKeys: [
            {column: 'customer_id', referencesTable: 'customers', referencesColumn: 'customer_id'},
            {column: 'region_id', referencesTable: 'regions', referencesColumn: 'region_id', crossPipeline: true},
          ],
          legacyTableSpec: {
            domainTypes: {order_total: 'currency_amount'},
            domainTypeDefinitions: {currency_amount: {description: 'Amount in the order currency.'}},
          },
        },
      },
      elements: [
        {
          id: 'order_id',
          kind: 'field',
          scalarType: 'string',
          extensions: {[TRANSFORM_ID]: {sourceColumn: 'ORDER_ID'}},
        },
        {
          id: 'order_total',
          kind: 'field',
          scalarType: 'decimal',
          extensions: {},
        },
      ],
    },
    {
      id: 'customer_orders',
      namespace: 'analytics.gold',
      extensions: {
        [TRANSFORM_ID]: {
          stage: 'gold',
          nodeId: 'gold_customer_orders',
          output: {tableName: 'customer_orders'},
          baseTable: 'customers',
          baseAlias: 'c',
          joins: [
            {table: 'orders', alias: 'o', joinType: 'LEFT', on: 'c.customer_id = o.customer_id'},
            {table: 'regions', alias: 'r', on: 'c.region_id = r.region_id'},
            {table: 'calendar', alias: 'd', joinType: 'CROSS'},
          ],
          where: 'c.active',
          groupBy: ['c.customer_id'],
          materialization: 'view',
        },
      },
      elements: [
        {
          id: 'customer_id',
          kind: 'field',
          scalarType: 'string',
          extensions: {[TRANSFORM_ID]: {expression: 'c.customer_id'}},
        },
      ],
    },
  ],
});

test('0.2.0 compiler members validate at module and element scope and round-trip across JSON and YAML', () => {
  const registry = transformRegistry();
  const source = compilerDocument();
  expect(validateDocument(source, registry).valid).toBe(true);
  for (const format of ['json', 'yaml'] as const) {
    const roundTripped = readDocument(writeDocument(source, format), format);
    expect(roundTripped).toEqual(source);
    expect(validateDocument(roundTripped, registry).valid).toBe(true);
  }
});

test('0.2.0 rejects malformed compiler members, joins without a condition, and mixed scopes', () => {
  const registry = transformRegistry();
  const goldExt = () => moduleExtensions(compilerDocument(), 1)[TRANSFORM_ID] as Record<string, unknown>;

  const invalidModulePayloads: unknown[] = [
    {...goldExt(), joins: [{alias: 'o', on: 'c.id = o.id'}]}, // missing required join table
    {...goldExt(), joins: [{table: 'orders', alias: 'o'}]}, // non-CROSS join without on
    {...goldExt(), joins: [{table: 'orders', alias: 'o', joinType: 'INNER', on: ''}]}, // empty on
    {...goldExt(), joins: [{table: 'calendar', joinType: 'CROSS', on: 'true'}]}, // CROSS join with on
    {...goldExt(), joins: [{table: 'orders', joinType: 'OUTER', on: 'a = b'}]}, // invalid joinType
    {...goldExt(), nodeId: ''}, // empty nodeId
    {...goldExt(), baseTable: 7}, // non-string baseTable
    {...goldExt(), where: ''}, // empty where
    {...goldExt(), groupBy: 'c.customer_id'}, // groupBy must be an array
    {...goldExt(), materialization: ''}, // empty materialization
    {...goldExt(), columns: [{sourceColumn: 'TOTAL'}]}, // column override missing name
    {...goldExt(), foreignKeys: [{column: 'customer_id', referencesTable: 'customers'}]}, // missing referencesColumn
    {...goldExt(), foreignKeys: [{column: 'a', referencesTable: 'b', referencesColumn: 'c', crossPipeline: 'yes'}]},
    {stage: 'ingested', source: {kind: 'parquet', relation: ''}}, // empty source.relation
    {stage: 'ingested', source: {kind: 'parquet', orderBy: '_load_ts'}}, // orderBy must be an array
    {stage: 'ingested', source: {kind: 'parquet', external: 'true'}}, // external must be boolean
    {stage: 'ingested', legacyTableSpec: {}}, // empty legacyTableSpec
    {stage: 'ingested', legacyTableSpec: {domainTypes: {total: 3}}}, // non-string domain type
    {stage: 'curated', sourceColumn: 'ID'}, // element member at module scope
    {stage: 'curated', expression: 'a + b'}, // element member at module scope
  ];
  for (const payload of invalidModulePayloads) {
    const doc = compilerDocument();
    moduleExtensions(doc, 1)[TRANSFORM_ID] = payload as ModuleExtensions[string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }

  const invalidElementPayloads: unknown[] = [
    {sourceColumn: ''}, // empty sourceColumn
    {expression: ''}, // empty expression
    {expression: {sql: 'a + b'}}, // bare expression is a string; structured expressions use derivation
    {sourceColumn: 'ID', joins: []}, // module member at element scope
    {expression: 'a', baseTable: 'customers'}, // module member at element scope
    {futureElementMeta: true}, // no element member at all
  ];
  for (const payload of invalidElementPayloads) {
    const doc = compilerDocument();
    doc.modules[0]!.elements[0]!.extensions[TRANSFORM_ID] = payload as Document['modules'][number]['elements'][number]['extensions'][string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }
});

// 0.2.0: further members the compiler reads — stage aliases, tableName, stage-level
// survivorship, source.mode and ingestion.orderBy.
test('0.2.0 stage aliases, tableName, stage-level survivorship, source.mode and ingestion.orderBy validate', () => {
  const registry = transformRegistry();
  const validModulePayloads: unknown[] = [
    {role: 'ingested'}, // alias alone satisfies the stage requirement
    {layer: 'curated'},
    {stage: 'gold', role: 'gold', layer: 'gold'}, // all three: stage wins (documented)
    {stage: 'ingested', tableName: 'orders'},
    {stage: 'ingested', tableName: 'orders', output: {tableName: 'orders_v2'}}, // output.tableName wins
    {stage: 'ingested', source: {kind: 'delimited', mode: 'snapshot'}},
    {stage: 'ingested', source: {kind: 'delimited', mode: 'incremental', orderBy: ['_load_ts']}},
    {stage: 'ingested', source: {kind: 'delimited', mode: 'merge'}},
    {stage: 'ingested', ingestion: {mode: 'merge', orderBy: ['_load_ts', 'ingested_at']}},
    {stage: 'gold', survivorship: {}},
    {
      stage: 'gold',
      survivorship: {
        strategy: 'coalesce',
        partitionBy: ['c.customer_id'],
        orderBy: ['c.updated_at', 'c.ingested_at'],
        rules: [
          {column: 'preferred_tier', sources: ['c.tier', 'o.tier'], default: "'standard'"},
          {column: 'region', sources: ['c.region']},
          {column: 'status'},
        ],
      },
    },
  ];
  for (const payload of validModulePayloads) {
    const doc = compilerDocument();
    moduleExtensions(doc, 1)[TRANSFORM_ID] = payload as ModuleExtensions[string];
    expect(validateDocument(doc, registry).valid).toBe(true);
    for (const format of ['json', 'yaml'] as const) {
      const roundTripped = readDocument(writeDocument(doc, format), format);
      expect(roundTripped).toEqual(doc);
    }
  }
});

test('0.2.0 rejects malformed aliases, tableName, survivorship, source.mode and ingestion.orderBy', () => {
  const registry = transformRegistry();
  const invalidModulePayloads: unknown[] = [
    {tableName: 'orders'}, // no stage, role or layer
    {role: 'bronze'}, // invalid alias value
    {layer: 'silver'},
    {stage: 'gold', role: 'staging'}, // an ignored alias must still be valid
    {stage: 'ingested', tableName: ''},
    {stage: 'ingested', tableName: 3},
    {stage: 'ingested', source: {kind: 'delimited', mode: 'append'}}, // ingestion mode, not source mode
    {stage: 'ingested', source: {kind: 'delimited', mode: 'INCREMENTAL'}},
    {stage: 'ingested', ingestion: {mode: 'merge', orderBy: '_load_ts'}}, // orderBy must be an array
    {stage: 'ingested', ingestion: {mode: 'merge', orderBy: ['']}},
    {stage: 'gold', survivorship: 'coalesce'},
    {stage: 'gold', survivorship: {strategy: ''}},
    {stage: 'gold', survivorship: {orderBy: 'c.updated_at'}}, // stage-level orderBy is an array
    {stage: 'gold', survivorship: {partitionBy: [1]}},
    {stage: 'gold', survivorship: {rules: [{sources: ['c.tier']}]}}, // rule without column
    {stage: 'gold', survivorship: {rules: [{column: 'tier', sources: 'c.tier'}]}},
    {stage: 'gold', survivorship: {rules: [{column: 'tier', default: ''}]}},
    {stage: 'gold', survivorship: {rules: [{column: 'tier', default: null}]}},
  ];
  for (const payload of invalidModulePayloads) {
    const doc = compilerDocument();
    moduleExtensions(doc, 1)[TRANSFORM_ID] = payload as ModuleExtensions[string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }

  const invalidElementPayloads: unknown[] = [
    {expression: 'a', role: 'gold'}, // module-only members at element scope
    {expression: 'a', layer: 'gold'},
    {expression: 'a', tableName: 'orders'},
    {expression: 'a', survivorship: {rules: [{column: 'a'}]}}, // stage-level survivorship at element scope
    {derivation: {survivorship: {strategy: 'coalesce', orderBy: ['ts']}}}, // field-level orderBy is a string
  ];
  for (const payload of invalidElementPayloads) {
    const doc = compilerDocument();
    doc.modules[0]!.elements[0]!.extensions[TRANSFORM_ID] = payload as Document['modules'][number]['elements'][number]['extensions'][string];
    expect(validateDocument(doc, registry).valid).toBe(false);
  }
});
