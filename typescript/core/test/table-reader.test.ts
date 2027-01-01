import { describe, expect, test } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import {
    getFloat64Array,
    getString,
    getUint8Array,
    getVectorItemBytes,
    getVectorOffsets,
    readString as readStringAt,
    BuildError,
    DecodeError,
    TableBuilder,
    TableLayout,
    TableReader
} from 'tafla';
import {
    fieldOffset8,
    fieldOffset16,
    fieldOffset32,
    getVectorItemBounds,
    getVectorItemBounds8,
    getVectorItemBounds16,
    getVectorItemBounds32,
    getVectorItemEnd
} from 'tafla/generated';
import {
    sliceOf,
    MAX_VALUES,
    OFFSET_TYPES,
    SLICES,
    type Slice
} from './conformance/arbitraries.ts';
import type { OffsetType } from './conformance/description.ts';

// Tests that allocate buffers of more than 4 GiB run only when asked for
const LARGE_BUFFER_TESTS = process.env.TAFLA_LARGE_BUFFER_TESTS === '1';

const IS_LITTLE_ENDIAN = new Uint8Array(new Uint16Array([1]).buffer)[0] === 1;

it('should share exactly the given slice with the raw view', () => {
    const bytes = Uint8Array.of(1, 2, 3, 4);
    const reader = new TableReader(bytes.subarray(1, 3));
    const view = reader.view();

    expect(view.getUint16(0, true)).toBe(0x0302);
    bytes[1] = 5;
    expect(view.getUint8(0)).toBe(5);
    expect(() => view.getUint8(2)).toThrow(RangeError);
    expect(() => reader.getUint8(2)).toThrow(DecodeError);
});

it('should keep the original range of the raw view when the buffer grows', () => {
    const buffer = new ArrayBuffer(4, { maxByteLength: 8 });
    const reader = new TableReader(new Uint8Array(buffer));

    buffer.resize(8);
    expect(reader.bytes()).toHaveLength(8);
    expect(reader.view().byteLength).toBe(4);
    expect(() => reader.view().getUint8(4)).toThrow(RangeError);
});

it('should share the storage of aligned arrays, except swapped copies on a big-endian host', () => {
    const builder = new TableBuilder(2);
    builder.setUint8Array(new Uint8Array([1, 2, 3]));
    builder.setFloat64Array(new Float64Array([1.5]));

    const bytes = builder.bytes();
    const reader = new TableReader(bytes);
    const uint8s = getUint8Array(reader, reader.rootOffset(0));
    const float64s = getFloat64Array(reader, reader.rootOffset(1));

    expect(uint8s.buffer).toBe(bytes.buffer);
    expect(float64s.buffer === bytes.buffer).toBe(IS_LITTLE_ENDIAN);
});

it.each(['uint8', 'uint16', 'uint32'] as const)(
    'should read a nested %s field offset relative to its table and report a truncated slot',
    offsetType => {
        const layout = TableLayout.create({ offsetType });
        const builder = new TableBuilder(1, layout);
        builder.setTableInPlace(2, table => {
            table.setUint8(1);
            table.setUint8(2);
        });

        const bytes = sliceOf(builder.bytes(), { byteOffset: 3, fill: 0 });
        const reader = new TableReader(bytes, layout);
        const table = reader.rootOffset(0);
        const size = layout.offsetSize();
        expect(reader.fieldOffset(table, 1)).toBe(table + 2 * size + 1);

        const position = table + size;
        const available = position + size - 1;
        const short = new TableReader(bytes.subarray(0, available), layout);
        const read = (): number => short.fieldOffset(table, 1);
        expect(read).toThrow(DecodeError);
        expect(read).toThrow(
            expect.objectContaining({
                detail: { kind: 'out-of-range', position, byteLength: size, available }
            })
        );
    }
);

