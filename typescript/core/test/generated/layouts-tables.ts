import { array, type Kinds } from './kinds.ts';
import type { Uint8OffsetsVersionedFields } from './layouts/typescript/layouts.ts';
import { messageOf } from './schemas.ts';

// The messages of schemas/layouts.tafla, which hold the same fields in each
// layout that the other example schemas don't use, with their offset types
// and lengths from their attributes, and their versions from the schema

const KINDS: Kinds<Uint8OffsetsVersionedFields> = {
    id: 'uint32',
    name: 'string',
    values: array('uint16')
};

export const LAYOUTS_MESSAGES = [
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
