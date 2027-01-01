import {
    readRecord,
    readSample,
    readTriples,
    serializeAlignedSeriesList,
    serializeDocument,
    serializeDocumentInto,
    serializeItemList,
    serializeNarrowItemList,
    serializeRecord,
    serializeSample,
    serializeSeriesList,
    serializeTriples,
    AlignedSeriesList,
    Document,
    ItemList,
    NarrowItemList,
    SeriesList,
    type ItemFields,
    type SeriesVector
} from '../generated/tafla/workloads.ts';
import type {
    DocumentOutput,
    ItemInput,
    ListInput,
    SeriesInput,
    SeriesListInput
} from '../workloads.ts';
import type { Codec } from './codec.ts';

/**
 * The code that tafla-gen generates from `workloads.tafla`, which writes each
 * message's table in one call with a `TableSizer` and a `TableWriter`, rather
 * than nesting `TableBuilder`s, and reads it with the generated getters, or
 * with the standalone reads where the generated fields are the workload's
 * output.
 *
 * The workloads' inputs are flat, so the document and the vector are written
 * from fields in the generated shape, which `serialize()` creates in each
 * call, as the protobufjs codec creates its messages. Reading them creates
 * the workloads' outputs from the generated readers.
 */
export const taflaGen: Codec = {
    name: 'tafla-gen',
    record: {
        serialize(input) {
            return serializeRecord(input);
        },
        deserialize(bytes) {
            // The record's fields are the workload's
            return readRecord(bytes);
        }
    },
    document: {
        serialize({ x, y, name, base, keys, a, b }) {
            return serializeDocument({
                x,
                y,
                name,
                columns: { base, keys, a, b }
            });
        },
        serializeInto({ x, y, name, base, keys, a, b }, bytes) {
            return serializeDocumentInto(
                { x, y, name, columns: { base, keys, a, b } },
                bytes
            );
        },
        deserialize(bytes): DocumentOutput {
            const document = new Document(bytes);
            const columns = document.columns();

            return {
                x: document.x(),
                y: document.y(),
                name: document.name(),
                base: columns.base(),
                keys: columns.keys(),
                a: columns.a(),
                b: columns.b()
            };
        },
        sumA(bytes) {
            const a = new Document(bytes).columns().a();

            let sum = 0;
            for (let i = 0; i < a.length; i++) {
                sum += a[i];
            }

            return sum;
        }
    },
    list: {
        serialize({ items }) {
            return serializeItemList({ items: items.map(toItemFields) });
        },
        deserialize(bytes) {
            const tables = new ItemList(bytes).items();

            const items = new Array<ItemInput>(tables.length());
            for (let i = 0; i < items.length; i++) {
                const item = tables.get(i);
                const pair = item.pair();

                items[i] = {
                    value: item.value(),
                    first: pair.first(),
                    second: pair.second()
                };
            }

            return { items };
        }
    },
    // The list's items and their pairs with uint8 offsets, in a table of
    // uint16 offsets, written and read as the list is
    narrowList: {
        serialize({ items }) {
            return serializeNarrowItemList({ items: items.map(toItemFields) });
        },
        deserialize(bytes) {
            const tables = new NarrowItemList(bytes).items();

            const items = new Array<ItemInput>(tables.length());
            for (let i = 0; i < items.length; i++) {
                const item = tables.get(i);
                const pair = item.pair();

                items[i] = {
                    value: item.value(),
                    first: pair.first(),
                    second: pair.second()
                };
            }

            return { items };
        }
    },
    // The two vectors of series differ in the schema alone, so each is
    // written and read by the same calls, with a loop of its own
    seriesList: {
        serialize(input) {
            return serializeSeriesList(input);
        },
        deserialize(bytes) {
            return readSeries(new SeriesList(bytes).series());
        },
        sumLast(bytes) {
            const series = new SeriesList(bytes).series();

            return sumValues(series.get(series.length() - 1).values());
        },
        sumEvery(bytes) {
            const series = new SeriesList(bytes).series();

            let sum = 0;
            for (let i = 0; i < series.length(); i++) {
                sum += sumValues(series.get(i).values());
            }

            return sum;
        }
    },
    alignedSeriesList: {
        serialize(input) {
            return serializeAlignedSeriesList(input);
        },
        deserialize(bytes) {
            return readSeries(new AlignedSeriesList(bytes).series());
        },
        sumLast(bytes) {
            const series = new AlignedSeriesList(bytes).series();

            return sumValues(series.get(series.length() - 1).values());
        },
        sumEvery(bytes) {
            const series = new AlignedSeriesList(bytes).series();

            let sum = 0;
            for (let i = 0; i < series.length(); i++) {
                sum += sumValues(series.get(i).values());
            }

            return sum;
        }
    },
    structs: {
        serialize(input) {
            return serializeTriples(input);
        },
        deserialize(bytes) {
            // TriplesFields also accepts readonly inputs. The reader
            // creates a fresh array of items for every result.
            return readTriples(bytes) as ListInput;
        }
    },
    sample: {
        serialize(input) {
            return serializeSample(input);
        },
        deserialize(bytes) {
            return readSample(bytes);
        }
    }
};

function toItemFields({ value, first, second }: ItemInput): ItemFields {
    return { value, pair: { first, second } };
}

/** Every series' array, as its getter returns it, and its id */
function readSeries(tables: SeriesVector): SeriesListInput {
    const series = new Array<SeriesInput>(tables.length());
    for (let i = 0; i < series.length; i++) {
        const item = tables.get(i);
        series[i] = { values: item.values(), id: item.id() };
    }

    return { series };
}

function sumValues(values: Float64Array): number {
    let sum = 0;
    for (let i = 0; i < values.length; i++) {
        sum += values[i];
    }

    return sum;
}
