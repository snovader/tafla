/**
 * The tables of nested builders that the suite writes, each in two ways that
 * write the same bytes: with a `TableBuilder` for each nested table, nested
 * with `setTable()` or `setVector()`, and with each nested table recorded in
 * place, with `setTableInPlace()` or `setVectorInPlace()`. Every language's
 * suite of nested builders writes the same shapes with the same values.
 */
import { TableBuilder, type TableItem, type TableReader } from 'tafla';

export interface Shape {
    readonly name: string;
    /**
     * Whether it's the long shape, the vector of 100,000 tables of a uint32,
     * which the suite times only when asked to
     */
    readonly long: boolean;
    /**
     * Whether the builder rejects the table, as too long for its offsets:
     * then each way checks that it's rejected, and returns an empty array
     */
    readonly rejected?: boolean;
    /** The length in bytes of the table that each way writes, or 0 */
    readonly size: number;
    /** Writes the table with a builder for each nested table */
    readonly builders: () => Uint8Array;
    /** Writes the same table with each nested table recorded in place */
    readonly inPlace: () => Uint8Array;
    /** Throws unless a reader of the table reads the shape's values */
    readonly check: (reader: TableReader) => void;
}

/** The string of each table of a chain, of 100 bytes of ASCII */
const CHAIN_STRING = 'c'.repeat(100);
/** The string of each leaf of a tree */
const LEAF_STRING = 'd'.repeat(20);
/** The string of each item of the vector of tables of a string */
const ITEM_STRING = 'e'.repeat(300);

/**
 * The float64 array of the innermost table of padded nesting, which makes
 * every table around it need 8-byte alignment, so that each is padded
 */
const PADDED_COLUMN = new Float64Array(4).fill(1.5);
/** The bytes of each of the innermost table's uint8 arrays */
const PADDED_BYTES = new Uint8Array(200).fill(7);
/** The uint8 arrays of the innermost table, after its float64 array */
const PADDED_ARRAYS = 500;

/**
 * The shapes, each with the length of its table, which every language's
 * suite checks
 */
export const SHAPES: readonly Shape[] = [
    chainShape(10, 1228),
    chainShape(200, 22_508),
    chainShape(400, 44_908),
    treeShape('deep', 12, 2, 294_888),
    treeShape('wide', 4, 10, 542_216),
    uint32VectorShape(100_000, 1_200_008, true),
    stringVectorShape(5000, 1_600_008),
    paddedShape(1, 104_080),
    paddedShape(10, 104_224),
    paddedShape(100, 105_664),
    paddedShape(400, 110_464)
];

/**
 * A chain of `length` tables, each of the string and the table before it,
 * around a table of the string alone. The last of them is the root.
 */
function chainShape(length: number, size: number): Shape {
    return {
        name: `chain of ${thousands(length)} tables`,
        long: false,
        size,
        builders: () => chainOfBuilders(length),
        inPlace: () => chainInPlace(length),
        check: reader => {
            checkChain(reader, length);
        }
    };
}

function chainOfBuilders(length: number): Uint8Array {
    let table = new TableBuilder(1);
    table.setString(CHAIN_STRING);

    for (let i = 0; i < length; i++) {
        const outer = new TableBuilder(2);
        outer.setString(CHAIN_STRING);
        outer.setTable(table);
        table = outer;
    }

    return table.bytes();
}

function chainInPlace(length: number): Uint8Array {
    const root = new TableBuilder(2);
    fillLink(root, length);

    return root.bytes();
}

/** Sets a table of the chain that has `below` tables nested in it */
function fillLink(table: TableItem, below: number): void {
    table.setString(CHAIN_STRING);

    if (below > 0) {
        table.setTableInPlace(below === 1 ? 1 : 2, inner => {
            fillLink(inner, below - 1);
        });
    }
}

function checkChain(reader: TableReader, length: number): void {
    assertRead(
        reader.getString(reader.rootOffset(0)),
        CHAIN_STRING,
        'root string'
    );

    let table = reader.rootOffset(1);
    for (let i = 1; i < length; i++) {
        const string = reader.getString(reader.fieldOffset(table, 0));
        assertRead(string, CHAIN_STRING, `string of table ${i}`);

        table = reader.fieldOffset(table, 1);
    }

    const string = reader.fieldOffset(table, 0);
    assertRead(reader.getString(string), CHAIN_STRING, 'innermost string');

    // The innermost table holds the string alone, after a header of one
    // offset of 4 bytes, where the others hold two
    assertRead(string - table, 4, 'header length of the innermost table');
}

/**
 * A tree of `depth` levels of nodes of a uint32, the level, and a vector of
 * `fanout` nodes of the level below, around leaves of a uint32, a float64
 * and a string. The root is the node of level `depth`.
 */