it.each([-1, 2, 0.5])('should reject item %s of a vector of 2 with a RangeError', index => {
    const builder = new TableBuilder(1);
    builder.setVector([new Uint8Array([1]), new Uint8Array([2, 3])]);
    const reader = builder.finalize();
    const error = new RangeError(`Item ${index} is outside the vector of 2 at 4`);

    expect(() => reader.getVectorOffset(reader.rootOffset(0), index)).toThrow(error);
    expect(() => reader.getVectorItemOffset(reader.rootOffset(0), 2, index)).toThrow(error);
    expect(() => getVectorItemBounds(reader, reader.rootOffset(0), 2, index)).toThrow(error);
    expect(() => getVectorItemBounds32(reader, reader.rootOffset(0), 2, index)).toThrow(error);
});

const ITEM_BOUNDS = {
    uint8: getVectorItemBounds8,
    uint16: getVectorItemBounds16,
    uint32: getVectorItemBounds32
};

it.each(OFFSET_TYPES)(
    'should distinguish a missing index from unreadable %s ends after a vector is detached',
    offsetType => {
        const layout = TableLayout.create({ offsetType });
        const builder = new TableBuilder(1, layout);
        builder.setVector([Uint8Array.of(1), Uint8Array.of(2)]);

        const bytes = builder.bytes().slice();
        const reader = new TableReader(bytes, layout);
        const vector = reader.rootOffset(0);
        const count = reader.getVectorLength(vector);
        bytes.buffer.transfer();

        for (const bounds of [getVectorItemBounds, ITEM_BOUNDS[offsetType]]) {
            expect(() => bounds(reader, vector, count, 0)).toThrow(DecodeError);
            expect(() => bounds(reader, vector, count, 1)).toThrow(DecodeError);
            expect(() => bounds(reader, vector, count, 2)).toThrow(
                new RangeError(`Item 2 is outside the vector of 2 at ${vector}`)
            );
        }
    }
);

it('should find each vector item from its ends, as reading every item finds it', () => {
    const builder = new TableBuilder(1);
    builder.setVector([new Uint8Array([1]), new Uint8Array(0), new Uint8Array([2, 3])]);
    const reader = builder.finalize();
    const vector = reader.rootOffset(0);

    // The count and the three ends, at 4, then the items from 20
    expect(getVectorOffsets(reader, vector)).toStrictEqual([20, 21, 21]);
    expect([0, 1, 2].map(index => reader.getVectorOffset(vector, index))).toStrictEqual([
        20, 21, 21
    ]);
    expect([0, 1, 2].map(index => reader.getVectorItemOffset(vector, 3, index))).toStrictEqual([
        20, 21, 21
    ]);
    expect(reader.getVectorLength(vector)).toBe(3);
    expect(getVectorItemBytes(reader, vector)).toStrictEqual([
        new Uint8Array([1]),
        new Uint8Array(0),
        new Uint8Array([2, 3])
    ]);
});

const OFFSET_TYPE = fc.constantFrom(...OFFSET_TYPES);

// Even with 16 full items the table fits in uint8 offsets.
const ITEMS = fc.array(fc.uint8Array({ maxLength: 14 }), { maxLength: 16 });

it.prop([ITEMS, OFFSET_TYPE, SLICES])(
    'should give each vector item the same bounds alone and in a forward scan',
    (items, offsetType, slice) => {
        const layout = TableLayout.create({ offsetType });
        const builder = new TableBuilder(2, layout);
        builder.setVector(items);
        builder.setUint8(4);

        const reader = new TableReader(sliceOf(builder.bytes(), slice), layout);
        const vector = reader.rootOffset(0);
        const count = reader.getVectorLength(vector);
        expect(count).toBe(items.length);

        let start = vector + (count + 1) * reader.offsetSize();
        for (let i = 0; i < count; i++) {
            const end = start + items[i].length;
            expect(getVectorItemEnd(reader, vector, i, start)).toBe(end);
            expect(getVectorItemBounds(reader, vector, count, i)).toStrictEqual({ start, end });
            expect(ITEM_BOUNDS[offsetType](reader, vector, count, i)).toStrictEqual({ start, end });

            for (const width of [1, 2, 4] as const) {
                expect(getVectorItemBounds(reader, vector, count, i, width)).toStrictEqual({
                    start,
                    end: width === layout.offsetSize() ? reader.bytes().length : end
                });
            }
            start = end;
        }
        expect(start).toBe(reader.rootOffset(1));
    }
);

