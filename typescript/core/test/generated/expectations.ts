import { expect } from 'hypotes';
import { DecodeError } from 'tafla';

/**
 * Expects reading bytes to return values or throw `DecodeError`, rather than
 * any other error
 */
export function expectValuesOrDecodeError(read: () => unknown): void {
    try {
        read();
    } catch (error) {
        expect(error).toBeInstanceOf(DecodeError);
    }
}

/**
 * The bytes that a message's `serializeBorrowed()` lends, copied, as a
 * caller that keeps them copies them, since the next borrowed write of any
 * message writes over them
 */
export function lentBytes<Fields>(
    message: { serializeBorrowed(fields: Fields): Uint8Array },
    fields: Fields
): Uint8Array {
    return message.serializeBorrowed(fields).slice();
}

/**
 * A value with each typed array in it copied to a plain array, to compare what
 * `fields()` reads, whose arrays are typed, with fields written from plain
 * arrays
 */
export function withPlainArrays(value: unknown): unknown {
    if (ArrayBuffer.isView(value)) {
        return Array.from(value as unknown as ArrayLike<unknown>);
    }
    if (Array.isArray(value)) {
        return value.map(withPlainArrays);
    }
    if (typeof value === 'object' && value !== null) {
        const entries = Object.entries(value).map(([key, field]) => [
            key,
            withPlainArrays(field)
        ]);
        return Object.fromEntries(entries);
    }

    return value;
}
