import type {
    BlockFields,
    FrameFields,
    QuadFields,
    RangeFields,
    ReadingFields,
    Vec2Fields
} from './fixed_fields/typescript/fixed-fields.ts';
import { array, struct, table, vector } from './kinds.ts';
import { messageOf, structOf } from './schemas.ts';

// The messages and structs of schemas/fixed_fields.tafla, with the kinds of
// their fields, and their layouts and versions. Overflow, whose fixed fields
// alone are too long for its offsets, can never be written, and has a test
// of its own.

const VEC2 = struct<Vec2Fields>({ x: 'float32', y: 'float32' });

const QUAD = struct<QuadFields>({
    a: 'float64',
    b: 'float64',
    c: 'float64',
    d: 'float64',
    e: 'float64',
    f: 'float64',
    g: 'float64',
    h: 'float64'
});

const BLOCK = struct<BlockFields>({
    first: QUAD,
    second: QUAD,
    third: QUAD,
    fourth: QUAD
});

const RANGE = table<RangeFields>({ start: 'uint32', end: 'uint32' });

const FRAME = table<FrameFields>({
    origin: VEC2,
    range: RANGE,
    flags: 'uint16'
});

const READING = table<ReadingFields>(
    { origin: VEC2, range: RANGE },
    { offsetType: 'uint8' }
);

export const FIXED_FIELDS_MESSAGES = [
    messageOf(
        'fixed_fields',
        'Tiny',
        { id: 'uint16', kind: 'uint8' },
        { offsetType: 'uint8', sized: true }
    ),
    messageOf(
        'fixed_fields',
        'Tagged',
        { id: 'uint32', position: VEC2, label: 'string' },
        { offsetType: 'uint8', sized: true, version: 3 }
    ),
    messageOf(
        'fixed_fields',
        'Header',
        { kind: 'uint8', length: 'uint16', values: array('uint8') },
        { offsetType: 'uint8' }
    ),
    messageOf(
        'fixed_fields',
        'Pixel',
        { position: VEC2, color: 'uint32' },
        { offsetType: 'uint16', sized: true, version: 2 }
    ),
    messageOf(
        'fixed_fields',
        'Strip',
        { id: 'uint32', origin: VEC2, values: array('uint16') },
        { offsetType: 'uint16' }
    ),
    messageOf(
        'fixed_fields',
        'Box',
        { min: VEC2, max: VEC2, range: RANGE },
        { version: 1 }
    ),
    messageOf('fixed_fields', 'Track', {
        id: 'uint32',
        origin: VEC2,
        frame: FRAME,
        points: array('float32'),
        name: 'string'
    }),
    messageOf('fixed_fields', 'Label', { text: 'string' }),
    messageOf('fixed_fields', 'Span', {
        name: 'string',
        range: RANGE,
        frame: FRAME,
        ranges: vector(RANGE)
    }),
    messageOf(
        'fixed_fields',
        'Series',
        { readings: vector(READING) },
        { offsetType: 'uint16' }
    )
];

export const FIXED_FIELDS_STRUCTS = [
    structOf('fixed_fields', 'Vec2', VEC2),
    structOf('fixed_fields', 'Quad', QUAD),
    structOf('fixed_fields', 'Block', BLOCK)
];