const FIELD_OFFSETS = { uint8: fieldOffset8, uint16: fieldOffset16, uint32: fieldOffset32 };

it.prop([OFFSET_TYPE, SLICES])(
    'should check both a field slot and its value against the end of a nested table',
    (offsetType, slice) => {
        const layout = TableLayout.create({ offsetType });
        const child = new TableBuilder(2, layout);
        child.setUint8(1);
        child.setUint32(42);
        const item = child.bytes();

        const parent = new TableBuilder(1);
        parent.setVector([item, item]);
        const reader = new TableReader(sliceOf(parent.bytes(), slice));
        const start = reader.getVectorItemOffset(reader.rootOffset(0), 2, 0);
        const slots = start + 2 * layout.offsetSize();
        const end = start + item.length;
        const field = FIELD_OFFSETS[offsetType];

        expect(reader.getUint32(field(reader, start, 1, end, 4))).toBe(42);
        // A nested table checks only the slot until a field is read.
        expect(field(reader, start, 1, slots)).toBe(slots + 1);
        expect(() => field(reader, start, 1, slots - 1)).toThrow(DecodeError);
        expect(() => field(reader, start, 1, end - 1, 4)).toThrow(DecodeError);
    }
);

it.each(OFFSET_TYPES)(
    'should reject a %s vector end before the item or past the bytes',
    offsetType => {
        const layout = TableLayout.create({ offsetType });
        const builder = new TableBuilder(1, layout);
        builder.setVector([Uint8Array.of(1, 2), Uint8Array.of(3)]);

        const bytes = builder.bytes();
        const reader = new TableReader(bytes, layout);
        const vector = reader.rootOffset(0);
        const count = reader.getVectorLength(vector);
        const slot = vector + count * layout.offsetSize();
        const start = bytes.length - 1;

        for (const end of [start - 1, bytes.length + 1]) {
            // Both relative ends fit in the low byte of the slot.
            bytes[slot] = end - vector;
            for (const width of [1, 2, 4] as const) {
                expect(() => getVectorItemBounds(reader, vector, count, 1, width)).toThrow(
                    DecodeError
                );
            }

            expect(() => ITEM_BOUNDS[offsetType](reader, vector, count, 1)).toThrow(DecodeError);
            expect(() => getVectorItemEnd(reader, vector, 1, start)).toThrow(DecodeError);
        }
    }
);

// A buffer of many tables can hold a table past 4 GiB, whose positions don't
// fit in 32 bits, though its own offsets do
test.runIf(LARGE_BUFFER_TESTS)('should find vector items past 4 GiB in a larger buffer', () => {
    const position = 2 ** 32;
    const items = [Uint8Array.of(1), Uint8Array.of(2, 3)];

    // One field offset, a count, two ends and three bytes of data. Reuse
    // the same allocation and leave the pages before the table untouched.
    const storage = new Uint8Array(position + 4 * 4 + 3);

    for (const offsetType of OFFSET_TYPES) {
        const layout = TableLayout.create({ offsetType });
        const builder = new TableBuilder(1, layout);
        builder.setVector(items);
        const table = builder.bytes();
        const bytes = storage.subarray(0, position + table.length);
        bytes.set(table, position);

        const reader = new TableReader(bytes, layout);
        const size = layout.offsetSize();
        const vector = position + size;
        const first = position + 4 * size;
        const second = first + 1;
        const field = FIELD_OFFSETS[offsetType];
        const bounds = [
            { start: first, end: second },
            { start: second, end: bytes.length }
        ];

        expect(field(reader, position, 0, bytes.length, size)).toBe(vector);
        expect(getVectorOffsets(reader, vector)).toStrictEqual([first, second]);
        for (const [index, { start, end }] of bounds.entries()) {
            expect(reader.getVectorOffset(vector, index)).toBe(start);
            expect(reader.getVectorItemOffset(vector, 2, index)).toBe(start);
            expect(getVectorItemBounds(reader, vector, 2, index)).toStrictEqual({ start, end });
            expect(ITEM_BOUNDS[offsetType](reader, vector, 2, index)).toStrictEqual({ start, end });
            expect(getVectorItemEnd(reader, vector, index, start)).toBe(end);
        }
        expect(getVectorItemBytes(reader, vector)).toStrictEqual(items);
    }
});

