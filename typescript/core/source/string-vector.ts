import {
    decode,
    decodeShortAscii,
    decodeShortUtf8,
    decodeString
} from './encoding.ts';
import { itemOffset, type TableReader } from './table-reader.ts';

/**
 * A vector of strings in a table, which reads each string when it's asked
 * for, from its end and the end of the string before it.
 * `getStringVector()` returns one, and so does the getter of a
 * `[string]` field in the code that tafla-gen generates.
 */
export class StringVector {
    declare private readonly _reader: TableReader;
    declare private readonly _position: number;
    declare private readonly _length: number;

    /**
     * Views the vector of strings at `position`, as `rootOffset()` or
     * `fieldOffset()` finds it.
     *
     * @throws {DecodeError} If the vector's count or the ends of its strings
     * lie outside the bytes.
     */
    constructor(reader: TableReader, position: number) {
        this._reader = reader;
        this._position = position;
        this._length = reader.getVectorLength(position);
    }

    /** The number of strings */
    length(): number {
        return this._length;
    }

    /**
     * Reads string `index`, without reading the others.
     *
     * @throws {RangeError} If the vector has no string `index`.
     * @throws {DecodeError} If the string lies outside the bytes, or isn't
     * valid UTF-8.
     */
    get(index: number): string {
        // The count that the constructor checked, rather than reading and
        // checking it for each string
        return getStringVectorItem(
            this._reader,
            this._position,
            this._length,
            index
        );
    }

    /**
     * Reads every string, from the first to the last.
     *
     * @throws {DecodeError} If a string lies outside the bytes, or isn't
     * valid UTF-8: the error that `get()` throws for the first such string.
     */
    toArray(): string[] {
        return getStrings(this._reader, this._position);
    }
}

/**
 * The fewest bytes of strings after a chunk's first that `getStrings()`
 * decodes as one run: decoding takes about 85 ns a call, where a short string
 * of ASCII takes 20–45 ns to read on its own
 */
const MIN_STRING_RUN = 32;

/**
 * The most bytes of a run of strings that `getStrings()` decodes at
 * once, which bounds what a string sliced from it keeps alive. In Node 26, a
 * string kept from 10,000 strings of 256 characters of ASCII kept 23 KiB
 * alive so, against 2.5 MB unbounded, and took 1.13 times as long to read
 * as with runs of 64 KiB, which kept 67 KiB; strings of 8 and 16 characters
 * took as long with either.
 */
const MAX_STRING_RUN = 16_384;

/** A UTF-16 code unit outside ASCII */
const NON_ASCII = /[\u0080-\uffff]/g;

/**
 * The index of the first code unit outside ASCII in `string` from `from`,
 * or its length when there's none
 */
function nonAsciiFrom(string: string, from: number): number {
    NON_ASCII.lastIndex = from;
    const match = NON_ASCII.exec(string);

    return match === null ? string.length : match.index;
}

/**
 * Views the vector of strings at `position`, as a {@link StringVector},
 * which reads each string when it's asked for. Only the count and the
 * ends of the strings are checked here: a string that doesn't read fails
 * when it's read, and the view holds the reader's bytes while it's held.
 * `getStrings()` reads every string at once instead.
 *
 * @throws {DecodeError} If the count or the ends after it don't lie
 * within the bytes.
 */
export function getStringVector(
    reader: TableReader,
    position: number
): StringVector {
    return new StringVector(reader, position);
}

/**
 * Reads every string of the vector of strings at `position`, in order,
 * at once, into a new array. `getStringVector()` views the vector
 * instead, and reads each string when it's asked for.
 *
 * A vector of strings is laid out as a vector of tables is: its count,
 * the end of each string from the vector's position, and then the
 * strings' UTF-8, one after another, so the ends are read and checked
 * as `getVectorItemBytes()` reads a vector's.
 *
 * The strings lie one after another, so they're read in chunks, as
 * `readChunk()` describes: a string of ASCII and the strings after it,
 * up to {@link MAX_STRING_RUN} bytes, are decoded as one run, which is
 * sliced at their ends. Each string reads as reading it on its own with
 * `getStringVectorItem()` would. The first string that wouldn't read
 * throws the error that reading it on its own throws, whatever the
 * strings after it hold.
 * A string of more than 12 characters sliced from a run keeps the run
 * alive while it's held, as V8 slices strings, which is why a run is
 * bounded.
 *
 * In Node 26, it read lists of 10 to 10,000 strings of ASCII in
 * 0.23–0.84 times the time that `StringVector.get()` took to read them a
 * string at a time, lists with a string outside ASCII in every tenth in
 * 0.75–0.76 times from 100 strings and 1.10 for 10, and lists outside
 * ASCII in 0.94–1.00 times: `yarn bench:lists`, which
 * `benchmarks/README.md` describes.
 *
 * @throws {DecodeError} If the count, the ends or the strings don't lie
 * within the bytes, a string ends before it starts, or one isn't valid
 * UTF-8.
 */
