import {
    getStringVectorItem,
    getStruct,
    getStructArray,
    getVectorItemBytes,
    getVectorOffsets,
    DecodeError,
    StringVector,
    TableReader
} from 'tafla';
import type { FieldDescription, Read } from './description.ts';
import { layoutOf, DescriptionReader } from './tables.ts';

/**
 * Performs one of the suite's reads of bytes that aren't a table's
 *
 * @returns The value read, as the suite describes values.
 * @throws {DecodeError} If the read fails.
 */
export function performRead(read: Read): unknown {
    const bytes = new Uint8Array(read.bytes);
    const reader = new TableReader(bytes, layoutOf(read.layout));
    const { position, index, size } = read;

    switch (read.read) {
        case 'field-offset':
            return reader.fieldOffset(position, required(index));

        case 'struct':
            return Array.from(getStruct(reader, position, required(size)));

        case 'struct[]':
            return Array.from(getStructArray(reader, position, required(size)));

        case 'vector':
            return index == null
                ? reader.getVectorLength(position)
                : vectorItem(reader, position, index);

        case 'string[]':
            if (index != null) {
                return stringVectorItem(reader, position, index);
            }

            break;

        default:
            break;
    }

    // Any other reads a value of a field's type, as reading a field does
    const field = {
        type: read.read,
        value: read.value ?? emptyValueOf(read.read)
    } as FieldDescription;
    const value = new DescriptionReader(bytes, read.layout).readField(
        position,
        field
    );

    return 'value' in value ? value.value : undefined;
}

/** A value of a field's type, which a read that fails doesn't need */
function emptyValueOf(type: Read['read']): unknown {
    if (type.endsWith('[]')) {
        return [];
    }

    return type === 'string' ? '' : 0;
}

function required(value: number | undefined): number {
    if (value == null) {
        throw new TypeError('The read needs an index or a size');
    }

    return value;
}

/**
 * Returns the bytes of item `index` of a vector, which finding its position
 * from its ends, with or without its count, and reading every item must
 * all find, or fail at alike
 */
function vectorItem(
    reader: TableReader,
    position: number,
    index: number
): number[] {
    const [item] = agree([
        () => Array.from(getVectorItemBytes(reader, position)[index]),
        () => reader.getVectorOffset(position, index),
        () =>
            reader.getVectorItemOffset(
                position,
                reader.getVectorLength(position),
                index
            ),
        () => getVectorOffsets(reader, position)[index]
    ]);

    return item as number[];
}

/**
 * Returns string `index` of a vector of strings, which its view and the
 * reader's getter of one string must both find, or fail at alike
 */
function stringVectorItem(
    reader: TableReader,
    position: number,
    index: number
): string {
    const [string] = agree([
        () => new StringVector(reader, position).get(index),
        () =>
            getStringVectorItem(
                reader,
                position,
                reader.getVectorLength(position),
                index
            )
    ]);

    return string as string;
}

/**
 * Calls each way of reading a value, which must all return or all throw a
 * `DecodeError` of the same kind and numbers, and returns what they return
 *
 * @throws {DecodeError} What they throw.
 */
function agree(reads: Array<() => unknown>): unknown[] {
    const errors: unknown[] = [];
    const values: unknown[] = [];
    for (const read of reads) {
        try {
            values.push(read());
        } catch (error) {
            errors.push(error);
        }
    }

    if (errors.length === 0) {
        return values;
    }

    const [first] = errors;
    const details = errors.map(error =>
        error instanceof DecodeError ? JSON.stringify(error.detail) : error
    );
    if (
        errors.length !== reads.length ||
        details.some(detail => detail !== details[0])
    ) {
        throw new Error(
            `The ways of reading disagree: ${details.join(', ')}, and ${values.length} returned`
        );
    }

    throw first;
}
