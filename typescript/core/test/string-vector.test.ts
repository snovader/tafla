import { describe, expect, it } from 'hypotes';
import { fc, it as property } from 'hypotes/fast-check';
import {
    addStringVector,
    getStrings,
    getStringVector,
    setStringVector,
    BuildError,
    DecodeError,
    StringVector,
    TableBuilder,
    TableLayout,
    TableReader,
    TableSizer,
    type DecodeErrorDetail
} from 'tafla';
import { STRINGS } from './conformance/arbitraries.ts';

const ENCODER = new TextEncoder();

const VECTORS = fc.array(STRINGS, { maxLength: 8 });

/** A table whose only field is a vector of `strings` */
function tableOf(strings: string[], layout?: TableLayout): Uint8Array {
    const builder = new TableBuilder(1, layout);
    builder.setStringVector(strings);

    return builder.bytes();
}

function viewOf(bytes: Uint8Array, layout?: TableLayout): StringVector {
    const reader = new TableReader(bytes, layout);

    return new StringVector(reader, reader.rootOffset(0));
}

describe('a vector of strings', () => {
    property.prop([VECTORS])(
        'should read back every string, at once and each from its ends alone',
        strings => {
            const view = viewOf(tableOf(strings));
            const each = readEach(view);

            expect(view.length()).toBe(strings.length);
            expect(view.toArray()).toStrictEqual(strings);
            expect(each).toStrictEqual(strings);
        }
    );

    property.prop([VECTORS])(
        'should take the bytes of a vector whose items are the strings’ UTF-8',
        strings => {
            const builder = new TableBuilder(1);
            builder.setVector(strings.map(string => ENCODER.encode(string)));

            expect(tableOf(strings)).toStrictEqual(builder.bytes());
        }
    );

    property.prop([VECTORS])(
        'should take the end of each string and a count beside the strings’ UTF-8',
        strings => {
            const utf8 = strings.reduce(
                (length, string) => length + ENCODER.encode(string).length,
                0
            );

            // The table's one offset, the count and the ends, of 4 bytes each
            expect(tableOf(strings)).toHaveLength(4 + 4 + 4 * strings.length + utf8);
        }
    );

    property.prop([VECTORS])(
        'should be written by a sizer and its writer as by a builder',
        strings => {
            const sizer = new TableSizer(1);
            addStringVector(sizer, strings);
            const writer = sizer.writer();
            setStringVector(writer, 0, strings);

            expect(writer.bytes()).toStrictEqual(tableOf(strings));
        }
    );

    it('should write a lone surrogate as U+FFFD, as a string field does', () => {
        const view = viewOf(tableOf(['a\uD800', '\uDC00b', '🌍']));

        expect(view.toArray()).toStrictEqual(['a�', '�b', '🌍']);
    });

    it('should read strings longer than the short strings that are read a byte at a time', () => {
        const strings = ['a'.repeat(33), 'é'.repeat(40), '東'.repeat(300), 'b'.repeat(4096)];

        expect(viewOf(tableOf(strings)).toArray()).toStrictEqual(strings);
        expect(viewOf(tableOf(strings)).get(2)).toBe(strings[2]);
    });
});

/** Strings of ASCII, which getStrings() reads as one run */
const ASCII_VECTORS = fc.array(fc.string({ maxLength: 40 }), { minLength: 1, maxLength: 12 });

/** Strings of ASCII among others, which a run holds and reads on their own */
const MIXED_VECTORS = fc.array(fc.oneof(fc.string({ maxLength: 40 }), STRINGS), {
    minLength: 1,
    maxLength: 16
});

/**
 * Lists of many strings, mostly ASCII, whose bytes span several of the runs
 * that getStrings() decodes, of at most 16 KiB
 */
const LONG_VECTORS = fc
    .tuple(
        fc.integer({ min: 100, max: 1500 }),
        fc.integer({ min: 1, max: 60 }),
        fc.array(fc.tuple(fc.nat(), STRINGS), { maxLength: 8 })
    )
    .map(([count, length, others]) => {
        const strings = Array.from({ length: count }, (_, index) =>
            String(index).padStart(length, 'x')
        );
        for (const [at, string] of others) {
            strings[at % count] = string;
        }

        return strings;
    });

