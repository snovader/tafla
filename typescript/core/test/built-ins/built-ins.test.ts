import { describe, expect, it } from 'hypotes';
import * as viewsJavaScript from './generated/views/javascript/views.js';
import * as viewsTypeScript from './generated/views/typescript/views.ts';

// The code generated from views.tafla, whose enum and whose arrays' views
// take the names of built-ins that the code refers to, such as `Uint8Array`.
// Such a module refers to the built-in through `globalThis`, so that its own
// class or enum of that name doesn't hide it. The type checker checks the
// code, and that the names it exports are types too, in both languages.

/** Enough items that they're written through a built-in `DataView` */
const COUNT = 100;

const itemsOf = <Item>(item: Item): Item[] => new Array<Item>(COUNT).fill(item);

describe.each([
    { target: 'TypeScript', views: viewsTypeScript },
    { target: 'JavaScript', views: viewsJavaScript }
])('$target', ({ views }) => {
    const structs: viewsTypeScript.StructsFields & viewsJavaScript.StructsFields = {
        uint8: itemsOf({ x: 255, mode: views.DataView.On }),
        uint16: itemsOf({ x: 65_535 }),
        uint32: itemsOf({ x: 4_294_967_295 }),
        int64: itemsOf({ x: -1n }),
        uint64: itemsOf({ x: 1n }),
        float16: itemsOf({ x: 0.5 }),
        float32: itemsOf({ x: 1.5 }),
        float64: itemsOf({ x: 0.1 }),
        mode: views.DataView.On
    };

    it('should read arrays of structs as the views that it exports', () => {
        const message = new views.Structs(views.Structs.serialize(structs));

        expect(message.uint8()).toBeInstanceOf(views.Uint8Array);
        expect(message.uint16()).toBeInstanceOf(views.Uint16Array);
        expect(message.uint32()).toBeInstanceOf(views.Uint32Array);
        expect(message.int64()).toBeInstanceOf(views.BigInt64Array);
        expect(message.uint64()).toBeInstanceOf(views.BigUint64Array);
        expect(message.float16()).toBeInstanceOf(views.Float16Array);
        expect(message.float32()).toBeInstanceOf(views.Float32Array);
        expect(message.float64()).toBeInstanceOf(views.Float64Array);
        expect(message.fields()).toStrictEqual(structs);
    });

    it('should write structs into a built-in Uint8Array', () => {
        const { Uint8 } = views;
        const [point] = structs.uint8;

        expect(Uint8.serialize(point)).toStrictEqual(Uint8Array.of(255, 1));
        expect(Uint8.serializeArray([point, point])).toStrictEqual(Uint8Array.of(255, 1, 255, 1));
    });

    it('should read arrays of scalars as built-in typed arrays', () => {
        const fields = {
            uint8: Uint8Array.of(255),
            uint16: Uint16Array.of(65_535),
            uint32: Uint32Array.of(4_294_967_295),
            int64: BigInt64Array.of(-1n),
            uint64: BigUint64Array.of(1n),
            float16: Float16Array.of(0.5),
            float32: Float32Array.of(1.5),
            float64: Float64Array.of(0.1),
            modes: Uint8Array.of(views.DataView.Off, views.DataView.On)
        };
        const message = new views.Scalars(views.Scalars.serialize(fields));

        expect(message.fields()).toStrictEqual(fields);
    });

    it('should read and write a versioned message with a string and a table of fixed size', () => {
        const fields = { id: 1, name: 'record', pair: { x: 1.5, count: 2 } };
        const bytes = views.Record.serialize(fields);
        const message = new views.Record(bytes);

        expect(views.Record.versionOf(bytes)).toBe(views.Record.FORMAT_VERSION);
        expect(message.fields()).toStrictEqual(fields);
        expect(views.Record.serializeInto(fields, new Uint8Array(64))).toStrictEqual(bytes);
    });
});

// The types that each module exports, which only the type checker checks: an
// enum's is a number, beside the object of its values, and a class's is its
// instance
export const MODES: [viewsTypeScript.DataView, viewsJavaScript.DataView] = [
    viewsTypeScript.DataView.On,
    viewsJavaScript.DataView.On
];

export function lengthsOf(
    points: viewsTypeScript.Uint8Array,
    structs: viewsJavaScript.Uint8Array
): number[] {
    return [points.length(), structs.length()];
}