export function getStrings(reader: TableReader, position: number): string[] {
    // Checking the ends bounds the count before allocating for it
    const count = reader.getVectorLength(position);
    const strings = new Array<string>(count);

    let index = 0;
    while (index < count) {
        index = readChunk(reader, position, count, index, strings);
    }

    return strings;
}

/**
 * Reads a chunk of the vector of strings at `position`, from string
 * `first`, which is less than `count`, into `strings`, and returns the
 * index of the string after it.
 *
 * Strings are read on their own until two in a row are ASCII. The
 * strings after those are decoded in runs of at most
 * {@link MAX_STRING_RUN} bytes, when a run is more than
 * {@link MIN_STRING_RUN} bytes. A run of ASCII is sliced at every end,
 * and the next run follows it at once, and any other run is sliced by
 * `sliceMixed()`, which ends the chunk. A short run or one that fails
 * to decode is read a string at a time, in order, so the first invalid
 * string throws where reading it on its own would.
 */
function readChunk(
    reader: TableReader,
    position: number,
    count: number,
    first: number,
    strings: string[]
): number {
    const size = reader.offsetSize();

    // Two strings of ASCII in a row, whose characters are a byte each,
    // make the strings after them likely ASCII too. Reading the strings
    // before them here, rather than in a chunk each, read lists outside
    // ASCII in 0.94–1.00 times the time that reading each string took,
    // rather than 1.01–1.05, in Node 26.
    let index = first;
    let end =
        first === 0
            ? (count + 1) * size
            : reader.readSize(position + first * size);
    let ascii = 0;
    while (ascii < 2) {
        const next = reader.readSize(position + (index + 1) * size);
        const string = itemString(
            reader,
            itemOffset(reader, position, end, next),
            next - end
        );
        strings[index] = string;
        index++;
        if (index === count) {
            return count;
        }

        // Fewer characters than bytes, when any character isn't ASCII
        ascii = string.length === next - end ? ascii + 1 : 0;
        end = next;
    }

    for (;;) {
        // The strings that the run holds, from `index` up to `last`
        const runStart = end;
        let last = index;
        while (last < count) {
            const next = reader.readSize(position + (last + 1) * size);
            if (!(end <= next && next - runStart <= MAX_STRING_RUN)) {
                break;
            }

            end = next;
            last++;
        }

        const length = end - runStart;
        const run =
            length > MIN_STRING_RUN && position + end <= reader.bytes().length
                ? decodeRun(reader, position + runStart, length)
                : undefined;
        if (run === undefined) {
            return readIndividually(
                reader,
                position,
                index,
                last,
                runStart,
                strings
            );
        }

        // As many characters as bytes, when every character is ASCII
        if (run.length !== length) {
            return sliceMixed(
                reader,
                position,
                index,
                last,
                runStart,
                run,
                length - run.length,
                strings
            );
        }

        sliceAscii(reader, position, index, last, runStart, run, strings);
        if (last === count) {
            return last;
        }
        index = last;
    }
}

/**
 * Reads strings `first` to `last - 1` of the vector of strings at
 * `position`, which start at `start`, into `strings`, each on its own
 * and in order, and returns `last`.
 *
 * It reads every string whose end `readChunk()` scanned, even when
 * their run is short. Empty strings take no bytes of a run, so a scan
 * that started again two strings later would read a number of ends
 * quadratic in the count.
 *
 * @throws {DecodeError} If a string doesn't lie within the bytes or
 * isn't valid UTF-8, for the first such string.
 */
function readIndividually(
    reader: TableReader,
    position: number,
    first: number,
    last: number,
    start: number,
    strings: string[]
): number {
    let from = start;
    for (let i = first; i < last; i++) {
        const end = reader.readSize(position + (i + 1) * reader.offsetSize());
        // The previous end is already in bounds. An equal end
        // gives an empty string without another range or UTF-8 check.
        strings[i] =
            end === from
                ? ''
                : itemString(
                      reader,
                      itemOffset(reader, position, from, end),
                      end - from
                  );
        from = end;
    }

    return last;
}

/**
 * Reads strings `first` to `last - 1` of the vector of strings at
 * `position`, which start at `start` and are decoded as `run`, a run of
 * ASCII, into `strings`, by slicing it at their ends
 */
function sliceAscii(
    reader: TableReader,
    position: number,
    first: number,
    last: number,
    start: number,
    run: string,
    strings: string[]
): void {
    let from = start;
    for (let i = first; i < last; i++) {
        const end = reader.readSize(position + (i + 1) * reader.offsetSize());
        strings[i] = run.slice(from - start, end - start);
        from = end;
    }
}

