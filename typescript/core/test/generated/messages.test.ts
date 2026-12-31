import { describe, it as example, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { DecodeError } from 'tafla';
import {
    corruptionOf,
    fitsItsLayout,
    sliceOf,
    BYTE_OFFSETS,
    CORRUPTIONS,
    MAX_VALUES,
    SLICES,
    type AnyCorruption
} from '../conformance/arbitraries.ts';
import { corrupt } from '../conformance/description.ts';
import { headerSizeOf, littleEndian, OFFSET_SIZES } from '../conformance/format.ts';
import { buildTable } from '../conformance/tables.ts';
import {
    fieldsOf,
    fromLast,
    holdsViews,
    readFields,
    viewsIn,
    wholeReadsIn,
    IN_ORDER,
    LONG,
    SHORT,
    type Order
} from './kinds.ts';
import { messageNamed, MESSAGES, VERSIONED } from './messages.ts';
import {
    describeMessage,
    heldIn,
    TARGETS,
    type Message,
    type Target,
    type VersionedMessage
} from './schemas.ts';
import type { View } from './views.ts';

// Every message of the example schemas, which messages.ts lists, in the
// generated TypeScript and JavaScript: it has its schema's versions, writes
// the bytes that TableBuilder writes of the same fields, runs of structs and
// of fixed tables on either side of 128 bytes included, reads them back
// wherever they lie, through its views in order and from the last item,
// reads them in one call as its getters do where the generator reads them
// whole, reads corrupted and arbitrary bytes as values or DecodeError in
// each way, those after a header of a version that it reads included,
// writes into the caller's bytes, and reads its version and rejects others.

/**
 * Fields of a message of any values, whose table fits its offsets. Only
 * offsets narrower than `uint32` can make a table of them too long.
 */
function fieldsThatFit(message: Message): fc.Arbitrary<object> {
    const fields = fieldsOf(message.shape, SHORT);
    if (message.layout.offsetType === 'uint32') {
        return fields;
    }

    return fields.filter(values => fitsItsLayout(describeMessage(message, values)));
}

/** The bytes that `write` returns, or the class of what it throws */
function outcomeOf(write: () => Uint8Array): Uint8Array | string {
    try {
        return write();
    } catch (error) {
        return error instanceof Error ? error.constructor.name : String(error);
    }
}

/** What `read` returns, or the DecodeError that it throws, and no other error */
function readOrDecodeError<T>(read: () => T): T | DecodeError {
    try {
        return read();
    } catch (error) {
        expect(error).toBeInstanceOf(DecodeError);
        return error as DecodeError;
    }
}

/**
 * The orders in which to read a message's views: in order, and from the last
 * item where it has views, since a message without them reads the same in
 * either
 */
function ordersOf(message: Message, byteLength: number): Order[] {
    return holdsViews(message.shape) ? [IN_ORDER, fromLast(byteLength)] : [IN_ORDER];
}

/**
 * Reads every field of a message's bytes in each way: through its getters
 * in each of its orders, and with every fields(). Each way runs whatever
 * the others read, and gives its values or its DecodeError, and any other
 * error fails the test.
 */
function readAll(message: Message, target: Target, bytes: Uint8Array): unknown {
    const codec = message.exportsIn(target);
    const direct = readOrDecodeError(() => codec.read?.(bytes));
    const reader = readOrDecodeError(() => new codec.View(bytes));

    // Compare both outcomes even if the constructor rejected the header.
    if (message.shape.whole) {
        const fields =
            reader instanceof DecodeError
                ? reader
                : readOrDecodeError(() => (reader as { fields(): object }).fields());

        if (fields instanceof DecodeError) {
            expect(direct).toBeInstanceOf(DecodeError);
        } else {
            expect(direct).toStrictEqual(fields);
        }
    }

    if (reader instanceof DecodeError) {
        return { reader, direct };
    }

    const readInOrder = (order: Order): unknown =>
        readOrDecodeError(() => readFields(message.shape, reader, order));

    return {
        direct,
        getters: ordersOf(message, bytes.length).map(readInOrder),
        whole: readOrDecodeError(() => wholeReadsIn(message.shape, reader))
    };
}

/**
 * Reads bytes as `readAll()` does from slices of two buffers that hold
 * different bytes around them, and expects the same values or DecodeErrors
 * from both, which a read outside the bytes would make differ
 */
function expectReadWithin(
    message: Message,
    target: Target,
    bytes: Uint8Array,
    byteOffset: number
): void {
    const zeros = sliceOf(bytes, { byteOffset, fill: 0x00 });
    const ones = sliceOf(bytes, { byteOffset, fill: 0xff });

    expect(readAll(message, target, zeros)).toStrictEqual(readAll(message, target, ones));
}

/** Bytes cut by 1 to 3 corruptions */
const CORRUPTED = fc.array(CORRUPTIONS, { minLength: 1, maxLength: 3 });

/** An index outside a view of `length` items, from the view's length */
const OUTSIDE_INDICES: fc.Arbitrary<(length: number) => number> = fc.oneof(
    fc.integer({ max: -1 }).map(index => () => index),
    fc.nat().map(past => (length: number) => length + past),
    fc.constant(() => 0.5),
    fc.constant(() => Number.NaN)
);

/**
 * The integers outside an array of structs of a length, and NaN, which its
 * getters reject, since their reads stay within its bytes; they don't check
 * that an index is an integer
 */
const OUTSIDE_STRUCT_INDICES: fc.Arbitrary<(length: number) => number> = fc.oneof(
    fc.integer({ max: -1 }).map(index => () => index),
    fc.nat().map(past => (length: number) => length + past),
    fc.constant(() => Number.NaN)
);

/** Fields of a message whose run of structs or of fixed tables has `length` items */
interface Run {
    name: string;
    /** The field of the run, for the test's name */
    field: string;
    lengths: number[];
    fieldsOf(length: number): object;
}

const POINT = { x: 1.5, y: -0 };

const RANGE = { start: 5, end: 6 };

const PACKED = {
    int8: -1,
    uint8: 2,
    int16: -3,
    uint16: 4,
    int32: -5,
    uint32: 6,
    int64: -7n,
    uint64: 8n,
    float32: 9.5,
    float64: -10.25,
    bool: true,
    float16: 0.5
};

const EMPTY_STRUCTS = {
    packed: PACKED,
    documented: [],
    segment: { start: POINT, end: POINT },
    segments: [],
    path: { start: POINT, points: [] }
};

/**
 * Messages whose runs of structs and of tables of fixed size the generated
 * code writes through a DataView from 128 bytes, with the most items below
 * that and the fewest from it: 8 Ranges of 16 bytes, 19 Documented of 7, 8
 * Segments of 16, 16 Points of 8, and 5 Items of 28
 */
const RUNS: Run[] = [
    {
        name: 'fixed_fields.Span',
        field: 'ranges',
        lengths: [7, 8, 20],
        fieldsOf: length => ({
            name: 'span',
            range: RANGE,
            frame: { origin: POINT, range: { start: 7, end: 8 }, flags: 0xa5a5 },
            ranges: itemsOf(length, i => ({ start: i, end: 2 * i }))
        })
    },
    {
        name: 'all_types.Structs',
        field: 'documented',
        lengths: [18, 19],
        fieldsOf: length => ({
            ...EMPTY_STRUCTS,
            documented: itemsOf(length, i => ({
                one: i,
                two: 0x100 + i,
                undocumented: 0x1_0000 + i
            }))
        })
    },
    {
        name: 'all_types.Structs',
        field: 'segments',
        lengths: [7, 8],
        fieldsOf: length => ({
            ...EMPTY_STRUCTS,
            segments: itemsOf(length, i => ({ start: { x: i, y: -i }, end: { x: i + 0.5, y: -0 } }))
        })
    },
    {
        name: 'all_types.Structs',
        field: 'path.points',
        lengths: [15, 16],
        fieldsOf: length => ({
            ...EMPTY_STRUCTS,
            path: { start: POINT, points: itemsOf(length, i => ({ x: i, y: -i - 0.5 })) }
        })
    },
    {
        name: 'shapes.ItemList',
        field: 'items',
        lengths: [4, 5],
        fieldsOf: length => ({
            items: itemsOf(length, i => ({ value: i + 0.25, pair: { first: -i, second: i * 2 } }))
        })
    }
];

function itemsOf<T>(length: number, item: (index: number) => T): T[] {
    return Array.from({ length }, (_, index) => item(index));
}

describe.each(TARGETS)('%s', target => {
    describe.each(heldIn(MESSAGES, target))('$name', message => {
        const codec = message.exportsIn(target);
        const fields = fieldsThatFit(message);

        example(
            'should write and read the versions of its schema, and none where it has none',
            () => {
                expect(codec.formatVersion).toBe(message.version);
                expect(codec.firstVersion).toBe(message.firstVersion);
            }
        );

        it.prop([fields])('should write the bytes that TableBuilder writes', values => {
            const byHand = buildTable(describeMessage(message, values)).bytes();

            expect(codec.serialize(values)).toStrictEqual(byHand);
        });

        it.prop([fieldsOf(message.shape, LONG)])(
            'should write the bytes that TableBuilder writes of longer fields, through a DataView for runs from 128 bytes, or throw as it does for a table too long for its offsets',
            values => {
                const byHand = outcomeOf(() =>
                    buildTable(describeMessage(message, values)).bytes()
                );

                expect(outcomeOf(() => codec.serialize(values))).toStrictEqual(byHand);
            }
        );

        it.prop([fields, SLICES])(
            'should read back its fields, wherever its bytes lie, with the items of its views in order and from the last',
            (values, slice) => {
                const bytes = sliceOf(codec.serialize(values), slice);
                const reader = new codec.View(bytes);

                for (const order of ordersOf(message, bytes.length)) {
                    expect(readFields(message.shape, reader, order)).toEqual(values);
                }
            }
        );

        it.prop([fields, SLICES])(
            'should read every field in one call with read() and fields(), in each table and view that the generator reads whole and in no other, as its getters read them, wherever its bytes lie',
            (values, slice) => {
                const bytes = sliceOf(codec.serialize(values), slice);

                const reader = new codec.View(bytes);
                const expected = message.shape.whole
                    ? (reader as { fields(): object }).fields()
                    : undefined;
                expect(codec.read?.(bytes)).toEqual(expected);

                for (const { path, whole, getters } of wholeReadsIn(message.shape, reader)) {
                    expect(whole, path).toEqual(getters);
                }
            }
        );

        it.prop([fields, CORRUPTED, BYTE_OFFSETS])(
            'should read corrupted bytes as values or throw DecodeError, the same wherever they lie',
            (values, corruptions, byteOffset) => {
                let bytes = codec.serialize(values);
                for (const corruption of corruptions) {
                    bytes = corrupt(bytes, corruptionOf(corruption, bytes.length));
                }

                expectReadWithin(message, target, bytes, byteOffset);
            }
        );

        it.prop([fc.uint8Array({ maxLength: 64 }), BYTE_OFFSETS])(
            'should read arbitrary bytes as values or throw DecodeError, the same wherever they lie',
            (bytes, byteOffset) => {
                expectReadWithin(message, target, bytes, byteOffset);
            }
        );

        it.prop([fields, fc.nat({ max: 64 }), fc.nat({ max: 0xff })])(
            'should write into the start of longer bytes of any content what serialize() writes, and return the view of them that holds it',
            (values, extra, fill) => {
                const expected = codec.serialize(values);
                const bytes = new Uint8Array(expected.length + extra).fill(fill);
                const written = codec.serializeInto(values, bytes);

                expect(written).toStrictEqual(expected);
                expect(written.buffer).toBe(bytes.buffer);
                expect(written.byteOffset).toBe(bytes.byteOffset);
                expect(bytes.subarray(expected.length)).toStrictEqual(
                    new Uint8Array(extra).fill(fill)
                );
            }
        );

        it.prop([fields, fc.nat(), fc.nat({ max: 0xff })])(
            'should throw RangeError for bytes shorter than its table, and write none of them',
            (values, cut, fill) => {
                const length = codec.serialize(values).length;
                const bytes = new Uint8Array(length - 1 - (cut % length)).fill(fill);

                expect(() => codec.serializeInto(values, bytes)).toThrow(
                    new RangeError(
                        `The table is ${length} bytes, longer than the ${bytes.length} bytes given`
                    )
                );
                expect(bytes).toStrictEqual(new Uint8Array(bytes.length).fill(fill));
            }
        );
    });

    const runs = RUNS.filter(run => messageNamed(run.name).targets.includes(target));

    describe.each(runs)('$name of $field', run => {
        const message = messageNamed(run.name);
        const codec = message.exportsIn(target);

        example.each(run.lengths)(
            'should write a run of %i items, below 128 bytes or from them, as TableBuilder does, and read it back',
            length => {
                const values = run.fieldsOf(length);
                const bytes = codec.serialize(values);
                const reader = new codec.View(bytes);

                expect(bytes).toStrictEqual(buildTable(describeMessage(message, values)).bytes());
                expect(readFields(message.shape, reader, IN_ORDER)).toEqual(values);
                for (const { path, whole, getters } of wholeReadsIn(message.shape, reader)) {
                    expect(whole, path).toEqual(getters);
                }
            }
        );
    });

    describe('presence.Measured', () => {
        const message = messageNamed('presence.Measured');
        const codec = message.exportsIn(target);

        example(
            'should read the fields that version 2 added as missing from bytes corrupted to version 1',
            () => {
                const values = {
                    id: 0,
                    ratios: [0, 0, 0],
                    flags: [false, false],
                    names: [],
                    tags: [''],
                    scale: -0
                };
                // fast-check's counterexample, which writes the header's
                // version over with 1
                const corruption: AnyCorruption = {
                    kind: 'overwrite',
                    at: 862_242_451,
                    bytes: [0, 0, 0, 1]
                };
                const serialized = codec.serialize(values);
                const bytes = corrupt(serialized, corruptionOf(corruption, serialized.length));
                const reader = new codec.View(bytes);
                const expected = {
                    ...values,
                    ratio: undefined,
                    detail: undefined,
                    tags: undefined,
                    scale: 0
                };

                expect(readFields(message.shape, reader, IN_ORDER)).toEqual(expected);
                expect(readFields(message.shape, reader, fromLast(bytes.length))).toEqual(expected);
            }
        );
    });

    describe.each(heldIn(VERSIONED, target))('$name', message => {
        const codec = message.exportsIn(target);
        const fields = fieldsThatFit(message);
        const header = headerSizeOf(message.layout);

        it.prop([fields, versionsOf(message), SLICES])(
            'should read its version from bytes of any version, read the fields of each that it reads, and reject each that it does not read with a DecodeError of its kind and numbers',
            (values, version, slice) => {
                const bytes = buildTable(describeMessage(message, values, version)).bytes();

                expect(codec.versionOf(bytes)).toBe(version);
                expect(codec.versionOf(sliceOf(bytes.subarray(0, header), slice))).toBe(version);
                if (version === message.version) {
                    expect(readFields(message.shape, new codec.View(bytes), IN_ORDER)).toEqual(
                        values
                    );
                } else if (readsVersion(message, version)) {
                    expect(() =>
                        readFields(message.shape, new codec.View(bytes), IN_ORDER)
                    ).not.toThrow();
                } else {
                    expect(() => new codec.View(bytes)).toThrow(DecodeError);
                    expect(() => new codec.View(bytes)).toThrow(
                        expect.objectContaining({ detail: rejectionOf(message, version) })
                    );
                }
            }
        );

        it.prop([
            fc.uint8Array({ minLength: header, maxLength: 64 }),
            versionsReadBy(message),
            BYTE_OFFSETS
        ])(
            'should read arbitrary bytes after a header of a version that it reads as values or throw DecodeError, the same wherever they lie',
            (bytes, version, byteOffset) => {
                expectReadWithin(message, target, withVersion(bytes, message, version), byteOffset);
            }
        );

        example('should report the version slot outside a slice shorter than the header', () => {
            const bytes = new Uint8Array(header);
            const byteLength = OFFSET_SIZES[message.layout.offsetType];
            const position = header - byteLength;

            for (let available = 0; available < header; available++) {
                const short = bytes.subarray(0, available);
                const read = (): number => codec.versionOf(short);
                expect(read).toThrow(DecodeError);
                expect(read).toThrow(
                    expect.objectContaining({
                        detail: { kind: 'out-of-range', position, byteLength, available }
                    })
                );
            }
        });
    });

    const withViews = heldIn(MESSAGES, target).filter(({ shape }) => holdsViews(shape));

    describe.each(withViews)('$name', message => {
        const codec = message.exportsIn(target);

        it.prop([fieldsThatFit(message), OUTSIDE_INDICES, OUTSIDE_STRUCT_INDICES])(
            'should throw for an item outside a view: RangeError from a vector, and DecodeError from each getter of an array of structs',
            (values, outside, outsideStructs) => {
                const reader = new codec.View(codec.serialize(values));

                for (const { path, kind, view } of viewsIn(message.shape, reader)) {
                    if (typeof kind === 'object' && kind.kind === 'structs') {
                        const index = outsideStructs(view.length());
                        expectEveryGetterThrows(view, Object.keys(kind.item.fields), index, path);
                    } else {
                        expect(() => view.get(outside(view.length())), path).toThrow(RangeError);
                    }
                }
            }
        );
    });
});

/** Versions that a message reads, those next to them, and any of its offsets */
function versionsOf({ layout, version, firstVersion }: VersionedMessage): fc.Arbitrary<number> {
    const max = MAX_VALUES[layout.offsetType];
    const edges = [
        0,
        max,
        version,
        version + 1,
        firstVersion ?? version,
        (firstVersion ?? version) - 1
    ];

    return fc.oneof(
        fc.integer({ min: 0, max }),
        fc.constantFrom(...edges.filter(edge => edge >= 0 && edge <= max))
    );
}

/** Versions that a message reads, from the first to the one that it writes */
function versionsReadBy({ version, firstVersion }: VersionedMessage): fc.Arbitrary<number> {
    return fc.integer({ min: firstVersion ?? version, max: version });
}

/**
 * A copy of bytes of at least a message's header with `version` in its
 * version slot, which follows the length slot of a sized layout
 */
function withVersion(bytes: Uint8Array, { layout }: Message, version: number): Uint8Array {
    const size = OFFSET_SIZES[layout.offsetType];
    const at = layout.sized ? size : 0;

    return corrupt(bytes, { kind: 'overwrite', at, bytes: littleEndian(version, size) });
}

function readsVersion({ version, firstVersion }: VersionedMessage, other: number): boolean {
    return firstVersion == null ? other === version : other >= firstVersion && other <= version;
}

/** The detail of the DecodeError that rejects a version */
function rejectionOf({ version, firstVersion }: VersionedMessage, other: number): object {
    return firstVersion == null
        ? { kind: 'unsupported-version', version: other, supported: version }
        : { kind: 'version-outside-range', version: other, first: firstVersion, last: version };
}

/** Expects `get()` and each field's getter of an array of structs to throw DecodeError */
function expectEveryGetterThrows(
    view: View<unknown>,
    fields: string[],
    index: number,
    path: string
): void {
    const getters = view as unknown as Record<string, (index: number) => unknown>;

    for (const name of ['get', ...fields]) {
        expect(() => getters[name](index), `${path}.${name}(${index})`).toThrow(DecodeError);
    }
}
