import type { TypedArray } from './types.ts';

/** `Buffer`, where there is one, as Node's and its shims in bundles have it */
interface BufferGlobal {
    Buffer?: { allocUnsafeSlow?: (length: number) => Uint8Array };
}

type NumericArray = ArrayLike<number> | ArrayLike<bigint>;

type ArrayConstructor = new (
    buffer: ArrayBufferLike,
    byteOffset: number,
    length: number
) => TypedArray;

/**
 * The numeric arrays that a large table ends with, and new bytes for that
 * table which aren't zeroed before the arrays are copied over them.
 *
 * Such bytes hold whatever the process kept there before, so every one of
 * them must be written before a caller sees them. `TableWriter` copies an
 * array with a typed array's `set()`, which leaves elements unwritten if the
 * array holds fewer than its `length` said. So the writer is given views
 * that only the code that writes the table holds, whose length nothing else
 * can redefine: a view whose buffer is detached or shrunk is refused by
 * `set()`, or has no elements, which the writer's `bytes()` reports. All that
 * comes before the arrays is zeroed, whatever writes it.
 */
class ArrayTail {
    /** The bytes of the arrays' elements */
    private _byteLength = 0;
    /** Whether every array could be viewed */
    private _viewed = true;

    /**
     * Returns a view of an array's elements for the writer to copy, if it's
     * an `ArrayType`, and otherwise the array, which the writer converts.
     * An array that's left out stays so.
     */
    view<T extends NumericArray | null | undefined>(
        values: T,
        ArrayType: ArrayConstructor & { readonly BYTES_PER_ELEMENT: number }
    ): T {
        if (values == null) {
            return values;
        }
        if (!(values instanceof ArrayType)) {
            this._viewed = false;
            return values;
        }

        const { buffer, byteOffset, byteLength } = values;
        this._byteLength += byteLength;
        const length = byteLength / ArrayType.BYTES_PER_ELEMENT;

        return new ArrayType(buffer, byteOffset, length) as typeof values;
    }

    /**
     * Returns new bytes for a table of `length` bytes that ends with the
     * arrays, zeroed up to them, or `undefined` for `TableSizer.writer()` to
     * make zeroed ones: when an array couldn't be viewed, or there's no
     * `Buffer` to allocate bytes of exactly that length.
     */
    bytes(length: number): Uint8Array | undefined {
        if (!this._viewed) {
            return undefined;
        }

        // Unpooled, so that the table's buffer holds nothing else
        const { Buffer } = globalThis as BufferGlobal;
        const buffer = Buffer?.allocUnsafeSlow?.(length).buffer;
        if (buffer?.byteLength !== length) {
            return undefined;
        }

        // The counts and padding between the arrays, which the writer
        // writes, are all that's left
        const bytes = new Uint8Array(buffer);
        bytes.fill(0, 0, length - this._byteLength);

        return bytes;
    }
}

/**
 * The arrays that a large message ends with, for the code that tafla-gen
 * generates, whose `serialize()` writes such a message with them. It may
 * change with the generator.
 */
export function arrayTail(): ArrayTail {
    return new ArrayTail();
}
