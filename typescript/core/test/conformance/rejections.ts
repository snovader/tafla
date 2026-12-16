import { TableBuilder, TableLayout } from 'tafla';
import type {
    BuildStep,
    FieldDescription,
    Fill,
    RejectionField,
    RejectionItem,
    RejectionTable
} from './description.ts';
import { setField } from './tables.ts';

/**
 * Builds a rejection's table, or its neighbour, up to `step`: its layout and
 * builder, then its fields up to the one at `step`, all of them when it has
 * fewer, and when `step` is the finish, or `finish` is set, its bytes.
 * Creating the layout is part of the constructor's step, since
 * `TableLayout.create()` checks the version against the header's slots.
 *
 * @returns The table's bytes, when it's finished.
 * @throws {BuildError} Where the table can't be built.
 */
export function buildTo(
    table: RejectionTable,
    step: BuildStep,
    finish: boolean
): Uint8Array | undefined {
    const builder = createBuilder(table);
    if (step.at === 'constructor' && !finish) {
        return undefined;
    }

    const last = step.at === 'field' ? step.field : table.fields.length - 1;
    for (const field of table.fields.slice(0, last + 1)) {
        setRejectionField(builder, field);
    }

    return step.at === 'finish' || finish ? builder.bytes() : undefined;
}

function createBuilder({
    layout,
    version,
    count,
    fields
}: RejectionTable): TableBuilder {
    const tableLayout = TableLayout.create({
        sized: layout.sized,
        version: layout.versioned ? version : undefined,
        offsetType: layout.offsetType
    });

    return new TableBuilder(count ?? fields.length, tableLayout);
}

/** A table nested from its builder, with every field set, or its bytes */
function buildItem({ from, table }: RejectionItem): TableBuilder | Uint8Array {
    const builder = createBuilder(table);
    for (const field of table.fields) {
        setRejectionField(builder, field);
    }

    return from === 'builder' ? builder : builder.bytes();
}

/**
 * Sets a rejection's field, whose fills are repeated: an array's value, a
 * string of a vector of strings, or a vector's item, which is built once
 * and nested as many times
 */
function setRejectionField(builder: TableBuilder, field: RejectionField): void {
    switch (field.type) {
        case 'string[]':
            builder.setStringVector(
                field.value.map(string =>
                    typeof string === 'string'
                        ? string
                        : string.fill.repeat(string.length)
                )
            );
            return;

        case 'struct[]':
            if ('bytes' in field) {
                builder.setStructArray(
                    new Uint8Array(field.bytes),
                    field.size,
                    field.alignment
                );
                return;
            }

            break;

        case 'table':
            builder.setTable(buildItem(field), field.alignment);
            return;

        case 'vector':
            builder.setVector(
                Array.isArray(field.items)
                    ? field.items.map(buildItem)
                    : repeatItem(field.items)
            );
            return;

        default:
            break;
    }

    if ('value' in field && isFill(field.value)) {
        setFilledArray(builder, field.type, field.value);
        return;
    }

    // The rest describe fields as a table's description does
    setField(builder, field as FieldDescription);
}

function repeatItem(
    items: Fill<RejectionItem>
): Array<TableBuilder | Uint8Array> {
    const item = buildItem(items.fill);
    return Array.from({ length: items.length }, () => item);
}

function isFill(value: unknown): value is Fill<number> {
    return typeof value === 'object' && value != null && 'fill' in value;
}

/**
 * Sets an array of `length` copies of a value. A uint8 array is written as
 * the bytes themselves, since the longest fills, of 64 MiB, are of bytes.
 */
function setFilledArray(
    builder: TableBuilder,
    type: RejectionField['type'],
    { fill, length }: Fill<number>
): void {
    if (type !== 'uint8[]') {
        throw new TypeError(`The suite fills no ${type}`);
    }

    builder.setUint8Array(new Uint8Array(length).fill(fill));
}
