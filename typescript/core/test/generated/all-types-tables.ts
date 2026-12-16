import type {
    DocumentedFields,
    EntryFields,
    InnerFields,
    KeywordsFields,
    LabelsFields,
    MarkFields,
    OuterFields,
    PackedFields,
    PathFields,
    PointFields,
    SegmentFields,
    StepFields,
    TreeFields,
    TurnFields
} from './all_types/typescript/all-types.ts';
import {
    array,
    struct,
    structs,
    table,
    vector,
    type Kinds,
    type StructShape,
    type TableShape
} from './kinds.ts';
import { enumOf, messageOf, structOf } from './schemas.ts';

// The messages, structs and enums of schemas/all_types.tafla, with the kinds
// of their fields: an enum's the integer type that stores it.
//
// A vector of tables that hold strings, arrays or vectors isn't read whole,
// since a corrupted offset could make each item read the same bytes, and
// nor is a table that holds one, such as a tree, which can hold itself.

/** Not read whole, as a vector of tables of more than fixed fields, or a table of one */
const NOT_WHOLE = { whole: false };

/** A field of every scalar type, then a bool and a float16 */
const SCALARS: Kinds<PackedFields> = {
    int8: 'int8',
    uint8: 'uint8',
    int16: 'int16',
    uint16: 'uint16',
    int32: 'int32',
    uint32: 'uint32',
    int64: 'int64',
    uint64: 'uint64',
    float32: 'float32',
    float64: 'float64',
    bool: 'bool',
    float16: 'float16'
};

export const PACKED = struct<PackedFields>(SCALARS);

const INNER = table<InnerFields>({ name: 'string', values: array('float64') });

const OUTER = table<OuterFields>({ count: 'uint32', inner: INNER });

/** A table that holds a vector of its own type, which its getter finds */
const TREE: TableShape<TreeFields> = table<TreeFields>(
    {
        value: 'int32',
        get children() {
            return vector(TREE, NOT_WHOLE);
        }
    },
    NOT_WHOLE
);

const KEYWORDS = table<KeywordsFields>({
    class: 'uint8',
    default: 'uint8',
    in: 'uint8',
    match: 'uint8',
    self: 'uint8',
    type: 'string'
});

const LABELS = table<LabelsFields>({ values: 'strings' });

const ENTRY = table<EntryFields>({ key: 'string', aliases: 'strings' });

const DOCUMENTED = struct<DocumentedFields>({
    one: 'uint8',
    two: 'uint16',
    undocumented: 'uint32'
});

const POINT = struct<PointFields>({ x: 'float32', y: 'float32' });

const SEGMENT = struct<SegmentFields>({ start: POINT, end: POINT });

const PATH = table<PathFields>({ start: POINT, points: structs(POINT) });

const TURN = struct<TurnFields>({ direction: 'int8', mask: 'uint64' });

const MARK: StructShape<MarkFields> = struct<MarkFields>({
    level: 'uint8',
    change: 'int16',
    weight: 'float32',
    extent: 'int64',
    turn: TURN
});

const STEP = table<StepFields>({ level: 'uint8', mark: MARK, name: 'string' });

export const ALL_TYPES_MESSAGES = [
    messageOf('all_types', 'Scalars', SCALARS),
    messageOf('all_types', 'Arrays', {
        int8: array('int8'),
        uint8: array('uint8'),
        int16: array('int16'),
        uint16: array('uint16'),
        int32: array('int32'),
        uint32: array('uint32'),
        int64: array('int64'),
        uint64: array('uint64'),
        float32: array('float32'),
        float64: array('float64'),
        bool: array('bool'),
        float16: array('float16')
    }),
    messageOf(
        'all_types',
        'Nested',
        { label: 'string', outer: OUTER, trees: vector(TREE, NOT_WHOLE) },
        NOT_WHOLE
    ),
    messageOf('all_types', 'Reserved', { keywords: KEYWORDS }),
    messageOf(
        'all_types',
        'StringVectors',
        {
            id: 'uint32',
            tags: 'strings',
            labels: LABELS,
            entries: vector(ENTRY, NOT_WHOLE)
        },
        NOT_WHOLE
    ),
    messageOf(
        'all_types',
        'NarrowStringVectors',
        { names: 'strings', count: 'uint8' },
        { offsetType: 'uint16' }
    ),
    messageOf('all_types', 'Structs', {
        packed: PACKED,
        documented: structs(DOCUMENTED),
        segment: SEGMENT,
        segments: structs(SEGMENT),
        path: PATH
    }),
    messageOf(
        'all_types',
        'Enums',
        {
            level: 'uint8',
            levels: array('uint8'),
            direction: 'int8',
            directions: array('int8'),
            unit: 'uint16',
            units: array('uint16'),
            change: 'int16',
            changes: array('int16'),
            status: 'uint32',
            statuses: array('uint32'),
            sign: 'int32',
            signs: array('int32'),
            mask: 'uint64',
            masks: array('uint64'),
            extent: 'int64',
            extents: array('int64'),
            word: 'uint8',
            mark: MARK,
            marks: structs(MARK),
            steps: vector(STEP, NOT_WHOLE)
        },
        NOT_WHOLE
    )
];

export const ALL_TYPES_STRUCTS = [
    structOf('all_types', 'Packed', PACKED),
    structOf('all_types', 'Documented', DOCUMENTED),
    structOf('all_types', 'Point', POINT),
    structOf('all_types', 'Segment', SEGMENT),
    structOf('all_types', 'Mark', MARK),
    structOf('all_types', 'Turn', TURN)
];

export const ALL_TYPES_ENUMS = [
    enumOf('all_types', 'Level', { Low: 0, Medium: 1, High: 2 }),
    enumOf('all_types', 'Direction', {
        Backward: -1,
        None: 0,
        Forward: 1,
        FurthestBack: -128
    }),
    enumOf('all_types', 'Unit', { Last: 65_535, First: 0, V2: 2 }),
    enumOf('all_types', 'Change', { Least: -32_768, Greatest: 32_767 }),
    enumOf('all_types', 'Status', {
        Ok: 0,
        NotFound: 404,
        Greatest: 4_294_967_295
    }),
    enumOf('all_types', 'Sign', {
        Least: -2_147_483_648,
        Greatest: 2_147_483_647
    }),
    enumOf('all_types', 'Mask', {
        None: 0n,
        One: 1n,
        BeyondFloat64: 9_007_199_254_740_993n,
        All: 2n ** 64n - 1n
    }),
    enumOf('all_types', 'Extent', {
        Least: -(2n ** 63n),
        Zero: 0n,
        Greatest: 2n ** 63n - 1n
    }),
    enumOf('all_types', 'Word', {
        Class: 0,
        Default: 1,
        In: 2,
        Match: 3,
        Self: 4,
        Type: 5,
        True: 6,
        Null: 7,
        None: 8,
        Init: 9,
        New: 10,
        Name: 11,
        Value: 12
    })
];