function treeShape(
    kind: string,
    depth: number,
    fanout: number,
    size: number
): Shape {
    return {
        name: `${kind} tree (depth ${depth}, fanout ${fanout})`,
        long: false,
        size,
        builders: () => nodeBuilder(depth, fanout).bytes(),
        inPlace: () => treeInPlace(depth, fanout),
        check: reader => {
            const leaves = checkNode(
                reader,
                reader.rootOffset(0),
                reader.rootOffset(1),
                depth,
                fanout
            );
            assertRead(leaves, fanout ** depth, 'leaves');
        }
    };
}

/** The builder of a node of level `level`, and of every node below it */
function nodeBuilder(level: number, fanout: number): TableBuilder {
    if (level === 0) {
        const leaf = new TableBuilder(3);
        fillLeaf(leaf);

        return leaf;
    }

    const children: TableBuilder[] = [];
    for (let i = 0; i < fanout; i++) {
        children.push(nodeBuilder(level - 1, fanout));
    }

    const node = new TableBuilder(2);
    node.setUint32(level);
    node.setVector(children);

    return node;
}

function treeInPlace(depth: number, fanout: number): Uint8Array {
    const root = new TableBuilder(2);
    fillNode(root, depth, fanout);

    return root.bytes();
}

/** Sets a node of level `level`, above the leaves, and every node below it */
function fillNode(node: TableItem, level: number, fanout: number): void {
    node.setUint32(level);

    if (level === 1) {
        node.setVectorInPlace(fanout, 3, fillLeaf);
    } else {
        node.setVectorInPlace(fanout, 2, child => {
            fillNode(child, level - 1, fanout);
        });
    }
}

function fillLeaf(leaf: TableItem): void {
    leaf.setUint32(1);
    leaf.setFloat64(2);
    leaf.setString(LEAF_STRING);
}

/**
 * Checks the node of level `level` whose fields lie at `levelField` and
 * `vectorField`, and every node below it, and returns its count of leaves
 */
function checkNode(
    reader: TableReader,
    levelField: number,
    vectorField: number,
    level: number,
    fanout: number
): number {
    assertRead(reader.getUint32(levelField), level, 'level of a node');

    const children = reader.getVectorOffsets(vectorField);
    assertRead(children.length, fanout, `children of a node of level ${level}`);

    if (level === 1) {
        children.forEach(leaf => {
            checkLeaf(reader, leaf);
        });

        return children.length;
    }

    let leaves = 0;
    for (const child of children) {
        const childLevel = reader.fieldOffset(child, 0);
        const childVector = reader.fieldOffset(child, 1);
        leaves += checkNode(reader, childLevel, childVector, level - 1, fanout);
    }

    return leaves;
}

function checkLeaf(reader: TableReader, leaf: number): void {
    assertRead(
        reader.getUint32(reader.fieldOffset(leaf, 0)),
        1,
        'uint32 of a leaf'
    );
    assertRead(
        reader.getFloat64(reader.fieldOffset(leaf, 1)),
        2,
        'float64 of a leaf'
    );
    assertRead(
        reader.getString(reader.fieldOffset(leaf, 2)),
        LEAF_STRING,
        'string of a leaf'
    );
}

/** A table of a vector of `count` tables, each of a uint32, its index */
function uint32VectorShape(count: number, size: number, long = false): Shape {
    return {
        name: `vector of ${thousands(count)} tables of a uint32`,
        long,
        size,
        builders: () => uint32Builders(count),
        inPlace: () => uint32sInPlace(count),
        check: reader => {
            checkItems(reader, count, (item, index) => {
                assertRead(
                    reader.getUint32(reader.fieldOffset(item, 0)),
                    index,
                    `uint32 of item ${index}`
                );
            });
        }
    };
}

function uint32Builders(count: number): Uint8Array {
    const items: TableBuilder[] = [];
    for (let i = 0; i < count; i++) {
        const item = new TableBuilder(1);
        item.setUint32(i);
        items.push(item);
    }

    const root = new TableBuilder(1);
    root.setVector(items);

    return root.bytes();
}

function uint32sInPlace(count: number): Uint8Array {
    const root = new TableBuilder(1);
    root.setVectorInPlace(count, 1, setIndex);

    return root.bytes();
}

function setIndex(item: TableItem, index: number): void {
    item.setUint32(index);
}

/** A table of a vector of `count` tables, each of a uint32 and a string */
function stringVectorShape(count: number, size: number): Shape {
    return {
        name: `vector of ${thousands(count)} tables of a string`,
        long: false,
        size,
        builders: () => stringBuilders(count),
        inPlace: () => stringsInPlace(count),
        check: reader => {
            checkItems(reader, count, (item, index) => {
                assertRead(
                    reader.getUint32(reader.fieldOffset(item, 0)),
                    1,
                    `uint32 of item ${index}`
                );
                assertRead(
                    reader.getString(reader.fieldOffset(item, 1)),
                    ITEM_STRING,
                    `string of item ${index}`
                );
            });
        }
    };
}

