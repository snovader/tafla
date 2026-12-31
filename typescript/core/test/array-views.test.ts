import { expect, it } from 'hypotes';
import { getArrayLength, DecodeError, TableBuilder, TableReader, Uint16View } from 'tafla';

const builder = new TableBuilder(1);
builder.setUint16Array([3, 5]);
const reader = builder.finalize();
const position = reader.rootOffset(0);
const view = new Uint16View(reader, position);

it.each([-1, 2, 0.5, Number.NaN, Infinity])('should reject index %s of an array of 2', index => {
    expect(() => view.get(index)).toThrow(RangeError);
});

it.each([-1, 0, 0.5, Number.NaN, Infinity, 2 ** 53])(
    'should reject an element size of %s',
    size => {
        expect(() => getArrayLength(reader, position, size)).toThrow(RangeError);
    }
);

it('should reject a truncated count or a count larger than the array', () => {
    const bytes = new Uint8Array([0xff, 0xff, 0xff, 0xff]);
    const short = new TableReader(bytes);
    expect(() => new Uint16View(short, 1)).toThrow(DecodeError);
    expect(() => new Uint16View(short, 0)).toThrow(DecodeError);
});

it('should read the live bytes and fail once the buffer is detached', () => {
    const bytes = new Uint8Array(reader.bytes());
    const values = new Uint16View(new TableReader(bytes), position);
    new DataView(bytes.buffer).setUint16(position + reader.offsetSize(), 7, true);
    expect(values.get(0)).toBe(7);

    bytes.buffer.transfer();
    expect(() => values.get(0)).toThrow(DecodeError);
});

it('should reject an element that no longer fits after a resize', () => {
    const bytes = reader.bytes();
    const buffer = new ArrayBuffer(bytes.length, { maxByteLength: bytes.length });
    const input = new Uint8Array(buffer);
    input.set(bytes);
    const values = new Uint16View(new TableReader(input), position);
    expect(values.get(1)).toBe(5);

    buffer.resize(bytes.length - 1);
    expect(() => values.get(1)).toThrow(DecodeError);
});
