import { describe, expect, it } from 'hypotes';
import * as nestedJavaScript from './generated/nested/javascript/nested.js';
import * as nestedTypeScript from './generated/nested/typescript/nested.ts';
import * as tablesJavaScript from './generated/tables/javascript/tables.js';
import * as tablesTypeScript from './generated/tables/typescript/tables.ts';
import * as valuesJavaScript from './generated/values/javascript/values.js';
import * as valuesTypeScript from './generated/values/typescript/values.ts';
import * as viewsJavaScript from './generated/views/javascript/views.js';
import * as viewsTypeScript from './generated/views/typescript/views.ts';

// The code generated from schemas whose names, or the names of whose arrays'
// views, are those of built-ins that the code refers to, such as
// `Uint8Array`. A module declares such a class or enum by another name, so
// that the built-in keeps its own, and exports it as the schema names it.
// The type checker checks the code, and that the names it exports are types
// too, in both languages.

/** Enough items that they're written through a built-in `DataView` */
const COUNT = 100;

const itemsOf = <Item>(item: Item): Item[] => new Array<Item>(COUNT).fill(item);

describe.each([
    {
        target: 'TypeScript',
        nested: nestedTypeScript,
        tables: tablesTypeScript,
        values: valuesTypeScript,
        views: viewsTypeScript
    },
    {
        target: 'JavaScript',
        nested: nestedJavaScript,
        tables: tablesJavaScript,
        values: valuesJavaScript,
        views: viewsJavaScript
    }
])('$target', ({ nested, tables, values, views }) => {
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

    it('should read and write a struct named DataView and an enum named Float16Array', () => {
        const kept = values.Float16Array.All;
        const view = { x: 1.5, kept };
        const fields = {
            view,
            views: itemsOf(view),
            spans: itemsOf({ start: view, end: view }),
            readings: Float16Array.of(0.5),
            kept,
            each: Uint16Array.of(kept, values.Float16Array.None)
        };
        const message = new values.Samples(values.Samples.serialize(fields));

        expect(message.view()).toBeInstanceOf(values.DataView);
        expect(message.fields()).toStrictEqual(fields);
    });

    it('should read and write a message named DataView and a table named Float16Array', () => {
        const item = { x: 1.5, count: 2 };
        const fields = {
            name: 'message',
            item,
            items: itemsOf(item),
            points: itemsOf({ x: 1.5 }),
            readings: Float16Array.of(1.5)
        };
        const bytes = tables.DataView.serialize(fields);
        const message = new tables.DataView(bytes);

        expect(tables.DataView.versionOf(bytes)).toBe(tables.DataView.FORMAT_VERSION);
        expect(message.item()).toBeInstanceOf(tables.Float16Array);
        expect(message.fields()).toStrictEqual(fields);
        expect(tables.DataView.serializeInto(fields, new Uint8Array(4096))).toStrictEqual(bytes);
    });

    it('should read and write a table named DataView of varying size', () => {
        const page = { name: 'page', readings: Float16Array.of(0.5) };
        const fields = { first: page, rest: [page, page], points: itemsOf({ x: 1.5 }) };
        const bytes = nested.Pages.serialize(fields);
        const message = new nested.Pages(bytes);

        expect(message.first()).toBeInstanceOf(nested.DataView);
        expect(message.first().fields()).toStrictEqual(page);
        expect(message.rest().get(1)).toBeInstanceOf(nested.DataView);
        expect(message.rest().get(1).fields()).toStrictEqual(page);
        expect(nested.Pages.serializeInto(fields, new Uint8Array(4096))).toStrictEqual(bytes);
    });

    it('should read and write a message named Float16Array that is written whole', () => {
        const fields = { id: 1, name: 'message' };
        const bytes = nested.Float16Array.serialize(fields);
        const message = new nested.Float16Array(bytes);

        expect(message.fields()).toStrictEqual(fields);
        expect(nested.Float16Array.serializeInto(fields, new Uint8Array(64))).toStrictEqual(bytes);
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
    structs: viewsJavaScript.Uint8Array,
    view: valuesTypeScript.DataView,
    table: nestedJavaScript.DataView
): number[] {
    return [points.length(), structs.length(), view.x(), table.readings().length];
}
