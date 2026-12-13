import { BuildError } from './errors.ts';
import type { OffsetSize } from './types.ts';

// The table scratch: bytes kept between calls, into which the code that
// tafla-gen generates writes a whole table, and which it lends to its
// caller, rather than allocating bytes of the table's length. The scratch
// has room for the most bytes that the table can take, which the generated
// code adds up from its fields' lengths alone, 3 bytes for each UTF-16 code
// unit of a string, so a `TableWriter.forward()` writes each field once,
// forward, each string encoded straight into the table, without a sizer,
// and `finish()` then writes the header, once the table's length is known.
//
// The scratch belongs to the module, and to whoever rented it until they
// give it back: `takeTableScratch()` takes it, and `lendTableScratch()`
// gives it back as it returns the table. Code that runs in between, such as
// a getter of the fields, and writes a table of its own, takes another,
// which is allocated for it, so both tables are written whole. The scratch
// given back last is the one that the module keeps. It's separate from the
// string scratch, so that a table written into new bytes leaves the last
// one lent as it was.

/**
 * The most room that a table scratch has, and the most bytes that the
 * module keeps for one, 64 KiB. `takeTableScratch()` returns `undefined`
 * for a table that may take more, which its serializer writes into new
 * bytes.
 *
 * It's for the code that tafla-gen generates, and may change with the
 * generator, which relies on its value: it writes a message of fixed fields
 * alone that's longer into new bytes without taking the scratch. Its tests
 * check that the two agree.
 */
export const MAX_TABLE_SCRATCH_BYTES = 0x1_0000;

/** The length of the first scratch, which doubles from it */
const INITIAL_BYTES = 4096;

/** The most bytes of UTF-8 that a UTF-16 code unit takes */
const MAX_UNIT_BYTES = 3;

/** The scratch that the module keeps, which is undefined before the first and while it's rented */
let kept: Uint8Array | undefined;

/**
 * Takes the table scratch, with room for the `room` bytes that a table may
 * take, from the module, until `lendTableScratch()` gives it back. Its
 * bytes aren't zero: the table's writer writes every byte of the table.
 *
 * It's for the code that tafla-gen generates, and may change with the
 * generator, as the other functions of the scratch may.
 *
 * @returns The scratch's bytes, at least `room` long, which a scratch
 * rented while another is has of its own, or `undefined` if the table may
 * take more than {@link MAX_TABLE_SCRATCH_BYTES}, or `room` isn't a number
 * of bytes, and is to be written into new bytes instead.
 */
export function takeTableScratch(room: number): Uint8Array | undefined {
    const bytes = kept;
    if (bytes !== undefined && room <= bytes.length) {
        kept = undefined;
        return bytes;
    }

    return allocate(room, bytes);
}

/**
 * New bytes for a scratch of `room` bytes, twice the length of the one that
 * the module keeps, or of {@link INITIAL_BYTES}, until they're long enough,
 * or `undefined` if `room` is more than {@link MAX_TABLE_SCRATCH_BYTES}. A
 * kept scratch whose buffer a caller transferred has no bytes, and counts
 * as none.
 */
function allocate(
    room: number,
    bytes: Uint8Array | undefined
): Uint8Array | undefined {
    if (!(room <= MAX_TABLE_SCRATCH_BYTES)) {
        return undefined;
    }

    let length = Math.max(INITIAL_BYTES, 2 * (bytes?.length ?? 0));
    while (length < room) {
        length *= 2;
    }

    return new Uint8Array(Math.min(length, MAX_TABLE_SCRATCH_BYTES));
}

/**
 * Gives `bytes`, a scratch that `takeTableScratch()` took with `room`
 * bytes, back to the module, which keeps them for the next table, and
 * returns `table`, the view of the table that was written into them, as
 * `TableWriter.finish()` or `TableWriter.tableBytes()` returns it. The table
 * is valid until the module's next table is written into the scratch.
 *
 * A scratch that's taken and not given back, as when a getter of the
 * fields, or the writer, throws before this is called, is left to the
 * collector, and the next take allocates another.
 *
 * @throws {BuildError} Of kind `'not-as-sized'`, if the table is longer
 * than its room, which the generated code adds up so that it never is,
 * unless its fields changed while it was written. The scratch is given back
 * first.
 */
export function lendTableScratch(
    bytes: Uint8Array,
    room: number,
    table: Uint8Array
): Uint8Array {
    kept = bytes;
    if (table.length > room) {
        throw overrun(table.length, room);
    }

    return table;
}

/** The error for a table of `length` bytes written into `room` bytes of room */
function overrun(length: number, room: number): BuildError {
    return new BuildError({
        kind: 'not-as-sized',
        written: length,
        length: room
    });
}

/**
 * The most bytes that a vector of `strings` takes in a table of offsets of
 * `offsetSize` bytes, as the table scratch's room for them: its count, the
 * end of each string, and 3 bytes for each UTF-16 code unit of them.
 *
 * It's for the code that tafla-gen generates, which adds it to a table's
 * room.
 */
export function stringVectorRoom(
    strings: readonly string[],
    offsetSize: OffsetSize
): number {
    let units = 0;
    for (const string of strings) {
        units += string.length;
    }

    return (strings.length + 1) * offsetSize + MAX_UNIT_BYTES * units;
}