/**
 * Reads strings `first` to `last - 1` of the vector of strings at
 * `position`, which start at `start` and are decoded as `run`, a run
 * with characters outside ASCII, into `strings`, and returns `last`.
 * `totalExtraBytes` is the run's bytes less its characters.
 *
 * A string whose characters in the run are all ASCII is sliced from it,
 * since its bytes are then those characters, a byte each. Any other
 * string is read on its own, which checks it as UTF-8 and gives the
 * length of its characters in the run, so that the strings after it are
 * found there too. After two strings outside ASCII in a row, the run
 * isn't searched for the next character outside ASCII until a string
 * of ASCII is read, which spares a list outside ASCII the search.
 *
 * A character outside ASCII takes more bytes of UTF-8 than UTF-16 code
 * units, so once the strings read on their own account for all of
 * `totalExtraBytes`, the rest of the run is ASCII, and is sliced
 * without a search.
 *
 * In Node 26, without the second, 1,000 strings of 16 characters of
 * ASCII after four with two outside ASCII took 1.80 times as long.
 * Without the first, 10,000 strings of 16 characters in which 20 outside
 * ASCII follow every two of ASCII took 1.22 times as long, and a list
 * that alternates two of ASCII with two outside it 0.90–0.91 times,
 * since the string of ASCII after two outside it is read on its own
 * rather than sliced.
 */
function sliceMixed(
    reader: TableReader,
    position: number,
    first: number,
    last: number,
    start: number,
    run: string,
    totalExtraBytes: number,
    strings: string[]
): number {
    let extraBytes = 0;
    let nonAscii = nonAsciiFrom(run, 0);
    let previousWide = false;

    let from = start;
    for (let i = first; i < last; i++) {
        const end = reader.readSize(position + (i + 1) * reader.offsetSize());
        const length = end - from;
        const at = from - start - extraBytes;

        if (at + length <= nonAscii) {
            strings[i] = run.slice(at, at + length);
            previousWide = false;
        } else {
            const string = itemString(reader, position + from, length);
            strings[i] = string;
            extraBytes += length - string.length;

            const isWide = string.length !== length;
            if (extraBytes === totalExtraBytes) {
                nonAscii = run.length;
            } else if (!previousWide || !isWide) {
                // Not after two strings outside ASCII in a row, when
                // the next string is read on its own in any case
                nonAscii = nonAsciiFrom(run, at + string.length);
            }
            previousWide = isWide;
        }

        from = end;
    }

    return last;
}

/**
 * Decodes the `length` bytes of UTF-8 at `start`, which lie within the
 * bytes, as one string, or returns `undefined` when they aren't valid
 * UTF-8
 */
function decodeRun(
    reader: TableReader,
    start: number,
    length: number
): string | undefined {
    const bytes = new Uint8Array(
        reader.view().buffer,
        reader.view().byteOffset + start,
        length
    );
    try {
        return decode(bytes);
    } catch {
        return undefined;
    }
}

/**
 * Reads string `index` of the vector of strings at `position`, from its
 * end and the end of the string before it, without reading any other
 * string. It takes the vector's `count`, which the caller has read with
 * `getVectorLength()`, as `getVectorItemOffset()` does, so that reading
 * many strings, as a `StringVector` does, reads and checks it once.
 *
 * @throws {RangeError} If `index` isn't an integer in [0, `count`).
 * @throws {DecodeError} If the string's ends or the string don't lie
 * within the bytes, it ends before it starts, or it isn't valid UTF-8.
 */
export function getStringVectorItem(
    reader: TableReader,
    position: number,
    count: number,
    index: number
): string {
    const start = reader.getVectorItemOffset(position, count, index);
    // The end that getVectorItemOffset() read, and checked against the
    // start and the bytes
    const end =
        position +
        reader.readSize(position + (index + 1) * reader.offsetSize());

    return itemString(reader, start, end - start);
}

/**
 * Reads the `length` bytes of UTF-8 at `start`, which lie within the
 * bytes, as `getString()` reads a string's after its count: short ASCII
 * a byte at a time, and any other out of line
 */
function itemString(
    reader: TableReader,
    start: number,
    length: number
): string {
    const ascii = decodeShortAscii(reader.bytes(), start, length);
    if (ascii !== undefined) {
        return ascii;
    }

    return decodeItem(reader, start, length);
}

/** `itemString()` of a string that isn't short ASCII */
function decodeItem(
    reader: TableReader,
    start: number,
    length: number
): string {
    const short = decodeShortUtf8(reader.bytes(), start, length);
    if (short !== undefined) {
        return short;
    }

    const bytes = new Uint8Array(
        reader.view().buffer,
        reader.view().byteOffset + start,
        length
    );
    return decodeString(bytes, start);
}
