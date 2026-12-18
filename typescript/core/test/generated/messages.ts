import {
    ALL_TYPES_ENUMS,
    ALL_TYPES_MESSAGES,
    ALL_TYPES_STRUCTS
} from './all-types-tables.ts';
import {
    FIXED_FIELDS_MESSAGES,
    FIXED_FIELDS_STRUCTS
} from './fixed-fields-tables.ts';
import { LAYOUTS_MESSAGES } from './layouts-tables.ts';
import {
    PRESENCE_ENUMS,
    PRESENCE_MESSAGES,
    PRESENCE_STRUCTS
} from './presence-tables.ts';
import type { Enum, Message, Struct, VersionedMessage } from './schemas.ts';
import {
    SHAPES_ENUMS,
    SHAPES_MESSAGES,
    SHAPES_STRUCTS
} from './shapes-tables.ts';

// The tables of every message, struct and enum of the example schemas, which
// messages.test.ts and structs.test.ts check alike, and generated.test.ts
// checks against the generated code's exports

/** Every message of the example schemas but fixed_fields' Overflow */
export const MESSAGES: Message[] = [
    ...ALL_TYPES_MESSAGES,
    ...FIXED_FIELDS_MESSAGES,
    ...LAYOUTS_MESSAGES,
    ...PRESENCE_MESSAGES,
    ...SHAPES_MESSAGES
];

/**
 * The messages that every message of the example schemas leaves out:
 * fixed_fields' Overflow, which is always too long for its offsets, and
 * fixed-fields.test.ts tests alone
 */
export const LEFT_OUT = ['fixed_fields.Overflow'];

export const VERSIONED = MESSAGES.filter(
    (message): message is VersionedMessage => message.version != null
);

export const STRUCTS: Struct[] = [
    ...ALL_TYPES_STRUCTS,
    ...FIXED_FIELDS_STRUCTS,
    ...PRESENCE_STRUCTS,
    ...SHAPES_STRUCTS
];

export const ENUMS: Enum[] = [
    ...ALL_TYPES_ENUMS,
    ...PRESENCE_ENUMS,
    ...SHAPES_ENUMS
];

/** The message of a name, such as `shapes.Point`, for a test of its own */
export function messageNamed(name: string): Message {
    return namedIn(MESSAGES, name);
}

/** The struct of a name, such as `shapes.Sample`, for a test of its own */
export function structNamed(name: string): Struct {
    return namedIn(STRUCTS, name);
}

function namedIn<T extends { name: string }>(items: T[], name: string): T {
    const item = items.find(entry => entry.name === name);
    if (item == null) {
        throw new Error(`No ${name} in the tables`);
    }

    return item;
}