/** Compare the first failing string too, including its position and the reason. */
function readOrError(read: () => string[]): string[] | DecodeErrorDetail {
    try {
        return read();
    } catch (error) {
        if (error instanceof DecodeError && error.detail != null) {
            return error.detail;
        }

        throw error;
    }
}

function readEach(view: StringVector): string[] {
    return Array.from({ length: view.length() }, (_, index) => view.get(index));
}

function expectFailure(bytes: Uint8Array, detail: DecodeErrorDetail, layout?: TableLayout): void {
    const view = viewOf(bytes, layout);
    expect(readOrError(() => readEach(view))).toStrictEqual(detail);
    expect(readOrError(() => view.toArray())).toStrictEqual(detail);
}

describe('reading every string at once', () => {
    property.prop([ASCII_VECTORS])(
        'should read lists of ASCII as each string on its own',
        strings => {
            expect(viewOf(tableOf(strings)).toArray()).toStrictEqual(strings);
        }
    );

    property.prop([MIXED_VECTORS])(
        'should read lists of strings of ASCII among others as each string on its own',
        strings => {
            expect(viewOf(tableOf(strings)).toArray()).toStrictEqual(strings);
        }
    );

    property.prop([LONG_VECTORS], { numRuns: 30 })(
        'should read lists longer than a run as each string on its own',
        strings => {
            expect(viewOf(tableOf(strings)).toArray()).toStrictEqual(strings);
        }
    );

    property.prop([
        fc.oneof(ASCII_VECTORS, VECTORS, MIXED_VECTORS),
        fc.array(fc.tuple(fc.nat(), fc.integer({ min: 0, max: 255 })), {
            minLength: 1,
            maxLength: 4
        })
    ])(
        'should read what reading each string on its own reads, and throw DecodeError where any of them does',
        (strings, overwrites) => {
            const bytes = tableOf(strings);
            for (const [at, byte] of overwrites) {
                // Past the table's offset, so that the vector is found
                bytes[4 + (at % (bytes.length - 4))] = byte;
            }

            let view: StringVector;
            try {
                view = viewOf(bytes);
            } catch (error) {
                expect(error).toBeInstanceOf(DecodeError);
                return;
            }

            const each = readOrError(() => readEach(view));
            expect(readOrError(() => view.toArray())).toStrictEqual(each);
        }
    );

    property.prop(
        [
            LONG_VECTORS,
            fc.array(fc.tuple(fc.nat(), fc.integer({ min: 0, max: 255 })), {
                minLength: 1,
                maxLength: 4
            })
        ],
        { numRuns: 30 }
    )(
        'should read a corrupted list longer than a run as reading each string reads it',
        (strings, overwrites) => {
            const bytes = tableOf(strings);
            for (const [at, byte] of overwrites) {
                bytes[4 + (at % (bytes.length - 4))] = byte;
            }

            let view: StringVector;
            try {
                view = viewOf(bytes);
            } catch (error) {
                expect(error).toBeInstanceOf(DecodeError);
                return;
            }

            const each = readOrError(() => readEach(view));
            expect(readOrError(() => view.toArray())).toStrictEqual(each);
        }
    );

    it.each([0, 31, 32, 33, 16_383, 16_384, 16_385])(
        'should read a sparse list with %s payload bytes after two empty strings',
        length => {
            const strings = new Array<string>(8192).fill('');
            strings[4096] = 'a'.repeat(length);
            const view = viewOf(tableOf(strings));

            const all = view.toArray();
            expect(all).toStrictEqual(strings);
            expect(all).toStrictEqual(readEach(view));
        }
    );

    it('should read empty and ASCII strings after consecutive multibyte strings', () => {
        const items = ['', '', 'é', '東', '🌍', '', 'abc', 'def'];
        const strings = Array.from({ length: 8192 }, (_, i) => items[i % items.length]);
        const view = viewOf(tableOf(strings));

        const all = view.toArray();
        expect(all).toStrictEqual(strings);
        expect(all).toStrictEqual(readEach(view));
    });

    it.each(['uint8', 'uint16'] as const)(
        'should read and reject a run of strings whose ends are %s',
        offsetType => {
            const layout = TableLayout.create({ offsetType });
            const strings = [
                ...new Array<string>(60).fill(''),
                'a',
                'y'.repeat(20),
                'é',
                '東',
                '',
                'z'.repeat(20),
                'tail'.repeat(5)
            ];
            const bytes = tableOf(strings, layout);
            const view = viewOf(bytes, layout);

            const all = view.toArray();
            expect(all).toStrictEqual(strings);
            expect(all).toStrictEqual(readEach(view));

            // The last string starts 20 bytes before the end
            const position = bytes.length - 20;
            bytes[bytes.length - 1] = 0xff;
            expectFailure(bytes, { kind: 'invalid-utf8', position }, layout);
            expectFailure(
                bytes.subarray(0, -1),
                {
                    kind: 'out-of-range',
                    position,
                    byteLength: 20,
                    available: bytes.length - 1
                },
                layout
            );
        }
    );

    it('should read strings of ASCII before and after the last multibyte character', () => {
        const tail = Array.from({ length: 500 }, (_, i) => String(i).padStart(16, 'x'));
        const strings = ['a', 'b', '東京', 'é', ...tail, '🌍', '', ...tail];
        const view = viewOf(tableOf(strings));

        expect(view.toArray()).toStrictEqual(strings);
    });

    it('should reject invalid UTF-8 before a later truncated string after many empty strings', () => {
        const strings = new Array<string>(8192).fill('');
        strings.push('a'.repeat(40), 'bad', 'last');
        const bytes = tableOf(strings);
        const position = bytes.length - 7;
        bytes[position] = 0xff;

        expectFailure(bytes, { kind: 'invalid-utf8', position });
        expectFailure(bytes.subarray(0, -1), { kind: 'invalid-utf8', position });
    });

    it('should reject a truncated string even when the next string ends at the same offset', () => {
        const bytes = tableOf(['a', 'b', '', 'c', '']);
        const truncated = bytes.subarray(0, -1);

        expectFailure(truncated, {
            kind: 'out-of-range',
            position: truncated.length,
            byteLength: 1,
            available: truncated.length
        });
    });

    it('should reject a decreasing end or truncated payload after a long valid prefix', () => {
        const strings = new Array<string>(8192).fill('');
        strings.push('a'.repeat(32), 'last');
        const bytes = tableOf(strings);
        const position = bytes.length - 4;

        expectFailure(bytes.subarray(0, -1), {
            kind: 'out-of-range',
            position,
            byteLength: 4,
            available: bytes.length - 1
        });

        // Each end is relative to the vector, which follows the table's one offset.
        const ends = new DataView(bytes.buffer, bytes.byteOffset);
        ends.setUint32(4 + 4 * strings.length, position - 4 - 1, true);
        expectFailure(bytes, { kind: 'item-ends-before-start', position, end: position - 1 });
    });

    it('should read a string longer than a run among strings of ASCII', () => {
        const strings = [
            'a',
            'b'.repeat(20),
            'c'.repeat(20_000),
            'd'.repeat(20),
            'é'.repeat(9000),
            'e'.repeat(40)
        ];

        expect(viewOf(tableOf(strings)).toArray()).toStrictEqual(strings);
    });

    it('should read a list of strings outside ASCII after a first of ASCII', () => {
        const strings = ['first', ...Array.from({ length: 50 }, (_, index) => `${index}é東🌍`)];

        expect(viewOf(tableOf(strings)).toArray()).toStrictEqual(strings);
    });

    it.each([0, 2])(
        'should reject a split character after %s multibyte strings in a run',
        count => {
            const prefix = ['first', 'second', ...new Array<string>(count).fill('🌍')];
            const bytes = tableOf([...prefix, 'é東', 'b'.repeat(40)]);
            const ends = new DataView(bytes.buffer, bytes.byteOffset);
            const end = 4 + 4 + prefix.length * 4;
            const position = 4 + ends.getUint32(end - 4, true);

            // Move the end of 'é東' back one byte, splitting 東.
            ends.setUint32(end, ends.getUint32(end, true) - 1, true);
            expectFailure(bytes, { kind: 'invalid-utf8', position });
        }
    );

    it('should read a list whose first strings are ASCII and later ones aren’t', () => {
        const strings = [
            'Stockholm',
            'Oslo',
            'Copenhagen',
            'Helsinki',
            'Zürich',
            '東京',
            'Reykjavík'
        ];

        expect(viewOf(tableOf(strings)).toArray()).toStrictEqual(strings);
    });

    it('should throw DecodeError for a string of a run of ASCII that ends past the run', () => {
        const strings = ['first', 'a'.repeat(20), 'b'.repeat(20), 'c'.repeat(20)];
        const bytes = tableOf(strings);
        // The end of the second string, after the table's offset, the count
        // and the first end, is past the last string's end, within the bytes
        new DataView(bytes.buffer).setUint32(4 + 4 + 4, bytes.length - 4 - 1, true);

        expect(() => viewOf(bytes).toArray()).toThrow(DecodeError);
    });

    it('should throw DecodeError for a string that isn’t valid UTF-8 after a first of ASCII', () => {
        const strings = ['first', 'a'.repeat(20), 'b'.repeat(20)];
        const bytes = tableOf(strings);
        bytes[bytes.length - 1] = 0xff;

        expect(() => viewOf(bytes).toArray()).toThrow(
            new DecodeError({ kind: 'invalid-utf8', position: bytes.length - 20 })
        );
    });
});

