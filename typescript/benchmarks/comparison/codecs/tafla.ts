import {
    getFloat32Array,
    getString,
    getStructArray,
    getUint32Array,
    getVectorOffsets,
    readFloat32,
    readUint32,
    SIZEOF_32,
    StructWriter,
    TableBuilder,
    TableLayout,
    TableReader,
    type TableItem
} from 'tafla';
import type {
    DocumentInput,
    DocumentOutput,
    ItemInput,
    ListInput
} from '../workloads.ts';
import type { Codec } from './codec.ts';

const DOCUMENT_VERSION = 1;
const DOCUMENT_LAYOUT = TableLayout.create({
    sized: true,
    version: DOCUMENT_VERSION
});

const SAMPLE_SIZE = 3 * SIZEOF_32;
const sampleWriter = new StructWriter(new Uint8Array(SAMPLE_SIZE));

/** An item as a struct: its three float32s, aligned to 4 in an array */
const ITEM_SIZE = 3 * SIZEOF_32;
const ITEM_ALIGNMENT = SIZEOF_32;

export const tafla: Codec = {
    name: 'tafla',
    record: {
        serialize(input) {
            const builder = new TableBuilder(4);
            builder.setFloat64(input.x);
            builder.setFloat64(input.y);
            builder.setInt64(input.id);
            builder.setString(input.name);

            return builder.bytes();
        },
        deserialize(bytes) {
            const reader = new TableReader(bytes);

            return {
                x: reader.getFloat64(reader.rootOffset(0)),
                y: reader.getFloat64(reader.rootOffset(1)),
                id: reader.getInt64(reader.rootOffset(2)),
                name: getString(reader, reader.rootOffset(3))
            };
        }
    },
    document: {
        serialize(input) {
            const document = new TableBuilder(4, DOCUMENT_LAYOUT);
            document.setFloat64(input.x);
            document.setFloat64(input.y);
            document.setString(input.name);
            document.setTableInPlace(4, columns => {
                columns.setInt64(input.base);
                columns.setUint32Array(input.keys);
                columns.setFloat32Array(input.a);
                columns.setFloat32Array(input.b);
            });

            return document.bytes();
        },
        deserialize(bytes): DocumentOutput {
            const reader = openDocument(bytes);
            const columns = reader.rootOffset(3);

            return {
                x: reader.getFloat64(reader.rootOffset(0)),
                y: reader.getFloat64(reader.rootOffset(1)),
                name: getString(reader, reader.rootOffset(2)),
                base: reader.getInt64(reader.fieldOffset(columns, 0)),
                keys: getUint32Array(reader, reader.fieldOffset(columns, 1)),
                a: getFloat32Array(reader, reader.fieldOffset(columns, 2)),
                b: getFloat32Array(reader, reader.fieldOffset(columns, 3))
            };
        },
        sumA(bytes) {
            const reader = openDocument(bytes);
            const a = getFloat32Array(
                reader,
                reader.fieldOffset(reader.rootOffset(3), 2)
            );

            let sum = 0;
            for (let i = 0; i < a.length; i++) {
                sum += a[i];
            }

            return sum;
        }
    },
    list: {
        serialize({ items }) {
            const builder = new TableBuilder(1);
            builder.setVectorInPlace(items.length, 2, (item, index) => {
                setItem(item, items[index]);
            });

            return builder.bytes();
        },
        deserialize(bytes) {
            const reader = new TableReader(bytes);
            const offsets = getVectorOffsets(reader, reader.rootOffset(0));

            const items = new Array<ItemInput>(offsets.length);
            for (let i = 0; i < offsets.length; i++) {
                const item = offsets[i];
                const pair = reader.fieldOffset(item, 1);

                items[i] = {
                    value: reader.getFloat32(reader.fieldOffset(item, 0)),
                    first: reader.getFloat32(reader.fieldOffset(pair, 0)),
                    second: reader.getFloat32(reader.fieldOffset(pair, 1))
                };
            }

            return { items };
        }
    },
    structs: {
        serialize({ items }) {
            // tafla-gen's code writes the structs straight into the table,
            // with reserveStructArray(). TableBuilder takes their
            // bytes, so StructWriter writes them first.
            const structs = new Uint8Array(items.length * ITEM_SIZE);
            const writer = new StructWriter(structs);
            for (const { value, first, second } of items) {
                writer.setFloat32(value);
                writer.setFloat32(first);
                writer.setFloat32(second);
            }

            const builder = new TableBuilder(1);
            builder.setStructArray(structs, ITEM_SIZE, ITEM_ALIGNMENT);

            return builder.bytes();
        },
        deserialize(bytes) {
            const reader = new TableReader(bytes);
            const structs = getStructArray(
                reader,
                reader.rootOffset(0),
                ITEM_SIZE
            );

            const items = new Array<ItemInput>(structs.length / ITEM_SIZE);
            for (let i = 0; i < items.length; i++) {
                const offset = i * ITEM_SIZE;

                items[i] = {
                    value: readFloat32(structs, offset),
                    first: readFloat32(structs, offset + SIZEOF_32),
                    second: readFloat32(structs, offset + 2 * SIZEOF_32)
                };
            }

            return { items };
        }
    },
    sample: {
        serialize({ key, a, b }) {
            // As the generated code does, since the writer is shared
            sampleWriter.reset();
            sampleWriter.setUint32(key);
            sampleWriter.setFloat32(a);
            sampleWriter.setFloat32(b);

            return sampleWriter.bytes();
        },
        deserialize(bytes) {
            return {
                key: readUint32(bytes, 0),
                a: readFloat32(bytes, SIZEOF_32),
                b: readFloat32(bytes, 2 * SIZEOF_32)
            };
        }
    }
};

/**
 * tafla's writes of the document and of the vector of nested tables with a
 * builder for each nested table, which `setTable()` and `setVector()` nest in
 * its parent, rather than in place, as `tafla` writes them. Each call creates
 * the root, every nested builder and the array of the vector's items, and
 * writes the same bytes as `tafla`'s `serialize()`.
 */
export const separateBuilders = {
    document(input: DocumentInput): Uint8Array {
        const document = new TableBuilder(4, DOCUMENT_LAYOUT);
        document.setFloat64(input.x);
        document.setFloat64(input.y);
        document.setString(input.name);

        const columns = new TableBuilder(4);
        columns.setInt64(input.base);
        columns.setUint32Array(input.keys);
        columns.setFloat32Array(input.a);
        columns.setFloat32Array(input.b);
        document.setTable(columns);

        return document.bytes();
    },
    list({ items }: ListInput): Uint8Array {
        const builders = new Array<TableBuilder>(items.length);
        for (let i = 0; i < items.length; i++) {
            const { value, first, second } = items[i];

            const pair = new TableBuilder(2);
            pair.setFloat32(first);
            pair.setFloat32(second);

            const item = new TableBuilder(2);
            item.setFloat32(value);
            item.setTable(pair);
            builders[i] = item;
        }

        const builder = new TableBuilder(1);
        builder.setVector(builders);

        return builder.bytes();
    }
};

/** @throws {Error} If the document is in another version */
function openDocument(bytes: Uint8Array): TableReader {
    const reader = new TableReader(bytes, DOCUMENT_LAYOUT);
    if (reader.version() !== DOCUMENT_VERSION) {
        throw new Error(`Unsupported document version ${reader.version()}`);
    }

    return reader;
}

function setItem(item: TableItem, { value, first, second }: ItemInput): void {
    item.setFloat32(value);
    item.setTableInPlace(2, pair => {
        pair.setFloat32(first);
        pair.setFloat32(second);
    });
}
