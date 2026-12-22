import { stripTypeScriptTypes } from 'node:module';
import { compile, type Target } from '@tafla/gen';
import { expect, it } from 'hypotes';

const SCHEMA = `
struct Half { value: float16; }
struct Pair { low: Half; high: float16; }
table Reading { value: float16; }
message Samples { pairs: [Pair]; }
message Values { readings: [Reading]; }
`;

interface Pair {
    low: { value: number };
    high: number;
}

interface Generated {
    Values: {
        serialize(fields: { readings: Array<{ value: number }> }): Uint8Array;
    };
    Samples: {
        serialize(fields: { pairs: Pair[] }): Uint8Array;
    };
}

/** The items of the only field come last, after its count and any offsets. */
function expectItems(bytes: Uint8Array, count: number, item: number[]): void {
    const expected = new Uint8Array(count * item.length);
    for (let i = 0; i < count; i++) {
        expected.set(item, i * item.length);
    }

    expect(bytes.subarray(-expected.length)).toEqual(expected);
}

const targets: Target[] = ['typescript', 'javascript'];

it.each(targets)(
    'should write all float16 NaNs as 0x7e00 in arrays and vectors in %s',
    async target => {
        const runtime = new URL('../../core/source/index.ts', import.meta.url).href;
        const [file] = compile('samples.tafla', SCHEMA, target, { runtime });
        const code = target === 'typescript' ? stripTypeScriptTypes(file.contents) : file.contents;
        const url = `data:text/javascript,${encodeURIComponent(code)}`;
        const { Samples, Values } = (await import(url)) as Generated;

        const nans = new Float64Array(2);
        new BigUint64Array(nans.buffer).set([0xfff8_0000_0000_0000n, 0x7ffb_4000_0000_0001n]);

        for (const count of [1, 31, 32, 100]) {
            const pairs = Array.from({ length: count }, () => ({
                low: { value: nans[0] },
                high: nans[1]
            }));
            expectItems(Samples.serialize({ pairs }), count, [0, 0x7e, 0, 0x7e]);
        }

        for (const count of [1, 21, 22, 100]) {
            const readings = Array.from({ length: count }, (_, i) => ({ value: nans[i % 2] }));
            expectItems(Values.serialize({ readings }), count, [4, 0, 0, 0, 0, 0x7e]);
        }
    }
);
