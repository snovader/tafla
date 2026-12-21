import { IS_LITTLE_ENDIAN } from './constants.ts';
import { BuildError } from './errors.ts';
import { assertCount } from './layout.ts';
import { setSlot } from './scalars.ts';
import type { ElementSize, OffsetSize } from './types.ts';

// A separate prefix and an unpooled allocation cost more than clearing
// small tables. On Node 26 and 27 the crossover for three columns fell
// between 36 and 96 KiB. Bound the extra allocation and copy too.
const MIN_ARRAY_BYTES = 128 * 1024;
const MAX_PREFIX_BYTES = 4 * 1024;

/** A numeric array setter from elements.ts. */
export type WriteElements<T extends number | bigint> = (
    bytes: Uint8Array,
    position: number,
    values: ArrayLike<T>,
    count: number
) => void;

type Allocate = (length: number) => Uint8Array;

interface NodeGlobals {
    Buffer?: {
        prototype?: { utf8Write?: unknown };
        allocUnsafeSlow?: Allocate;
    };
    process?: {
        versions?: { node?: string };
        execArgv?: string[];
        env?: { NODE_OPTIONS?: string };
    };
}

let allocate: Allocate | null | undefined;

// Do this once, on the first large write. A browser shim can have a Buffer
// too. Forced zero fill removed the saving on Node 26 and 27.
function findAllocator(): Allocate | null {
    const { Buffer: buffer, process: node } = globalThis as NodeGlobals;
    if (
        !IS_LITTLE_ENDIAN ||
        !node?.versions?.node ||
        typeof buffer?.prototype?.utf8Write !== 'function' ||
        typeof buffer.allocUnsafeSlow !== 'function' ||
        node.execArgv?.includes('--zero-fill-buffers') ||
        node.env?.NODE_OPTIONS?.includes('--zero-fill-buffers')
    ) {
        return null;
    }

    return buffer.allocUnsafeSlow;
}

/** An unpooled allocation owned by a single table, on Node only. */
export function allocateArrays(
    start: number | undefined,
    length: number
): ArrayOutput | undefined {
    if (length < MIN_ARRAY_BYTES || start == null || start > MAX_PREFIX_BYTES) {
        return undefined;
    }

    if (allocate === undefined) {
        allocate = findAllocator();
    }
    if (allocate == null) {
        return undefined;
    }

    // Never return a view into a pool or a larger backing allocation.
    const buffer = allocate(length);
    if (
        buffer.buffer.byteLength !== length ||
        buffer.byteOffset !== 0 ||
        buffer.length !== length
    ) {
        return undefined;
    }

    return new ArrayOutput(
        new Uint8Array(start),
        new Uint8Array(buffer.buffer)
    );
}

/**
 * A view can have its own `length`, and a getter on an array-like can
 * shorten it before TypedArray.set(). Only the intrinsic length promises
 * a complete copy. DataView has no such length.
 */
function copiesAll(values: ArrayLike<number | bigint>, count: number): boolean {
    if (!ArrayBuffer.isView(values)) {
        return false;
    }
    const prototype = Object.getPrototypeOf(Uint8Array.prototype) as object;
    try {
        return Reflect.get(prototype, 'length', values) === count;
    } catch {
        return false;
    }
}

/**
 * The prefix is zeroed and can be written in any order. The arrays follow
 * it without gaps. Only finish() can return the allocation to a caller.
 */
export class ArrayOutput {
    declare readonly prefix: Uint8Array;
    declare readonly length: number;
    declare private readonly _bytes: Uint8Array;
    declare private _position: number;

    constructor(prefix: Uint8Array, bytes: Uint8Array) {
        this.prefix = prefix;
        this.length = bytes.length;
        this._bytes = bytes;
        this._position = prefix.length;
    }

    write<T extends number | bigint>(
        position: number,
        elements: number,
        width: OffsetSize,
        elementSize: ElementSize,
        values: ArrayLike<T>,
        count: number,
        write: WriteElements<T>
    ): void {
        assertCount(count);
        if (position !== this._position) {
            throw new RangeError(
                'The arrays must follow the prefix without gaps'
            );
        }

        // Fill padding and any elements that the copy could leave out. An
        // aligned destination on a little-endian host uses TypedArray.set().
        const bytes = this._bytes;
        const end = elements + count * elementSize;
        const full = elements % elementSize === 0 && copiesAll(values, count);
        bytes.fill(0, position, full ? elements : end);
        write(bytes, elements, values, count);
        setSlot(bytes, elements - width, width, count);
        this._position = end;
    }

    finish(written: number): Uint8Array {
        const length = this.length;
        if (written !== length || this._position !== length) {
            throw new BuildError({ kind: 'not-as-sized', written, length });
        }

        this._bytes.set(this.prefix);
        return this._bytes;
    }
}
