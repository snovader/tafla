import { expect, it } from 'hypotes';
import { generated, RUNTIME, TARGETS } from './generated.ts';

const ROW = 'message Row { name: string; }';
const ROW_INTO = 'message RowInto { key: uint32; }';

interface RowModule {
    serializeRowInto: (fields: { name: string }, bytes: Uint8Array) => Uint8Array;
    readRow: (bytes: Uint8Array) => { name: string };
}

interface RowIntoModule {
    serializeRowInto_: (fields: { key: number }) => Uint8Array;
    readRowInto: (bytes: Uint8Array) => { key: number };
}

it.each(TARGETS)('should keep both serializers when adding Row or RowInto in %s', async target => {
    const first = (await generated('row.tafla', ROW, target)) as RowModule;
    const second = (await generated('row.tafla', ROW_INTO, target)) as RowIntoModule;
    const together = (await generated('row.tafla', ROW + ROW_INTO, target)) as RowModule &
        RowIntoModule;
    const reversed = (await generated('row.tafla', ROW_INTO + ROW, target)) as RowModule &
        RowIntoModule;

    for (const { serializeRowInto, readRow } of [first, together, reversed]) {
        const row = { name: 'café' };
        const bytes = new Uint8Array(64);
        const written = serializeRowInto(row, bytes);
        expect(written.buffer).toBe(bytes.buffer);
        expect(readRow(written)).toStrictEqual(row);
    }
    for (const { serializeRowInto_, readRowInto } of [second, together, reversed]) {
        expect(readRowInto(serializeRowInto_({ key: 7 }))).toStrictEqual({ key: 7 });
    }
});

it.each(TARGETS)(
    'should keep struct array and single-value serializers distinct in %s',
    async target => {
        const pair = 'struct Pair { x: int16; }';
        const array = 'message PairArray { x: uint16; }';
        for (const source of [pair, pair + array]) {
            const { serializePairArray } = (await generated('pairs.tafla', source, target)) as {
                serializePairArray: (items: Array<{ x: number }>) => Uint8Array;
            };
            expect(serializePairArray([{ x: -1 }, { x: 2 }])).toStrictEqual(
                Uint8Array.of(255, 255, 2, 0)
            );
        }
        for (const source of [array, pair + array]) {
            const { serializePairArray_, readPairArray } = (await generated(
                'pairs.tafla',
                source,
                target
            )) as {
                serializePairArray_: (fields: { x: number }) => Uint8Array;
                readPairArray: (bytes: Uint8Array) => { x: number };
            };
            expect(readPairArray(serializePairArray_({ x: 5 }))).toStrictEqual({ x: 5 });
        }
    }
);

interface Pair {
    x: number;
}

interface PairWriters {
    writePairAt: (bytes: Uint8Array, offset: number, pair: Pair) => void;
    writePairView: (view: DataView, offset: number, pair: Pair) => void;
    writePairItemsAt: (bytes: Uint8Array, offset: number, items: Pair[]) => void;
}

interface OtherWriters {
    writePairAt_: (writer: unknown, fields: Pair) => void;
    writePairView_: (writer: unknown, fields: Pair) => void;
    writePairItemsAt_: (writer: unknown, fields: Pair) => void;
    writePairItems_At: (bytes: Uint8Array, offset: number, fields: Pair) => void;
}

