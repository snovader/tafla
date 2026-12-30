import { describe, expect } from 'hypotes';
import { fc, it } from 'hypotes/fast-check';
import { DecodeError } from 'tafla';
import {
    corruptionOf,
    sliceOf,
    BYTE_OFFSETS,
    CORRUPTIONS,
    SCALAR_VALUES,
    SLICES,
    STRINGS
} from '../conformance/arbitraries.ts';
import { corrupt } from '../conformance/description.ts';
import { Eight, Sixteen, type EightFields, type SixteenFields } from './generated/direct-reads.ts';

// The code generated from direct-reads.tafla, whose `read(bytes)` reads the
// offsets and values of a message straight from the bytes. It must read what
// `fields()` reads through a TableReader, from the same bytes, and reject
// the bytes that it rejects with the same error.

const EIGHT: fc.Arbitrary<EightFields> = fc.record({
    int8: SCALAR_VALUES.int8,
    uint16: SCALAR_VALUES.uint16,
    int32: SCALAR_VALUES.int32,
    uint64: SCALAR_VALUES.uint64,
    float16: SCALAR_VALUES.float16,
    float32: SCALAR_VALUES.float32,
    float64: SCALAR_VALUES.float64,
    name: STRINGS
});

const { uint8 } = SCALAR_VALUES;

const SIXTEEN: fc.Arbitrary<SixteenFields> = fc.record({
    s0: STRINGS,
    uint8,
    bool: fc.boolean(),
    urgency: uint8,
    s1: STRINGS,
    s2: STRINGS,
    s3: STRINGS,
    s4: STRINGS,
    b0: uint8,
    b1: uint8,
    b2: fc.boolean(),
    b3: uint8,
    s5: STRINGS,
    b4: uint8,
    s6: STRINGS,
    s7: STRINGS
});

/** A message that `read()` reads straight from the bytes, and its fields */
interface DirectMessage {
    name: string;
    values: fc.Arbitrary<object>;
    serialize: (values: object) => Uint8Array;
    read: (bytes: Uint8Array) => object;
    fields: (bytes: Uint8Array) => object;
}

const MESSAGES: DirectMessage[] = [
    {
        name: 'Eight',
        values: EIGHT,
        serialize: values => Eight.serialize(values as EightFields),
        read: bytes => Eight.read(bytes),
        fields: bytes => new Eight(bytes).fields()
    },
    {
        name: 'Sixteen',
        values: SIXTEEN,
        serialize: values => Sixteen.serialize(values as SixteenFields),
        read: bytes => Sixteen.read(bytes),
        fields: bytes => new Sixteen(bytes).fields()
    }
];

/** What `read` returns, or the DecodeError that it throws, and no other error */
function outcomeOf(read: () => object): object {
    try {
        return read();
    } catch (error) {
        expect(error).toBeInstanceOf(DecodeError);
        const { message, detail } = error as DecodeError;
        return { message, detail };
    }
}

/** Expects `read()` to give the values of `fields()`, or its DecodeError */
function expectSameReads(message: DirectMessage, bytes: Uint8Array): void {
    expect(outcomeOf(() => message.read(bytes))).toStrictEqual(
        outcomeOf(() => message.fields(bytes))
    );
}

describe.each(MESSAGES)('$name', message => {
    it.prop([message.values, SLICES])(
        'should read back its fields, wherever its bytes lie',
        (values, slice) => {
            const bytes = sliceOf(message.serialize(values), slice);

            expect(message.read(bytes)).toStrictEqual({ ...values });
        }
    );

    it.prop([message.values])('should reject bytes cut at any length as fields() does', values => {
        const bytes = message.serialize(values);

        for (let length = 0; length < bytes.length; length++) {
            expectSameReads(message, bytes.subarray(0, length));
        }
    });

    it.prop([message.values, fc.array(CORRUPTIONS, { minLength: 1, maxLength: 3 }), BYTE_OFFSETS])(
        'should read corrupted bytes, or reject them, as fields() does',
        (values, corruptions, byteOffset) => {
            let bytes = message.serialize(values);
            for (const corruption of corruptions) {
                bytes = corrupt(bytes, corruptionOf(corruption, bytes.length));
            }

            expectSameReads(message, sliceOf(bytes, { byteOffset, fill: 0xff }));
        }
    );

    it.prop([fc.uint8Array({ maxLength: 96 }), BYTE_OFFSETS])(
        'should read arbitrary bytes, or reject them, as fields() does',
        (bytes, byteOffset) => {
            expectSameReads(message, sliceOf(bytes, { byteOffset, fill: 0xff }));
        }
    );
});
