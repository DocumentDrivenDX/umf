import {describe, expect, test} from 'bun:test';
import {assertExactJsonNumber, exactJsonNumberToken} from '../../src/model/internal/json-number';
import {writeJsonValue} from '../../src/index-node-v4';
import {canonicalJson} from '../../src/validation/json-equality';
import {createValidator} from '../../src/validation/schema';

function refusal(token: string, message: string): void {
  try {
    assertExactJsonNumber(token);
    throw new Error(`Expected ${JSON.stringify(token)} to be refused`);
  } catch (error) {
    const actual = error as {name?: string; code?: string; message?: string};
    expect(actual.name).toBe('UmfError');
    expect(actual.code).toBe('NUMBER');
    expect(actual.message).toBe(message);
  }
}

describe('assertExactJsonNumber TypeScript predecessor boundaries', () => {
  test('writes the same exact finite tokens in TypeScript and Rust', () => {
    for (const [number, token] of [
      [0, '0'], [-0, '-0'], [0.1, '0.1'], [1e-7, '1e-7'],
      [1e21, '1e+21'], [1e23, '99999999999999991611392'],
    ] as const) {
      expect(exactJsonNumberToken(number)).toBe(token);
      expect(writeJsonValue(number, 'json').trim()).toBe(token);
    }
  });

  test('canonical validator equality preserves binary64 identity', () => {
    expect(canonicalJson(1e23)).toBe('99999999999999991611392');
    const validator = createValidator();
    const constant = validator.compile({const: -0});
    expect(constant(-0)).toBe(true);
    expect(constant(0)).toBe(false);
    const enumeration = validator.compile({enum: [{value: NaN}]});
    expect(enumeration({value: NaN})).toBe(true);
    expect(enumeration({value: Infinity})).toBe(false);
    const unique = validator.compile({type: 'array', uniqueItems: true});
    expect(unique([0, -0, {value: NaN}, {value: Infinity}])).toBe(true);
    expect(unique([{value: NaN}, {value: NaN}])).toBe(false);
  });

  test('canonical equality preserves NaN payloads on Node', async () => {
    // Bun canonicalizes NaN when loading it into a Number. Exercise Node's
    // payload-preserving Number representation in a child process.
    const result = await Bun.build({
      entrypoints: [import.meta.dir + '/../../src/validation/json-equality.ts'],
      target: 'node',
    });
    expect(result.success).toBe(true);
    const module = 'data:text/javascript;base64,' + Buffer.from(await result.outputs[0]!.text()).toString('base64');
    const child = Bun.spawnSync(['node', '--input-type=module', '-e', `
      import assert from 'node:assert/strict';
      import {canonicalJson} from "${module}";
      function number(bits) {
        const view = new DataView(new ArrayBuffer(8));
        view.setBigUint64(0, bits, false);
        return view.getFloat64(0, false);
      }
      const first = number(0x7ff8000000000042n);
      assert.equal(canonicalJson(first), 'NaN:7ff8000000000042');
      assert.equal(canonicalJson(first), canonicalJson(number(0x7ff8000000000042n)));
      assert.notEqual(canonicalJson(first), canonicalJson(number(0x7ff8000000000043n)));
      assert.notEqual(canonicalJson(first), canonicalJson(number(0xfff8000000000042n)));
    `]);
    expect(child.exitCode, child.stderr.toString()).toBe(0);
  });

  test('accepts exact interoperable values', () => {
    for (const token of ['0', '-0', '42', '9007199254740991', '9007199254740992', '0.1', '1e-7', '100e-2', '+1', '01', '']) {
      expect(() => assertExactJsonNumber(token)).not.toThrow();
    }
  });

  test('preserves distinct refusal classes and exact errors', () => {
    for (const token of ['1e309', 'NaN', 'Infinity'])
      refusal(token, 'Noninteroperable JSON number');
    for (const token of ['0.10000000000000001', '1e-324', '9007199254740993', '1000000000000000100'])
      refusal(token, 'Parsing would change the decimal value');
    for (const token of [' 1', '0x10']) refusal(token, 'Unsupported numeric spelling');
  });
});

describe('assertExactJsonNumber raw host coercion boundary', () => {
  test('coerces runtime objects before a Rust candidate could receive UTF-16 text', () => {
    const hints: string[] = [];
    const token = {
      [Symbol.toPrimitive](hint: string) {
        hints.push(hint);
        return '1';
      },
    };
    // The declared API accepts strings. This bounded probe records actual JS
    // behavior if an untyped caller passes an object: Number(token) runs before
    // decimal(token) coerces it again for the regular expression.
    assertExactJsonNumber(token as unknown as string);
    expect(hints).toEqual(['number', 'string']);
  });
});

test('keeps a coercion trap from an untyped host value observable', () => {
  const thrown = new Error('host coercion sentinel');
  const token = {
    [Symbol.toPrimitive]() { throw thrown; },
  };
  let caught: unknown;
  try {
    assertExactJsonNumber(token as unknown as string);
  } catch (error) {
    caught = error;
  }
  expect(caught).toBe(thrown);
});