describe('versioned tables', () => {
    // The conformance suite gives the error of a version too large for a
    // uint8 or uint16 slot, and these are what only JavaScript's numbers can
    // be: a version past a uint32, or none that a slot holds
    it.each([
        [MAX_VALUES.uint32 + 1, BuildError],
        [-1, RangeError],
        [1.5, RangeError]
    ] as const)(
        'should reject a version of %s that a uint32 slot cannot hold with %o',
        (version, ErrorClass) => {
            const message = `Version ${version} doesn't fit in a uint32 slot`;

            expect(() => TableLayout.create({ version })).toThrow(ErrorClass);
            expect(() => TableLayout.create({ version })).toThrow(message);
            expect(() => TableLayout.create({ version: 0 }).withVersion(version)).toThrow(message);
        }
    );

    it.each(['uint8', 'uint16', 'uint32'] as const)(
        'should distinguish a version of zero from a missing version with %s offsets',
        offsetType => {
            for (const sized of [false, true]) {
                const layout = TableLayout.create({ sized, offsetType });
                const plain = new TableBuilder(0, layout).finalize();
                const versioned = new TableBuilder(0, layout.withVersion(0)).finalize();

                expect(() => plain.version()).toThrow(new TypeError('The table has no version'));
                expect(versioned.version()).toBe(0);
            }
        }
    );

    it("should read a table's version whatever the version of the reader's layout", () => {
        const first = TableLayout.create({ sized: true, version: 1 });
        const second = first.withVersion(2);

        const table = new TableBuilder(0, second).bytes();

        expect(second.version()).toBe(2);
        expect(second.isSized()).toBe(true);
        expect(new TableReader(table, first).version()).toBe(2);
        expect(new TableReader(table, second).version()).toBe(2);
    });
});

