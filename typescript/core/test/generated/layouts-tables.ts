import {
    array,
    optional,
    table,
    vector,
    type Kinds,
    type TableShape
} from './kinds.ts';
import type {
    PageFields,
    Uint8OffsetsVersionedFields
} from './layouts/typescript/layouts.ts';
import { messageOf } from './schemas.ts';

// The messages of schemas/layouts.tafla, which hold the same fields in each
// layout that the other example schemas don't use, with their offset types
// and lengths from their attributes, and their versions from the schema

const KINDS: Kinds<Uint8OffsetsVersionedFields> = {
    id: 'uint32',
    name: 'string',
    values: array('uint16')
};

const PAGE: TableShape<PageFields> = table<PageFields>(
    {
        values: array('float64'),
        label: optional('string'),
        get children() {
            return optional(vector(PAGE, { whole: false, alignment: 8 }));
        }
    },
    { whole: false, offsetType: 'uint8' }
);

export const LAYOUTS_MESSAGES = [
    messageOf(
        'layouts',
        'Batch',
        {
            tag: 'uint8',
            pages: vector(PAGE, { whole: false, alignment: 8 }),
            tail: 'uint8'
        },
        { sized: true, offsetType: 'uint16', whole: false }
    ),
    messageOf(
        'layouts',
        'SmallBatch',
        {
            first: PAGE,
            pages: vector(PAGE, { whole: false })
        },
        { offsetType: 'uint8', whole: false }
    ),
    messageOf('layouts', 'Uint8OffsetsVersioned', KINDS, {
        offsetType: 'uint8',
        version: 255
    }),
    messageOf('layouts', 'Uint16OffsetsSized', KINDS, {
        offsetType: 'uint16',
        sized: true
    }),
    messageOf('layouts', 'Uint16OffsetsVersioned', KINDS, {
        offsetType: 'uint16',
        version: 65_535
    }),
    messageOf('layouts', 'Uint32OffsetsSized', KINDS, { sized: true })
];