describe('a vector of strings viewed and read at once', () => {
    it('should view the vector with getStringVector(), as the view’s constructor does', () => {
        const bytes = tableOf(['north', 'Ö', '東']);
        const reader = new TableReader(bytes);
        const view = getStringVector(reader, reader.rootOffset(0));

        expect(view).toBeInstanceOf(StringVector);
        expect(view.length()).toBe(3);
        expect(view.get(2)).toBe('東');
        expect(view.toArray()).toStrictEqual(getStrings(reader, reader.rootOffset(0)));
    });

    it('should read an earlier string through the view, where getStrings() throws for a later one', () => {
        const bytes = tableOf(['first', 'second', 'third']);
        bytes[bytes.length - 1] = 0xff;
        const reader = new TableReader(bytes);
        const position = reader.rootOffset(0);
        const error = new DecodeError({ kind: 'invalid-utf8', position: bytes.length - 5 });

        const view = getStringVector(reader, position);

        expect(view.get(0)).toBe('first');
        expect(view.get(1)).toBe('second');
        expect(() => view.get(2)).toThrow(error);
        expect(() => getStrings(reader, position)).toThrow(error);
    });

    it('should throw from getStringVector() for ends that lie outside the bytes, as getStrings() does', () => {
        const bytes = tableOf(['a', 'b']);
        const reader = new TableReader(bytes);
        const position = reader.rootOffset(0);
        // A count of 1,000 strings, whose ends the bytes can't hold
        new DataView(bytes.buffer).setUint32(position, 1000, true);

        expect(() => getStringVector(reader, position)).toThrow(DecodeError);
        expect(() => getStrings(reader, position)).toThrow(DecodeError);
    });
});