describe('strings', () => {
    // What getString() must read: UTF-8 that a fatal decoder accepts, with a
    // leading U+FEFF kept as part of the string
    const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
    const encoder = new TextEncoder();

    // Lengths up to twice the longest string read a byte at a time, 32 bytes
    const ASCII = fc
        .string({ unit: 'binary-ascii', maxLength: 64, size: 'max' })
        .map(string => encoder.encode(string));
    const UTF8 = fc
        .tuple(
            fc.constantFrom('', '\uFEFF'),
            fc.string({ unit: 'binary', maxLength: 32, size: 'max' })
        )
        .map(([start, string]) => encoder.encode(start + string));
    const BYTES = fc.uint8Array({ maxLength: 64, size: 'max' });
    const ASCII_AND_A_BYTE = fc
        .tuple(ASCII, fc.nat(), fc.integer({ min: 0, max: 0xff }))
        .map(([ascii, at, byte]) => {
            const index = at % (ascii.length + 1);
            return Uint8Array.of(...ascii.subarray(0, index), byte, ...ascii.subarray(index));
        });

    /**
     * Reads `bytes` as the string field of a table of the offset type, in a
     * slice of other bytes, which a read past the string would find
     */
    function readString(
        bytes: Uint8Array,
        offsetType: OffsetType = 'uint32',
        slice: Slice = { byteOffset: 0, fill: 0x41 }
    ): () => string {
        const layout = TableLayout.create({ offsetType });
        const builder = new TableBuilder(1, layout);
        // A string is stored as an array of its bytes is
        builder.setUint8Array(bytes);
        const reader = new TableReader(sliceOf(builder.bytes(), slice), layout);
        const position = reader.rootOffset(0);

        return () => getString(reader, position);
    }

    /** Expects the read to return what the decoder returns, or to throw where it throws */
    function expectDecoded(read: () => string, bytes: Uint8Array): void {
        let expected: string;
        try {
            expected = decoder.decode(bytes);
        } catch {
            expect(read).toThrow(DecodeError);
            expect(read).toThrow(expect.objectContaining({ cause: expect.any(TypeError) }));
            return;
        }

        expect(read()).toBe(expected);
    }

    it.prop([fc.oneof(ASCII, UTF8, BYTES, ASCII_AND_A_BYTE), OFFSET_TYPE, SLICES])(
        'should read any bytes as a fatal UTF-8 decoder reads them, or throw DecodeError where it throws',
        (bytes, offsetType, slice) => {
            expectDecoded(readString(bytes, offsetType, slice), bytes);
        }
    );

    it('should read strings of different lengths in turn, including after a truncated character', () => {
        const long = encoder.encode(`é${'a'.repeat(30)}`);
        const cut = Uint8Array.of(...long.subarray(0, 29), 0xf0, 0x9f, 0x98);
        const sequences = [
            long,
            encoder.encode('🙂'),
            encoder.encode('ø'),
            cut,
            encoder.encode('a界b'),
            encoder.encode('\uFEFF'),
            encoder.encode('🙂'.repeat(8)),
            encoder.encode('aé\0')
        ];

        for (const bytes of sequences) {
            expectDecoded(readString(bytes), bytes);
        }
    });

    it.prop([fc.oneof(ASCII, UTF8, BYTES, ASCII_AND_A_BYTE), SLICES])(
        'should read a uint32-prefixed string directly from a slice as a fatal UTF-8 decoder does',
        (bytes, slice) => {
            const builder = new TableBuilder(1);
            builder.setUint8Array(bytes);
            const table = sliceOf(builder.bytes(), slice);
            const position = new TableReader(table).rootOffset(0);
            expectDecoded(() => readStringAt(table, position), bytes);
            expect(() => readStringAt(table.subarray(0, table.length - 1), position)).toThrow(
                DecodeError
            );
        }
    );

    it('should accept a one-byte string exactly when its byte is ASCII', () => {
        for (let byte = 0; byte <= 0xff; byte++) {
            const bytes = Uint8Array.of(byte);
            expectDecoded(readString(bytes), bytes);
        }
    });

    // Either side of the longest strings read from the arguments of one call,
    // 8 bytes, and a byte at a time, 32 bytes
    it.each([0, 1, 2, 8, 9, 31, 32, 33, 64])(
        'should read %i bytes of ASCII, or with a character of 2 bytes first or last, as UTF-8',
        length => {
            const ascii = 'tafla-0123456789'.repeat(4).slice(0, length);
            const strings = [ascii];
            if (length >= 2) {
                strings.push(`é${ascii.slice(2)}`, `${ascii.slice(2)}é`);
            }

            for (const string of strings) {
                const bytes = encoder.encode(string);
                expect(bytes).toHaveLength(length);
                expect(readString(bytes)()).toBe(string);
            }
        }
    );

    // Each length that's read as ASCII and up to the first that isn't,
    // before a character of each width, an invalid sequence, and a
    // surrogate, which UTF-8 can't hold
    it('should read ASCII of 0 to 65 bytes followed by any character, or throw for invalid UTF-8, as the decoder does', () => {
        const ascii = 'tafla-0123456789'.repeat(5);
        const sequences = [
            [0xc3, 0xa9],
            [0xe2, 0x82, 0xac],
            [0xf0, 0x9f, 0x98, 0x80],
            [0xc3],
            [0x80],
            [0xe0, 0x9f, 0xbf],
            [0xed, 0xa0, 0x80],
            [0xed, 0xbf, 0xbf]
        ];

        for (let length = 0; length <= 65; length++) {
            const prefix = encoder.encode(ascii.slice(0, length));

            for (const sequence of sequences) {
                for (const bytes of [
                    Uint8Array.of(...prefix, ...sequence),
                    Uint8Array.of(...prefix, ...sequence, 0x61)
                ]) {
                    expectDecoded(readString(bytes), bytes);
                }
            }
        }
    });

    it.each([9, 16, 32])(
        'should read strings of %i bytes one after another, with one that is not ASCII between them',
        length => {
            const strings = [
                'a'.repeat(length),
                `${'b'.repeat(length - 2)}é`,
                'c'.repeat(length),
                `${'d'.repeat(length - 1)}\u0001`
            ];
            const builder = new TableBuilder(strings.length);
            for (const string of strings) {
                builder.setString(string);
            }

            const reader = new TableReader(builder.bytes());
            const read = strings.map((_, i) => getString(reader, reader.rootOffset(i)));

            expect(read).toEqual(strings);
        }
    );

    it.each([1, 8, 9, 31, 32, 33, 64])(
        'should throw DecodeError for %i bytes of ASCII but a lone continuation byte, first or last',
        length => {
            for (const index of [0, length - 1]) {
                const bytes = new Uint8Array(length).fill(0x61);
                bytes[index] = 0x80;

                expect(readString(bytes)).toThrow(
                    new DecodeError({ kind: 'invalid-utf8', position: 4 })
                );
            }
        }
    );

    // Short strings are decoded a byte at a time, which must accept what the
    // fatal decoder accepts and nothing else
    it.each([
        [
            'the first and last code points of 2, 3 and 4 bytes',
            '\u0080\u07FF\u0800\uFFFF\u{10000}\u{10FFFF}'
        ],
        ['the code points either side of the surrogates', '\uD7FF\uE000'],
        ['code points of every length between ASCII', 'aéb€c😀d']
    ])('should read %s in a short string', (_, string) => {
        expect(readString(encoder.encode(string))()).toBe(string);
    });

    it('should report the full unsigned length of a string past the end of the bytes', () => {
        const bytes = Uint8Array.of(0xff, 0x1f, 0, 0, 0xf0);

        expect(() => readStringAt(bytes, 1)).toThrow(
            expect.objectContaining({
                detail: {
                    kind: 'out-of-range',
                    position: 5,
                    byteLength: 0xf000_001f,
                    available: bytes.length
                }
            })
        );
    });

    it.each([
        ['a lead byte of 2 bytes at the end', [0xc3]],
        ['a lead byte of 3 bytes a byte short', [0xe2, 0x82]],
        ['a lead byte of 4 bytes a byte short', [0xf0, 0x9f, 0x98]],
        ['a lead byte followed by ASCII', [0xc3, 0x61]],
        ['a third byte that is no continuation byte', [0xe2, 0x82, 0x61]],
        ['a fourth byte that is no continuation byte', [0xf0, 0x9f, 0x98, 0xc0]],
        ['an overlong sequence of 2 bytes', [0xc1, 0xbf]],
        ['an overlong sequence of 3 bytes', [0xe0, 0x9f, 0xbf]],
        ['an overlong sequence of 4 bytes', [0xf0, 0x8f, 0xbf, 0xbf]],
        ['the first surrogate', [0xed, 0xa0, 0x80]],
        ['the last surrogate', [0xed, 0xbf, 0xbf]],
        ['the code point after U+10FFFF', [0xf4, 0x90, 0x80, 0x80]],
        ['a lead byte of 0xF5', [0xf5, 0x80, 0x80, 0x80]],
        ['a lead byte of 0xFF', [0xff]]
    ])('should throw DecodeError for %s in a short string', (_, sequence) => {
        for (const bytes of [sequence, [0x61, ...sequence], [...sequence, 0x61]]) {
            expectDecoded(readString(Uint8Array.from(bytes)), Uint8Array.from(bytes));
            expect(readString(Uint8Array.from(bytes))).toThrow(DecodeError);
        }
    });

    it('should keep a leading U+FEFF and NUL bytes', () => {
        for (const string of ['\uFEFFtafla', '\0', 'ta\0fla\0']) {
            expect(readString(encoder.encode(string))()).toBe(string);
        }
    });
});