function stringBuilders(count: number): Uint8Array {
    const items: TableBuilder[] = [];
    for (let i = 0; i < count; i++) {
        const item = new TableBuilder(2);
        fillStringItem(item);
        items.push(item);
    }

    const root = new TableBuilder(1);
    root.setVector(items);

    return root.bytes();
}

function stringsInPlace(count: number): Uint8Array {
    const root = new TableBuilder(1);
    root.setVectorInPlace(count, 2, fillStringItem);

    return root.bytes();
}

function fillStringItem(item: TableItem): void {
    item.setUint32(1);
    item.setString(ITEM_STRING);
}

/** Checks that the root's vector has `count` items, and checks each */
function checkItems(
    reader: TableReader,
    count: number,
    checkItem: (item: number, index: number) => void
): void {
    const items = reader.getVectorOffsets(reader.rootOffset(0));
    assertRead(items.length, count, 'items');

    items.forEach(checkItem);
}

/**
 * A root of one field, a level table of level `depth`: each level table of
 * a uint8, 1, and the level table below it, and level 0's of a uint8 and
 * the innermost table, of a float64 array and 500 uint8 arrays. The float64
 * array makes every nested table need 8-byte alignment, so each is padded.
 */
function paddedShape(depth: number, size: number): Shape {
    return {
        name: `padded nesting of depth ${thousands(depth)}`,
        long: false,
        size,
        builders: () => paddedBuilders(depth),
        inPlace: () => paddedInPlace(depth),
        check: reader => {
            checkPadded(reader, depth);
        }
    };
}

function paddedBuilders(depth: number): Uint8Array {
    let table = new TableBuilder(1 + PADDED_ARRAYS);
    fillInnermost(table);

    for (let level = 0; level <= depth; level++) {
        const outer = new TableBuilder(2);
        outer.setUint8(1);
        outer.setTable(table);
        table = outer;
    }

    const root = new TableBuilder(1);
    root.setTable(table);

    return root.bytes();
}

function paddedInPlace(depth: number): Uint8Array {
    const root = new TableBuilder(1);
    root.setTableInPlace(2, table => {
        fillLevel(table, depth);
    });

    return root.bytes();
}

/** Sets the level table of level `level`, and every table in it */
function fillLevel(table: TableItem, level: number): void {
    table.setUint8(1);

    if (level > 0) {
        table.setTableInPlace(2, inner => {
            fillLevel(inner, level - 1);
        });
    } else {
        table.setTableInPlace(1 + PADDED_ARRAYS, fillInnermost);
    }
}

function fillInnermost(table: TableItem): void {
    table.setFloat64Array(PADDED_COLUMN);
    for (let i = 0; i < PADDED_ARRAYS; i++) {
        table.setUint8Array(PADDED_BYTES);
    }
}

function checkPadded(reader: TableReader, depth: number): void {
    let table = reader.rootOffset(0);
    for (let level = depth; level >= 0; level--) {
        assertRead(
            reader.getUint8(reader.fieldOffset(table, 0)),
            1,
            `uint8 of level ${level}`
        );
        table = reader.fieldOffset(table, 1);
    }

    // The array's elements follow its count, of 4 bytes in the default
    // layout, and are aligned from the start of the bytes when every table
    // around it was padded
    const column = reader.fieldOffset(table, 0);
    assertRead((column + 4) % 8, 0, 'alignment of the float64 array');
    assertArray(reader.getFloat64Array(column), PADDED_COLUMN, 'float64 array');

    for (let i = 1; i <= PADDED_ARRAYS; i++) {
        const bytes = reader.getUint8Array(reader.fieldOffset(table, i));
        assertArray(bytes, PADDED_BYTES, `uint8 array ${i}`);
    }
}

/** `value` with thousands separated by commas, as the suites name sizes */
export function thousands(value: number): string {
    return value.toLocaleString('en-US');
}

/** Throws unless `actual` is `expected`, compared with `Object.is` */
export function assertRead(
    actual: unknown,
    expected: unknown,
    what: string
): void {
    if (!Object.is(actual, expected)) {
        throw new Error(
            `Read ${String(actual)} as the ${what}, rather than ${String(expected)}`
        );
    }
}

export function assertArray(
    actual: ArrayLike<number>,
    expected: ArrayLike<number>,
    what: string
): void {
    assertRead(actual.length, expected.length, `length of the ${what}`);

    for (let i = 0; i < expected.length; i++) {
        assertRead(actual[i], expected[i], `element ${i} of the ${what}`);
    }
}
