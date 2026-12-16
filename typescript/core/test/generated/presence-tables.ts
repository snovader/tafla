import { array, optional, struct, table, vector } from './kinds.ts';
import type {
    DetailFields,
    DetailV1Fields,
    EntryFields,
    EntryV1Fields,
    ExtentFields,
    PointFields,
    PointV1Fields
} from './presence/typescript/presence.ts';
import { enumOf, messageOf, structOf } from './schemas.ts';

// The messages, struct and enum of schemas/presence.tafla, with the kinds of
// their fields: optional ones, which tables may leave out, and those that
// later revisions append, which a writer of the latest always writes.
// presence.test.ts tests what's specific to them: the defaults of absent
// fields, and the versions and revisions that read each other.
//
// A table or a message that holds a field that may be missing, optional or
// added by a later version or revision, isn't read whole, and nor is a
// vector of such tables.

/** Not read whole, as a table that may lack a field */
const NOT_WHOLE = { whole: false };

const POINT = table<PointFields>(
    { x: 'float64', y: 'float64', z: 'float64', label: optional('string') },
    NOT_WHOLE
);

const POINT_V1 = table<PointV1Fields>({ x: 'float64', y: 'float64' });

const ENTRY = table<EntryFields>(
    { key: 'uint16', note: optional('string'), weight: 'float32' },
    NOT_WHOLE
);

const ENTRY_V1 = table<EntryV1Fields>(
    { key: 'uint16', note: optional('string') },
    NOT_WHOLE
);

const EXTENT = struct<ExtentFields>({ width: 'float32', height: 'float32' });

const DETAIL = table<DetailFields>(
    {
        count: 'uint8',
        names: optional('strings'),
        flags: optional(array('bool')),
        ratio: optional('float16')
    },
    NOT_WHOLE
);

const DETAIL_V1 = table<DetailV1Fields>({ count: 'uint8' });

export const PRESENCE_MESSAGES = [
    messageOf(
        'presence',
        'Record',
        {
            id: 'uint32',
            name: optional('string'),
            values: optional(array('float64')),
            origin: optional(POINT),
            flag: optional('bool'),
            entries: optional(vector(ENTRY, NOT_WHOLE)),
            total: optional('int64'),
            label: 'string',
            extent: optional(EXTENT)
        },
        { sized: true, version: 2, firstVersion: 1, ...NOT_WHOLE }
    ),
    messageOf(
        'presence',
        'RecordV1',
        {
            id: 'uint32',
            name: optional('string'),
            values: optional(array('float64')),
            origin: optional(POINT_V1),
            flag: optional('bool'),
            entries: optional(vector(ENTRY_V1, NOT_WHOLE)),
            total: optional('int64')
        },
        { sized: true, version: 1, ...NOT_WHOLE }
    ),
    messageOf(
        'presence',
        'Sample',
        { key: 'uint32', count: 'uint16' },
        NOT_WHOLE
    ),
    messageOf('presence', 'SampleV1', { key: 'uint32' }),
    // The enum Level, a uint8
    messageOf(
        'presence',
        'Graded',
        {
            grade: 'uint8',
            level: optional('uint8'),
            levels: optional(array('uint8')),
            floor: 'uint8'
        },
        NOT_WHOLE
    ),
    messageOf(
        'presence',
        'Measured',
        {
            id: 'uint32',
            ratio: optional('float16'),
            ratios: optional(array('float16')),
            flags: optional(array('bool')),
            names: optional('strings'),
            detail: optional(DETAIL),
            tags: 'strings',
            scale: 'float16'
        },
        { sized: true, version: 2, firstVersion: 1, ...NOT_WHOLE }
    ),
    messageOf(
        'presence',
        'MeasuredV1',
        {
            id: 'uint32',
            ratio: optional('float16'),
            ratios: optional(array('float16')),
            flags: optional(array('bool')),
            names: optional('strings'),
            detail: optional(DETAIL_V1)
        },
        { sized: true, version: 1, ...NOT_WHOLE }
    ),
    messageOf(
        'presence',
        'Wide',
        { id: 'uint32', label: 'string', count: 'uint32' },
        { version: 4_294_967_295, firstVersion: 1, ...NOT_WHOLE }
    ),
    messageOf(
        'presence',
        'WideV1',
        { id: 'uint32' },
        { version: 2_147_483_647 }
    ),
    messageOf(
        'presence',
        'Interval',
        { start: 'int32', stop: 'int32' },
        { version: 2, firstVersion: 1 }
    ),
    messageOf(
        'presence',
        'IntervalV1',
        { start: 'int32', stop: 'int32' },
        { version: 1 }
    )
];

export const PRESENCE_STRUCTS = [structOf('presence', 'Extent', EXTENT)];

export const PRESENCE_ENUMS = [
    enumOf('presence', 'Level', { Low: 0, High: 2 })
];