it.each(TARGETS)('should distinguish the At, View and ItemsAt writers in %s', async target => {
    const pairs = 'struct Pair { x: int16; } message Pairs { items: [Pair]; }';
    const others = `
        struct PairAt { x: uint8; }
        struct PairView { x: uint8; }
        struct PairItems { x: uint8; }
        struct PairItemsAt { x: uint8; }
    `;
    const { StructWriter } = (await import(RUNTIME)) as {
        StructWriter: new (bytes: Uint8Array) => unknown;
    };

    for (const source of [pairs, pairs + others]) {
        const module = (await generated('pairs.tafla', source, target)) as PairWriters;
        const bytes = new Uint8Array(8);
        module.writePairAt(bytes, 0, { x: 257 });
        module.writePairView(new DataView(bytes.buffer), 2, { x: -1 });
        module.writePairItemsAt(bytes, 4, [{ x: 2 }, { x: 3 }]);
        expect(bytes).toStrictEqual(Uint8Array.of(1, 1, 255, 255, 2, 0, 3, 0));
    }

    for (const source of [others, pairs + others]) {
        const { writePairAt_, writePairView_, writePairItemsAt_, writePairItems_At } =
            (await generated('pairs.tafla', source, target)) as OtherWriters;
        const bytes = new Uint8Array(4);
        const writer = new StructWriter(bytes);
        writePairAt_(writer, { x: 1 });
        writePairView_(writer, { x: 2 });
        writePairItemsAt_(writer, { x: 3 });
        writePairItems_At(bytes, 3, { x: 4 });
        expect(bytes).toStrictEqual(Uint8Array.of(1, 2, 3, 4));
    }
});

it.each(TARGETS)(
    'should keep InPlace and Within helpers distinct from other tables in %s',
    async target => {
        const schema = `
            table Fixed { x: uint8; }
            table FixedInPlace { x: uint16; }
            table FixedWithin { x: uint16; }
            table Text { value: string; }
            table TextInPlace { value: string; }
            message Wide {
                a: Fixed; b: FixedInPlace; c: FixedWithin;
                d: Text; e: TextInPlace;
            }
            message Narrow (offset_type: uint8) { a: Fixed; d: Text; }
        `;
        const narrow = { a: { x: 255 }, d: { value: 'å' } };
        const wide = { ...narrow, b: { x: 256 }, c: { x: 257 }, e: { value: 'π' } };
        const module = (await generated('tables.tafla', schema, target)) as {
            serializeWide: (fields: typeof wide) => Uint8Array;
            readWide: (bytes: Uint8Array) => unknown;
            serializeNarrow: (fields: typeof narrow) => Uint8Array;
            readNarrow: (bytes: Uint8Array) => unknown;
        };
        expect(module.readWide(module.serializeWide(wide))).toStrictEqual(wide);
        expect(module.readNarrow(module.serializeNarrow(narrow))).toStrictEqual(narrow);
    }
);

it.each(TARGETS)(
    'should keep a struct writer distinct from the runtime encoder in %s',
    async target => {
        const schema = `
            struct Pair { x: int16; }
            struct PairAt { pair: Pair; }
            struct Utf8 { x: uint8; }
            message Row { pair: PairAt; code: Utf8; name: string; }
        `;
        const row = { pair: { pair: { x: -2 } }, code: { x: 255 }, name: 'café' };
        const module = (await generated('names.tafla', schema, target)) as {
            serializeRowInto: (fields: typeof row, bytes: Uint8Array) => Uint8Array;
            readRow: (bytes: Uint8Array) => unknown;
        };
        expect(module.readRow(module.serializeRowInto(row, new Uint8Array(64)))).toStrictEqual(row);
    }
);

it.each(TARGETS)(
    'should read both a Version message and its header version in %s',
    async target => {
        const source = 'message Version (sized, version: 7, offset_type: uint16) { id: uint32; }';
        const module = (await generated('version.tafla', source, target)) as {
            serializeVersion: (fields: { id: number }) => Uint8Array;
            readVersion: (bytes: Uint8Array) => { id: number };
            versionOfVersion: (bytes: Uint8Array) => number;
        };
        const bytes = module.serializeVersion({ id: 42 });
        expect(module.versionOfVersion(bytes)).toBe(7);
        expect(module.readVersion(bytes)).toStrictEqual({ id: 42 });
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
            serializeScratchUtf8: (fields: { value: string }) => Uint8Array;
            readScratchUtf8: (bytes: Uint8Array) => { value: string };
            serializeScratchString: (fields: { value: string; second: string }) => Uint8Array;
            readScratchString: (bytes: Uint8Array) => { value: string; second: string };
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
