import { array, struct, table, vector } from './kinds.ts';
import { enumOf, messageOf, structOf } from './schemas.ts';
import type {
    ColumnsFields,
    ItemFields,
    PairFields,
    SampleFields,
    StepFields
} from './shapes/typescript/shapes.ts';

// The messages, structs and enums of schemas/shapes.tafla, with the kinds
// of their fields, and the layout and version of Document

const COLUMNS = table<ColumnsFields>({
    base: 'int64',
    keys: array('uint32'),
    a: array('float32'),
    b: array('float32')
});

const PAIR = table<PairFields>({ first: 'float32', second: 'float32' });

export const ITEM = table<ItemFields>({ value: 'float32', pair: PAIR });

export const SAMPLE = struct<SampleFields>({
    key: 'uint32',
    a: 'float32',
    b: 'float32'
});

/** The enums State, a uint16, and Priority, an int8, and a uint32 */
const STEP = struct<StepFields>({
    state: 'uint16',
    priority: 'int8',
    seconds: 'uint32'
});

export const SHAPES_MESSAGES = [
    messageOf('shapes', 'Point', {
        x: 'float64',
        y: 'float64',
        id: 'int64',
        name: 'string'
    }),
    messageOf(
        'shapes',
        'Document',
        { x: 'float64', y: 'float64', name: 'string', columns: COLUMNS },
        { sized: true, version: 1 }
    ),
    messageOf('shapes', 'ItemList', { items: vector(ITEM) }),
    messageOf('shapes', 'Task', {
        priority: 'int8',
        history: array('uint16'),
        step: STEP,
        name: 'string'
    })
];

export const SHAPES_STRUCTS = [
    structOf('shapes', 'Sample', SAMPLE),
    structOf('shapes', 'Step', STEP)
];

export const SHAPES_ENUMS = [
    enumOf('shapes', 'Priority', { Low: -1, Normal: 0, High: 1 }),
    enumOf('shapes', 'State', { Waiting: 0, Running: 1, Done: 2, Failed: 1000 })
];
