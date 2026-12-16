import { BuildError } from './errors.ts';
import type { OffsetSize } from './types.ts';

// A table scratch: bytes kept between calls, into which the code that
// tafla-gen generates writes a whole table, and which it lends to its
// caller, rather than allocating bytes of the table's length. The scratch
// has room for the most bytes that the table can take, which the generated
// code adds up from its fields' lengths alone, 3 bytes for each UTF-16 code
// unit of a string, so a `TableWriter.forward()` writes each field once,
// forward, each string encoded straight into the table, without a sizer,
// and `finish()` then writes the header, once the table's length is known.
//
// The caller holds the scratch, a `TableScratch`, and passes it to each
// write: `takeTableScratch()` takes its bytes, and `lendTableScratch()`
// gives them back as it returns the table. Code that runs in between, such
// as a getter of the fields, and writes a table into the same scratch,
// takes other bytes, which are allocated for it, so both tables are written
// whole. The bytes given back last are those that the scratch keeps. It's
// separate from the string scratch, so that a table written into new bytes
// leaves the last one lent as it was.

/**
 * The most room that a table scratch has, and the most bytes that a
 * scratch keeps, 64 KiB. `takeTableScratch()` returns `undefined` for a
 * table that may take more, which its serializer writes into new bytes.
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

/** Takes a scratch's bytes: {@link takeTableScratch} */
let take: (scratch: TableScratch, room: number) => Uint8Array | undefined;

/** Gives a scratch's bytes back: {@link lendTableScratch} */
let lend: (
    scratch: TableScratch,
    bytes: Uint8Array,
    room: number,
    table: Uint8Array
) => Uint8Array;

/**
 * Bytes that a generated `serializeBorrowed()` writes a message into, and
 * lends to its caller, rather than allocating bytes of the message's length
 * for each. The view that it returns is valid until the next
 * `serializeBorrowed()` given the same scratch, which writes over it.
 *
 * A caller that keeps the bytes lent, uses them after an `await`, or gives
 * them to an API that keeps them, such as a stream's `write()`, copies them
 * with `slice()`, and never transfers the view's `buffer`, which holds the
 * scratch's other bytes too. Code whose messages must stay valid while
 * other code writes its own holds a scratch of its own; `DEFAULT` is shared
 * by every caller that passes it.
 *
 * ```ts
 * const scratch = new TableScratch();
 * socket.send(Point.serializeBorrowed(scratch, { x: 1, y: 2 }));
 * ```
 *
 * A scratch keeps the bytes of the longest message written into it since its
 * first, up to {@link MAX_TABLE_SCRATCH_BYTES}, 4 KiB at first and doubled
 * as needed. A message that may take more is written into new bytes. A
 * scratch isn't shared between threads: each worker has the scratches that
 * it creates, and a `DEFAULT` of its own.
 */
export class TableScratch {
    static {
        // oxlint-disable eslint/no-underscore-dangle -- the scratch's own field, which the rule allows only after `this`
        take = (scratch, room) => {
            const bytes = scratch._bytes;
            if (bytes !== undefined && room <= bytes.length) {
                scratch._bytes = undefined;
                return bytes;
            }

            return allocate(room, bytes);
        };

        lend = (scratch, bytes, room, table) => {
            scratch._bytes = bytes;
            if (table.length > room) {
                throw overrun(table.length, room);
            }

            return table;
        };
        // oxlint-enable eslint/no-underscore-dangle
    }

    /**
     * The scratch of callers that don't hold one of their own. A view that
     * it lends is valid until any code's next `serializeBorrowed()` given
     * it, a library's included.
     */
    static readonly DEFAULT: TableScratch = new TableScratch();

    /**
     * The bytes that the scratch keeps, which are undefined before its first
     * message and while a message is written into them
     */
    private _bytes: Uint8Array | undefined = undefined;

    /**
     * The length of the bytes that the scratch keeps now: 0 before its first
     * message, after `release()`, and while a message is written into them.
     */
    retainedBytes(): number {
        return this._bytes?.length ?? 0;
    }

    /**
     * Drops the scratch's bytes, which the next message allocates again, at
     * 4 KiB. A view that it lent keeps them alive, and stays as it is. A
     * message that's being written into them, as by a getter of its fields
     * that calls this, gives them back when it's written.
     */
    release(): void {
        this._bytes = undefined;
    }
}

/**
 * Takes the bytes of `scratch`, with room for the `room` bytes that a table
 * may take, until `lendTableScratch()` gives them back. Its bytes aren't
 * zero: the table's writer writes every byte of the table.
 *
 * It's for the code that tafla-gen generates, and may change with the
 * generator, as the other functions of the scratch may.
 *
 * @returns The scratch's bytes, at least `room` long, which a take of a
 * scratch whose bytes are taken already has of its own, or `undefined` if
 * the table may take more than {@link MAX_TABLE_SCRATCH_BYTES}, or `room`
 * isn't a number of bytes, and is to be written into new bytes instead.
 */
export const takeTableScratch: (
    scratch: TableScratch,
    room: number
) => Uint8Array | undefined = take;

/**
 * New bytes for a scratch of `room` bytes, twice the length of those that
 * the scratch keeps, or of {@link INITIAL_BYTES}, until they're long enough,
 * or `undefined` if `room` is more than {@link MAX_TABLE_SCRATCH_BYTES}.
 * Kept bytes whose buffer a caller transferred have no length, and count as
 * none.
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
 * Gives `bytes`, which `takeTableScratch()` took of `scratch` with `room`
 * bytes, back to it, which keeps them for its next table, and returns
 * `table`, the view of the table that was written into them, as
 * `TableWriter.finish()` or `TableWriter.tableBytes()` returns it. The table
 * is valid until the next table is written into the scratch.
 *
 * Bytes that are taken and not given back, as when a getter of the fields,
 * or the writer, throws before this is called, are left to the collector,
 * and the scratch's next take allocates others.
 *
 * @throws {BuildError} Of kind `'not-as-sized'`, if the table is longer
 * than its room, which the generated code adds up so that it never is,
 * unless its fields changed while it was written. The bytes are given back
 * first.
 */
export const lendTableScratch: (
    scratch: TableScratch,
    bytes: Uint8Array,
    room: number,
    table: Uint8Array
) => Uint8Array = lend;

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
