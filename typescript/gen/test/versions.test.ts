import { expect, it } from 'hypotes';
import { generated, RUNTIME, TARGETS } from './generated.ts';

const { DecodeError } = (await import(RUNTIME)) as { DecodeError: typeof Error };

it.each(TARGETS)(
    'should require the version slot even when every version is accepted in %s',
    async target => {
        const source = `
            message Entry (offset_type: uint8, version: 255, since: 0) { count: uint16; }
            message Record (sized, offset_type: uint8, version: 255, since: 0) {
                count: uint16;
                total: uint32 (since: 5);
            }
        `;
        const { Entry, Record, readEntry, serializeRecord } = (await generated(
            'versions.tafla',
            source,
            target
        )) as {
            Entry: new (bytes: Uint8Array) => unknown;
            Record: new (bytes: Uint8Array) => { hasTotal(): boolean; total(): number };
            readEntry: (bytes: Uint8Array) => { count: number };
            serializeRecord: (fields: { count: number; total: number }) => Uint8Array;
        };
        expect(() => new Entry(new Uint8Array())).toThrow(DecodeError);
        expect(() => new Record(Uint8Array.of(1))).toThrow(DecodeError);

        const bytes = serializeRecord({ count: 2, total: 17 });
        for (let version = 0; version <= 255; version++) {
            expect(readEntry(Uint8Array.of(version, 2, 2, 0))).toStrictEqual({ count: 2 });
            bytes[1] = version;
            const record = new Record(bytes);
            expect(record.hasTotal()).toBe(version >= 5);
            expect(record.total()).toBe(version >= 5 ? 17 : 0);
        }
    }
);

it.each(TARGETS)(
    'should report both bounds when an explicit version range has one member in %s',
    async target => {
        const source =
            'message Entry (offset_type: uint8, version: 7, since: 7) { count: uint16; }';
        const { Entry } = (await generated('entry.tafla', source, target)) as {
            Entry: new (bytes: Uint8Array) => unknown;
        };
        expect(() => new Entry(Uint8Array.of(7))).not.toThrow();
        for (const version of [6, 8]) {
            expect(() => new Entry(Uint8Array.of(version))).toThrow(
                expect.objectContaining({
                    detail: { kind: 'version-outside-range', version, first: 7, last: 7 }
                })
            );
        }
    }
);