describe('a vector of strings that readers reject', () => {
    it.each([-1, 2, 0.5, Number.NaN])(
        'should throw RangeError for string %s of a vector of 2',
        index => {
            const view = viewOf(tableOf(['a', 'b']));

            expect(() => view.get(index)).toThrow(
                new RangeError(`Item ${index} is outside the vector of 2 at 4`)
            );
        }
    );
});

describe('a vector of strings that writers reject', () => {
    it('should throw RangeError for strings longer than those sized, without moving the writer', () => {
        const sizer = new TableSizer(1);
        addStringVector(sizer, ['a', 'b']);
        const writer = sizer.writer();

        expect(() => setStringVector(writer, 0, ['a', 'bc'])).toThrow(RangeError);
        expect(() => setStringVector(writer, 0, ['a', 'b', ''])).toThrow(RangeError);
        setStringVector(writer, 0, ['a', 'b']);

        expect(writer.bytes()).toStrictEqual(tableOf(['a', 'b']));
    });

    it('should throw BuildError from bytes() for strings shorter than those sized', () => {
        const sizer = new TableSizer(1);
        addStringVector(sizer, ['ab']);
        const writer = sizer.writer();
        setStringVector(writer, 0, ['a']);

        expect(() => writer.bytes()).toThrow(
            new BuildError({ kind: 'not-as-sized', written: 13, length: 14 })
        );
        expect(() => writer.bytes()).toThrow(
            expect.objectContaining({ detail: { kind: 'not-as-sized', written: 13, length: 14 } })
        );
    });
});
