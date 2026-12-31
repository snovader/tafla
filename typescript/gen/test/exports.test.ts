import { expect, it } from 'hypotes';
import { generated, TARGETS } from './generated.ts';

// Each suffix is also part of a declaration's name. A struct named Utf8
// gives the module a writeUtf8 of its own beside the runtime's encoder.
const SCHEMA = `
message Row { name: string; }
message RowInto { key: uint32; }
struct Pair { x: int16; }
struct PairAt { pair: Pair; }
message PairArray { x: uint16; }
struct Utf8 { x: uint8; }
message Rows { pair: PairAt; code: Utf8; }
`;

interface Generated {
    serializeRow_Into(fields: { name: string }, bytes: Uint8Array): Uint8Array;
    readRow(bytes: Uint8Array): { name: string };
    serializeRowInto(fields: { key: number }): Uint8Array;
    readRowInto(bytes: Uint8Array): { key: number };
    serializePair_Array(items: Array<{ x: number }>): Uint8Array;
    serializePairArray(fields: { x: number }): Uint8Array;
    readPairArray(bytes: Uint8Array): { x: number };
    serializeRows(fields: { pair: { pair: { x: number } }; code: { x: number } }): Uint8Array;
    readRows(bytes: Uint8Array): unknown;
}

it.each(TARGETS)(
    'should keep each export callable when its name would collide in %s',
    async target => {
        const module = (await generated('names.tafla', SCHEMA, target)) as Generated;
        const row = { name: 'café' };
        const bytes = new Uint8Array(64);
        const written = module.serializeRow_Into(row, bytes);

        expect(written.buffer).toBe(bytes.buffer);
        expect(module.readRow(written)).toStrictEqual(row);
        expect(module.readRowInto(module.serializeRowInto({ key: 7 }))).toStrictEqual({ key: 7 });

        expect(module.serializePair_Array([{ x: -1 }, { x: 2 }])).toStrictEqual(
            Uint8Array.of(255, 255, 2, 0)
        );
        expect(module.readPairArray(module.serializePairArray({ x: 5 }))).toStrictEqual({ x: 5 });

        const rows = { pair: { pair: { x: -2 } }, code: { x: 255 } };
        expect(module.readRows(module.serializeRows(rows))).toStrictEqual(rows);
    }
);

it.each(TARGETS)(
    'should keep a fallback encoder distinct from a scratch import in %s',
    async target => {
        const source = `
            message ScratchUtf8 { value: string; }
            message ScratchString { value: string; second: string; }
        `;
        const module = (await generated('scratch.tafla', source, target)) as {
            serializeScratchUtf8(fields: { value: string }): Uint8Array;
            readScratchUtf8(bytes: Uint8Array): { value: string };
            serializeScratchString(fields: { value: string; second: string }): Uint8Array;
            readScratchString(bytes: Uint8Array): { value: string; second: string };
        };
        for (const value of ['å', '🦀'.repeat(20_000)]) {
            const utf8 = { value };
            const string = { value, second: 'ø' };
            expect(module.readScratchUtf8(module.serializeScratchUtf8(utf8))).toStrictEqual(utf8);
            expect(module.readScratchString(module.serializeScratchString(string))).toStrictEqual(
                string
            );
        }
    }
);
