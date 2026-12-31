import { parentPort } from 'node:worker_threads';
import {
    serializeNested,
    serializeNestedInto,
    serializeShelf,
    serializeShelfInto,
    type NestedFields,
    type PageFields
} from './generated/string-runs.ts';

// Run in a worker, whose modules are its own, so that the string scratch
// starts as short as it does in a new process, and grows while a message's
// vectors of strings are encoded into it, after its own strings. Posts what
// the two serializers of each message write, first into new bytes, then
// into the caller's.

/** Pages whose words make the scratch longer, each page in turn */
const pages: PageFields[] = Array.from({ length: 12 }, (_, i) => ({
    heading: '€'.repeat(400 * (i + 1)),
    words: ['é'.repeat(100 * i), 'a'],
    note: i % 2 === 0 ? 'note' : undefined,
    sections: [{ text: 'a'.repeat(1000 * i) }]
}));

const nested: NestedFields = {
    title: 'a title before the strings of the tables',
    tags: ['😀'.repeat(3000), 'b'],
    page: pages[11],
    pages: pages.slice(0, 6),
    id: 7
};

const room = (): Uint8Array => new Uint8Array(400_000);

const written = [
    serializeNested(nested),
    serializeNestedInto(nested, room()),
    serializeShelf({ pages }),
    serializeShelfInto({ pages }, room())
];
// oxlint-disable-next-line unicorn/require-post-message-target-origin -- A worker's port, which has no origin
parentPort?.postMessage(written);
