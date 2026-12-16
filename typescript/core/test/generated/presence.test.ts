import { describe, it as example, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { readFloat16, writeFloat16, DecodeError, TableBuilder, TableLayout } from 'tafla';
import {
    corruptionOf,
    sliceOf,
    CORRUPTIONS,
    SCALAR_VALUES,
    SLICES,
    STRINGS
} from '../conformance/arbitraries.ts';
import { corrupt } from '../conformance/description.ts';
import { expectValuesOrDecodeError } from './expectations.ts';
import * as javascript from './presence/javascript/presence.js';
import * as typescript from './presence/typescript/presence.ts';

// The code generated from schemas/presence.tafla, in TypeScript and in
// JavaScript: optional fields, which its writers leave out with an offset of
// 0, and fields that a later version of a message or a later revision of a
// table appends, which its readers return as undefined from the tables that
// don't hold them

type Presence = typeof typescript | typeof javascript;

const PRESENCE: Array<[string, Presence]> = [
    ['TypeScript', typescript],
    ['JavaScript', javascript]
];

/** A value, or undefined as often as not */
function optional<T>(values: fc.Arbitrary<T>): fc.Arbitrary<T | undefined> {
    return fc.option(values, { nil: undefined, freq: 2 });
}

const UINT16S = fc.integer({ min: 0, max: 0xffff });
const UINT32S = fc.integer({ min: 0, max: 0xffff_ffff });
const INT32S = fc.integer({ min: -0x8000_0000, max: 0x7fff_ffff });
const FLOAT32S = fc.float();

const POINT_FIELDS = fc.record({
    x: fc.double(),
    y: fc.double(),
    z: fc.double(),
    label: optional(fc.string())
});
const ENTRY_FIELDS = fc.record({ key: UINT16S, note: optional(fc.string()), weight: FLOAT32S });

const RECORD_FIELDS: fc.Arbitrary<typescript.RecordFields> = fc.record({
    id: UINT32S,
    name: optional(fc.string()),
    values: optional(fc.array(fc.double(), { maxLength: 4 })),
    origin: optional(POINT_FIELDS),
    flag: optional(fc.boolean()),
    entries: optional(fc.array(ENTRY_FIELDS, { maxLength: 3 })),
    total: optional(fc.bigInt({ min: -(2n ** 63n), max: 2n ** 63n - 1n })),
    label: fc.string(),
    extent: optional(fc.record({ width: FLOAT32S, height: FLOAT32S }))
});

// The defaults that the schema gives the scalars that may be missing
const FLAG_DEFAULT = true;
const TOTAL_DEFAULT = -1n;
const Z_DEFAULT = -0.5;
const WEIGHT_DEFAULT = Math.fround(0.1);
const COUNT_DEFAULT = 7;

/** The first version of a record's fields, without those of version 2 */
function firstVersionOf(fields: typescript.RecordFields): typescript.RecordV1Fields {
    const { origin, entries } = fields;

    return {
        id: fields.id,
        name: fields.name,
        values: fields.values,
        origin: origin && { x: origin.x, y: origin.y },
        flag: fields.flag,
        entries: entries?.map(({ key, note }) => ({ key, note })),
        total: fields.total
    };
}

type Record = typescript.Record | javascript.Record;
type RecordV1 = typescript.RecordV1 | javascript.RecordV1;

/**
 * Reads every field of a record through its getters, with its arrays and
 * views as plain arrays, undefined for each field but a scalar that it
 * doesn't hold, and each scalar that may be missing as its getter's value
 * and whether `has<Field>()` finds it
 */
function readRecord(record: Record): object {
    const extent = record.extent();

    return {
        ...readFirstVersion(record),
        origin: readPoint(record.origin()),
        entries: readEntries(record.entries()),
        label: record.label(),
        extent: extent && { width: extent.width(), height: extent.height() }
    };
}

function readFirstVersion(record: Record | RecordV1): object {
    const values = record.values();

    return {
        id: record.id(),
        name: record.name(),
        values: values && Array.from(values),
        origin: record.origin() && { x: record.origin()!.x(), y: record.origin()!.y() },
        flag: [record.flag(), record.hasFlag()],
        entries: readEntriesV1(record.entries()),
        total: [record.total(), record.hasTotal()]
    };
}

function readPoint(point: typescript.Point | javascript.Point | undefined): unknown {
    return (
        point && {
            x: point.x(),
            y: point.y(),
            z: [point.z(), point.hasZ()],
            label: point.label()
        }
    );
}

function readEntries(
    entries: typescript.EntryVector | javascript.EntryVector | undefined
): unknown {
    if (entries == null) {
        return undefined;
    }

    return Array.from({ length: entries.length() }, (_, index) => {
        const entry = entries.get(index);
        return {
            key: entry.key(),
            note: entry.note(),
            weight: [entry.weight(), entry.hasWeight()]
        };
    });
}

function readEntriesV1(
    entries:
        | typescript.EntryVector
        | javascript.EntryVector
        | typescript.EntryV1Vector
        | javascript.EntryV1Vector
        | undefined
): unknown {
    if (entries == null) {
        return undefined;
    }

    return Array.from({ length: entries.length() }, (_, index) => {
        const entry = entries.get(index);
        return { key: entry.key(), note: entry.note() };
    });
}

/** A scalar that may be missing, as its getter and `has<Field>()` read it */
function scalar<T>(value: T | undefined, missing: T): [T, boolean] {
    return value === undefined ? [missing, false] : [value, true];
}

/**
 * A record's fields as its getters return them: absent fields undefined,
 * and each absent scalar its default
 */
function expectedRecord(fields: typescript.RecordFields): object {
    const { origin, entries } = fields;

    return {
        ...expectedFirstVersion(firstVersionOf(fields)),
        origin: origin && { ...origin, z: scalar(origin.z, Z_DEFAULT) },
        entries: entries?.map(({ key, note, weight }) => ({
            key,
            note,
            weight: scalar(weight, WEIGHT_DEFAULT)
        })),
        label: fields.label,
        extent: fields.extent
    };
}

function expectedFirstVersion(fields: typescript.RecordV1Fields): object {
    return {
        ...fields,
        values: fields.values && Array.from(fields.values),
        flag: scalar(fields.flag, FLAG_DEFAULT),
        total: scalar(fields.total, TOTAL_DEFAULT)
    };
}

/** The fields of version 1, as a reader of version 2 reads them */
function expectedFromFirstVersion(fields: typescript.RecordV1Fields): unknown {
    return {
        ...expectedFirstVersion(fields),
        origin: fields.origin && { ...fields.origin, z: [Z_DEFAULT, false], label: undefined },
        entries: fields.entries?.map(({ key, note }) => ({
            key,
            note,
            weight: [WEIGHT_DEFAULT, false]
        })),
        label: undefined,
        extent: undefined
    };
}

/**
 * The fields of a `Measured` and of its first version, with their arrays of
 * float16s written as their bits
 */
interface MeasuredFields extends typescript.MeasuredFields {
    ratios?: Float16Array | undefined;
}

interface MeasuredV1Fields extends typescript.MeasuredV1Fields {
    ratios?: Float16Array | undefined;
}

const UINT8S = fc.integer({ min: 0, max: 0xff });

/** Float16s exactly, NaN too, and numbers of any magnitude, which round to them */
const FLOAT16_INPUTS = fc.oneof(SCALAR_VALUES.float16, fc.double());

/**
 * Float16s of any bits, NaNs with any payload too, which a writer copies as
 * they are from a Float16Array
 */
const FLOAT16_ARRAYS = fc
    .array(UINT16S, { maxLength: 4 })
    .map(bits => new Float16Array(Uint16Array.from(bits).buffer));

const BOOL_ARRAYS = fc.array(fc.boolean(), { maxLength: 4 });
const STRING_VECTORS = fc.array(STRINGS, { maxLength: 3 });

const DETAIL_FIELDS: fc.Arbitrary<typescript.DetailFields> = fc.record({
    count: UINT8S,
    names: optional(STRING_VECTORS),
    flags: optional(BOOL_ARRAYS),
    ratio: optional(FLOAT16_INPUTS)
});

const MEASURED_FIELDS: fc.Arbitrary<MeasuredFields> = fc.record({
    id: UINT32S,
    ratio: optional(FLOAT16_INPUTS),
    ratios: optional(FLOAT16_ARRAYS),
    flags: optional(BOOL_ARRAYS),
    names: optional(STRING_VECTORS),
    detail: optional(DETAIL_FIELDS),
    tags: STRING_VECTORS,
    scale: FLOAT16_INPUTS
});

// The default that the schema gives a measured message's ratio
const RATIO_DEFAULT = 1.5;

/** The first version of a measured message's fields, with a detail of the first revision */
function firstVersionOfMeasured(fields: MeasuredFields): MeasuredV1Fields {
    const { detail } = fields;

    return {
        id: fields.id,
        ratio: fields.ratio,
        ratios: fields.ratios,
        flags: fields.flags,
        names: fields.names,
        detail: detail && { count: detail.count }
    };
}

type Measured = typescript.Measured | javascript.Measured;
type MeasuredV1 = typescript.MeasuredV1 | javascript.MeasuredV1;

/**
 * Reads every field of a measured message through its getters, float16s as
 * the numbers that they widen to, an array of them as its bits, an array of
 * bools as its bytes and a vector of strings as its strings
 */
function readMeasured(measured: Measured): object {
    return {
        ...readMeasuredFirstVersion(measured),
        detail: readDetail(measured.detail()),
        tags: measured.tags()?.toArray(),
        scale: [measured.scale(), measured.hasScale()]
    };
}

function readMeasuredFirstVersion(measured: Measured | MeasuredV1): object {
    const ratios = measured.ratios();
    const flags = measured.flags();
    const detail = measured.detail();

    return {
        id: measured.id(),
        ratio: [measured.ratio(), measured.hasRatio()],
        ratios: ratios && float16Bits(ratios),
        flags: flags && Array.from(flags),
        names: measured.names()?.toArray(),
        detail: detail && { count: detail.count() }
    };
}

function readDetail(detail: typescript.Detail | javascript.Detail | undefined): unknown {
    const flags = detail?.flags();

    return (
        detail && {
            count: detail.count(),
            names: detail.names()?.toArray(),
            flags: flags && Array.from(flags),
            ratio: [detail.ratio(), detail.hasRatio()]
        }
    );
}

/**
 * The number that `value` reads back as from a float16, rounded as the
 * runtime writes it, a NaN as the quiet NaN
 */
function asFloat16(value: number): number {
    const bytes = new Uint8Array(2);
    writeFloat16(bytes, 0, value);

    return readFloat16(bytes, 0);
}

/** A float16 that may be missing, as its getter and `has<Field>()` read it */
function float16Scalar(value: number | undefined, missing: number): [number, boolean] {
    return scalar(value == null ? undefined : asFloat16(value), missing);
}

/** The bits of float16s, as they lie in memory */
function float16Bits(values: Float16Array): number[] {
    return Array.from(new Uint16Array(values.buffer, values.byteOffset, values.length));
}

/** The bytes of an array of bools: 1 for true and 0 for false */
function boolBytes(flags: MeasuredV1Fields['flags']): number[] | undefined {
    return flags?.map(Number);
}

/**
 * A measured message's fields as its getters return them: absent fields
 * undefined, and each absent float16 its default
 */
function expectedMeasured(fields: MeasuredFields): object {
    const { detail } = fields;

    return {
        ...expectedMeasuredFirstVersion(firstVersionOfMeasured(fields)),
        detail: detail && {
            count: detail.count,
            names: detail.names,
            flags: boolBytes(detail.flags),
            ratio: float16Scalar(detail.ratio, 0)
        },
        tags: fields.tags,
        scale: float16Scalar(fields.scale, 0)
    };
}

function expectedMeasuredFirstVersion(fields: MeasuredV1Fields): object {
    return {
        id: fields.id,
        ratio: float16Scalar(fields.ratio, RATIO_DEFAULT),
        ratios: fields.ratios && float16Bits(fields.ratios),
        flags: boolBytes(fields.flags),
        names: fields.names,
        detail: fields.detail
    };
}

/**
 * The fields of version 1, as a reader of version 2 reads them: the fields
 * of version 2 and of the detail's second revision missing
 */
function expectedMeasuredFromFirstVersion(fields: MeasuredFields): unknown {
    const { detail } = fields;

    return {
        ...expectedMeasured(fields),
        detail: detail && {
            count: detail.count,
            names: undefined,
            flags: undefined,
            ratio: [0, false]
        },
        tags: undefined,
        scale: [0, false]
    };
}

describe.each(PRESENCE)('%s', (_, presence) => {
    describe('optional fields', () => {
        it.prop([RECORD_FIELDS, SLICES])(
            'should read back every field of a Record, and undefined or its default for each absent one, wherever its bytes lie',
            (fields, slice) => {
                const bytes = sliceOf(presence.Record.serialize(fields), slice);

                expect(readRecord(new presence.Record(bytes))).toEqual(expectedRecord(fields));
            }
        );

        it.prop([RECORD_FIELDS])(
            'should write into reused bytes what it writes into new ones, absent fields included',
            fields => {
                const written = presence.Record.serialize(fields);
                const reused = new Uint8Array(written.length + 8).fill(0xff);

                expect(presence.Record.serializeInto(fields, reused)).toStrictEqual(written);
            }
        );

        example('should write an absent field as TableBuilder.setAbsent() does', () => {
            const written = presence.Record.serialize({ id: 7, label: 'a' });

            const builder = new TableBuilder(
                9,
                TableLayout.create({ sized: true, version: presence.Record.FORMAT_VERSION })
            );
            builder.setUint32(7);
            for (let index = 1; index < 7; index++) {
                builder.setAbsent();
            }
            builder.setString('a');
            builder.setAbsent();

            expect(written).toStrictEqual(builder.bytes());
        });

        it.prop([MEASURED_FIELDS, SLICES])(
            'should read back the float16s, arrays of float16s and of bools and vectors of strings of a Measured, and undefined or the default for each absent one, wherever its bytes lie',
            (fields, slice) => {
                const bytes = sliceOf(presence.Measured.serialize(fields), slice);

                expect(readMeasured(new presence.Measured(bytes))).toEqual(
                    expectedMeasured(fields)
                );
            }
        );

        // A getter that returns a vector of strings for the writer's check of
        // its presence, but not for the sizer or the writer's own read of it,
        // must not have the writer copy what the scratch held before
        example(
            "should throw TypeError, as serializeInto() does, rather than copy another message's strings, for a vector of strings that the sizer left out and the writer is given as undefined",
            () => {
                presence.MeasuredV1.serialize({ id: 1, names: ['before'] });
                const changing = (): typescript.MeasuredV1Fields => {
                    let reads = 0;
                    return Object.defineProperty({ id: 2 }, 'names', {
                        enumerable: true,
                        get: () => (reads++ === 1 ? ['x'] : undefined)
                    });
                };

                expect(() =>
                    presence.MeasuredV1.serializeInto(changing(), new Uint8Array(64))
                ).toThrow(TypeError);
                expect(() => presence.MeasuredV1.serialize(changing())).toThrow(TypeError);
            }
        );
    });

    describe('versions', () => {
        it.prop([RECORD_FIELDS])(
            'should read a Record of the first version, with undefined or the default for each field that the second added, in nested tables too',
            fields => {
                const first = firstVersionOf(fields);
                const bytes = presence.RecordV1.serialize(first);

                expect(readRecord(new presence.Record(bytes))).toEqual(
                    expectedFromFirstVersion(first)
                );
            }
        );

        it.prop([fc.integer({ min: 0, max: 0xffff_ffff }), RECORD_FIELDS])(
            'should reject a Record of a version before the first or after its own',
            (version, fields) => {
                const bytes = presence.Record.serialize(fields);
                new DataView(bytes.buffer, bytes.byteOffset).setUint32(4, version, true);

                const reads = version >= 1 && version <= 2;
                if (reads) {
                    expect(() => new presence.Record(bytes)).not.toThrow();
                } else {
                    expect(() => new presence.Record(bytes)).toThrow(DecodeError);
                    expect(() => new presence.Record(bytes)).toThrow(
                        expect.objectContaining({
                            detail: {
                                kind: 'version-outside-range',
                                version,
                                first: presence.Record.FIRST_VERSION,
                                last: presence.Record.FORMAT_VERSION
                            }
                        })
                    );
                }
                expect(presence.Record.versionOf(bytes)).toBe(version);
            }
        );

        it.prop([MEASURED_FIELDS, SLICES])(
            'should read a Measured of the first version, without the fields that the second added, in its detail too',
            (fields, slice) => {
                const first = firstVersionOfMeasured(fields);
                const bytes = sliceOf(presence.MeasuredV1.serialize(first), slice);

                expect(presence.Measured.versionOf(bytes)).toBe(1);
                expect(readMeasured(new presence.Measured(bytes))).toEqual(
                    expectedMeasuredFromFirstVersion(fields)
                );
                expect(readMeasuredFirstVersion(new presence.MeasuredV1(bytes))).toEqual(
                    expectedMeasuredFirstVersion(first)
                );
            }
        );

        example('should keep rejecting other versions with a reader of one version', () => {
            const bytes = presence.Record.serialize({ id: 1, label: '' });

            expect(() => new presence.RecordV1(bytes)).toThrow(DecodeError);
        });

        it.prop([UINT32S, UINT16S])(
            'should read a Sample of the first revision, without a version, with the default for the field that the second appended',
            (key, count) => {
                const first = presence.SampleV1.serialize({ key });
                const second = presence.Sample.serialize({ key, count });

                expect(new presence.Sample(first).key()).toBe(key);
                expect(new presence.Sample(first).count()).toBe(COUNT_DEFAULT);
                expect(new presence.Sample(first).hasCount()).toBe(false);
                expect(new presence.Sample(second).count()).toBe(count);
                expect(new presence.Sample(second).hasCount()).toBe(true);
                // A reader of the first revision reads its fields of a later one
                expect(new presence.SampleV1(second).key()).toBe(key);
            }
        );

        it.prop([UINT32S, fc.string(), UINT32S])(
            'should compare versions past the largest 32-bit signed integer to find the fields that a later version added',
            (id, label, count) => {
                const earlier = presence.WideV1.serialize({ id });
                const later = presence.Wide.serialize({ id, label, count });

                expect(presence.Wide.versionOf(earlier)).toBe(2_147_483_647);
                expect(new presence.Wide(earlier).id()).toBe(id);
                expect(new presence.Wide(earlier).label()).toBeUndefined();
                expect(new presence.Wide(earlier).count()).toBe(7);
                expect(new presence.Wide(earlier).hasCount()).toBe(false);

                expect(presence.Wide.versionOf(later)).toBe(4_294_967_295);
                expect(new presence.Wide(later).label()).toBe(label);
                expect(new presence.Wide(later).count()).toBe(count);
                expect(new presence.Wide(later).hasCount()).toBe(true);
            }
        );

        it.prop([INT32S, INT32S])(
            'should read an Interval of either version, whose fields both hold, and reject every other version',
            (start, stop) => {
                const first = new presence.Interval(presence.IntervalV1.serialize({ start, stop }));
                expect(first.start()).toBe(start);
                expect(first.stop()).toBe(stop);

                for (const version of [0, 1, 2, 3, 0xffff_ffff]) {
                    const bytes = presence.Interval.serialize({ start, stop });
                    new DataView(bytes.buffer, bytes.byteOffset).setUint32(0, version, true);

                    if (version === 1 || version === 2) {
                        expect(new presence.Interval(bytes).stop()).toBe(stop);
                    } else {
                        expect(() => new presence.Interval(bytes)).toThrow(DecodeError);
                    }
                }
            }
        );
    });

    describe('untrusted bytes', () => {
        it.prop([RECORD_FIELDS, fc.array(CORRUPTIONS, { minLength: 1, maxLength: 3 })])(
            'should read a corrupted Record as values, undefined or DecodeError, never another error',
            (fields, corruptions) => {
                let bytes = presence.Record.serialize(fields);
                for (const corruption of corruptions) {
                    bytes = corrupt(bytes, corruptionOf(corruption, bytes.length));
                }

                expectValuesOrDecodeError(() => readRecord(new presence.Record(bytes)));
            }
        );

        it.prop([MEASURED_FIELDS, fc.array(CORRUPTIONS, { minLength: 1, maxLength: 3 })])(
            'should read a corrupted Measured as values, undefined or DecodeError, never another error',
            (fields, corruptions) => {
                let bytes = presence.Measured.serialize(fields);
                for (const corruption of corruptions) {
                    bytes = corrupt(bytes, corruptionOf(corruption, bytes.length));
                }

                expectValuesOrDecodeError(() => readMeasured(new presence.Measured(bytes)));
            }
        );

        it.prop([fc.uint8Array({ maxLength: 48 })])(
            'should read arbitrary bytes as a Sample without a version as values, undefined or DecodeError',
            bytes => {
                expectValuesOrDecodeError(() => new presence.Sample(bytes).count());
                expectValuesOrDecodeError(() => new presence.Sample(bytes).hasCount());
                expectValuesOrDecodeError(() => new presence.Sample(bytes).key());
            }
        );
    });
});
