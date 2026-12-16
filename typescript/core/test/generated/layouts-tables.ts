import { array, type Kinds } from './kinds.ts';
import type { Uint8OffsetsFields } from './layouts/typescript/layouts.ts';
import { messageOf } from './schemas.ts';

// The messages of schemas/layouts.tafla, which hold the same fields in every
// layout, with their offset types and lengths from their attributes, and
// their versions from the schema

const KINDS: Kinds<Uint8OffsetsFields> = {
    id: 'uint32',
    name: 'string',
    values: array('uint16')
};

export const LAYOUTS_MESSAGES = [
    messageOf('layouts', 'Uint8Offsets', KINDS, { offsetType: 'uint8' }),
    messageOf('layouts', 'Uint8OffsetsSized', KINDS, {
        offsetType: 'uint8',
        sized: true
    }),
    messageOf('layouts', 'Uint8OffsetsVersioned', KINDS, {
        offsetType: 'uint8',
        version: 255
    }),
    messageOf('layouts', 'Uint8OffsetsSizedVersioned', KINDS, {
        offsetType: 'uint8',
        sized: true,
        version: 0
    }),
    messageOf('layouts', 'Uint16Offsets', KINDS, { offsetType: 'uint16' }),
    messageOf('layouts', 'Uint16OffsetsSized', KINDS, {
        offsetType: 'uint16',
        sized: true
    }),
    messageOf('layouts', 'Uint16OffsetsVersioned', KINDS, {
        offsetType: 'uint16',
        version: 65_535
    }),
    messageOf('layouts', 'Uint16OffsetsSizedVersioned', KINDS, {
        offsetType: 'uint16',
        sized: true,
        version: 1
    }),
    messageOf('layouts', 'Uint32Offsets', KINDS),
    messageOf('layouts', 'Uint32OffsetsSized', KINDS, { sized: true }),
    messageOf('layouts', 'Uint32OffsetsVersioned', KINDS, {
        version: 4_294_967_295
    }),
    messageOf('layouts', 'Uint32OffsetsSizedVersioned', KINDS, {
        sized: true,
        version: 2
    })
];
