package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.FieldDescription.*;

import java.util.*;
import java.util.function.*;

/**
 * Builds tables as their descriptions set them out, as every implementation's conformance test does,
 * with {@link TableBuilder}, or with {@link TableSizer} and {@link TableWriter}
 */
final class Tables {
    private Tables() {}

    /** {@return a builder of the table with all its fields set} */
    static TableBuilder build(TableDescription table) {
        var builder = createBuilder(table);
        for (var field : table.fields()) {
            setField(builder, field);
        }

        return builder;
    }

    /** {@return a builder of the table's layout and version, with none of its fields set yet} */
    static TableBuilder createBuilder(TableDescription table) {
        return createBuilder(table, table.fields().size());
    }

    /** {@return a builder of the table's layout and version, of {@code fields} fields, none set yet} */
    static TableBuilder createBuilder(TableDescription table, int fields) {
        return new TableBuilder(fields, table.writtenLayout());
    }

    /** Sets the field on the builder with the setter of its type, building a nested table first */
    static void setField(TableBuilder builder, FieldDescription field) {
        switch (field) {
            case AbsentField ignored -> builder.setAbsent();
            case ScalarField scalar -> scalar.type().set(builder, scalar.value());
            case BoolField bool -> builder.setUint8(bool.uint8());
            case ArrayField array -> array.type().setArray(builder, array.values());
            case BoolArrayField array -> builder.setBoolArray(array.values());
            case StringField string -> builder.setString(string.value());
            case StructField struct -> builder.setStruct(StructBytes.pack(struct.types(), List.of(struct.values())));
            case StructArrayField array -> builder.setStructArray(
                StructBytes.pack(array.fields(), array.items()),
                StructBytes.size(array.fields()),
                StructBytes.alignment(array.fields())
            );
            case TableField table -> setTable(builder, build(table.table()), table.from(), table.alignment());
            case VectorField vector -> setVector(builder, vector);
            case StringVectorField vector -> builder.setStringVector(vector.values());
        }
    }

    /**
     * Sets a nested table that's already built, from its builder or its bytes as {@code from} says,
     * with the alignment given or by default. It takes the bytes only of a table set from bytes.
     */
    static void setTable(TableBuilder builder, TableBuilder nested, Source from, OptionalInt alignment) {
        switch (from) {
            case BUILDER -> {
                if (alignment.isPresent()) {
                    builder.setTable(nested, alignment.getAsInt());
                } else {
                    builder.setTable(nested);
                }
            }
            case BYTES -> {
                if (alignment.isPresent()) {
                    builder.setTable(nested.bytes(), alignment.getAsInt());
                } else {
                    builder.setTable(nested.bytes());
                }
            }
        }
    }

    private static void setVector(TableBuilder builder, VectorField vector) {
        var items = vector.items();
        var builders = items.stream().map(item -> build(item.table())).toList();
        var allBuilders = items.stream().allMatch(item -> item.from() == Source.BUILDER);

        if (vector.alignment().isEmpty()) {
            setVector(builder, builders, allBuilders);
        } else if (allBuilders) {
            builder.setVector(builders, vector.alignment().getAsInt());
        } else {
            var bytes = builders.stream().map(TableBuilder::bytes).toArray(byte[][]::new);
            builder.setVector(bytes, vector.alignment().getAsInt());
        }
    }

    /**
     * Sets a vector of tables that are already built, in order and without padding, from their
     * builders when they're all builders, as an empty vector is. {@link TableBuilder} takes a
     * vector of builders or one of bytes, so a vector with bytes is set from every item's bytes,
     * which a builder writes as its parent would.
     */
    static void setVector(TableBuilder builder, List<TableBuilder> items, boolean allBuilders) {
        if (allBuilders) {
            builder.setVector(items);
        } else {
            builder.setVector(items.stream().map(TableBuilder::bytes).toArray(byte[][]::new));
        }
    }

    /**
     * {@return the bytes of the table, sized with {@link TableSizer} and written with
     * {@link TableWriter}}. They write the tables nested in it straight into it, each in its own
     * offset type, so those must have no header, as {@link #nestedHeaderless} and
     * {@link #nestedInPlace} make them.
     */
    static byte[] write(TableDescription table) {
        return write(size(table).writer(), table);
    }

    /** {@return a sizer of the table's layout and version, with all its fields added} */
    static TableSizer size(TableDescription table) {
        return size(table, table.fields().size());
    }

    /** {@return a sizer of {@code fields} fields, the table's added and those after them not yet} */
    static TableSizer size(TableDescription table, int fields) {
        var sizer = new TableSizer(fields, table.writtenLayout());
        addFields(sizer, table.fields(), table.layout().offsetType());

        return sizer;
    }

    /** {@return the bytes that the writer writes from the table's fields, each with its index} */
    static byte[] write(TableWriter writer, TableDescription table) {
        return write(writer, table, IntUnaryOperator.identity());
    }

    /**
     * {@return the bytes that the writer writes from the table's fields}, with each field's index
     * and each item end's item passed through {@code indices}, which can change them
     */
    static byte[] write(TableWriter writer, TableDescription table, IntUnaryOperator indices) {
        writeFields(writer, table.fields(), table.layout().offsetType(), indices);
        return writer.bytes();
    }

    /** Writes the table's fields with the writer, each with its index, which may be followed by more */
    static void writeFields(TableWriter writer, TableDescription table) {
        writeFields(writer, table.fields(), table.layout().offsetType(), IntUnaryOperator.identity());
    }

    /**
     * {@return the description with every table nested in it made one that a {@link TableSizer}
     * and a {@link TableWriter} write}: from its builder and without a header, with the offset type
     * that it has, which may differ from that of the table that holds it
     */
    static TableDescription nestedHeaderless(TableDescription table) {
        var fields = table.fields().stream().map(Tables::fieldHeaderless).toList();
        return new TableDescription(table.layout(), table.version(), fields, table.missing());
    }

    private static FieldDescription fieldHeaderless(FieldDescription field) {
        return switch (field) {
            case TableField table -> new TableField(Source.BUILDER, tableHeaderless(table.table()), table.alignment());
            case VectorField vector -> new VectorField(
                vector.items().stream()
                    .map(item -> new NestedTable(Source.BUILDER, tableHeaderless(item.table())))
                    .toList(),
                vector.alignment()
            );
            default -> field;
        };
    }

    private static TableDescription tableHeaderless(TableDescription nested) {
        var layout = LayoutDescription.headerless(nested.layout().offsetType());
        var fields = nested.fields().stream().map(Tables::fieldHeaderless).toList();

        return new TableDescription(layout, OptionalLong.empty(), fields, nested.missing());
    }

    /**
     * {@return whether a {@link TableSizer} and a {@link TableWriter} write the table as it's
     * described}, with every table nested in it straight into it: none of them has a header
     */
    static boolean nestsHeaderless(TableDescription table) {
        return table.fields().stream().allMatch(field -> switch (field) {
            case TableField nested -> isHeaderless(nested.table());
            case VectorField vector -> vector.items().stream().allMatch(item -> isHeaderless(item.table()));
            default -> true;
        });
    }

    private static boolean isHeaderless(TableDescription nested) {
        return nested.layout().headerSize() == 0 && nestsHeaderless(nested);
    }

    /**
     * {@return the description with every table nested in it made one that a {@link TableBuilder}
     * records in place}: from its builder, without a header, and with the root's offset type
     */
    static TableDescription nestedInPlace(TableDescription table) {
        var fields = fieldsInPlace(table.fields(), table.layout().offsetType());
        return new TableDescription(table.layout(), table.version(), fields, table.missing());
    }

    private static List<FieldDescription> fieldsInPlace(List<FieldDescription> fields, OffsetType offsetType) {
        return fields.stream().map(field -> fieldInPlace(field, offsetType)).toList();
    }

    private static FieldDescription fieldInPlace(FieldDescription field, OffsetType offsetType) {
        return switch (field) {
            case TableField table -> new TableField(
                Source.BUILDER,
                tableInPlace(table.table(), offsetType),
                table.alignment()
            );
            case VectorField vector -> new VectorField(
                vector.items().stream().map(item -> itemInPlace(item, offsetType)).toList(),
                vector.alignment()
            );
            default -> field;
        };
    }

    private static NestedTable itemInPlace(NestedTable item, OffsetType offsetType) {
        return new NestedTable(Source.BUILDER, tableInPlace(item.table(), offsetType));
    }

    private static TableDescription tableInPlace(TableDescription nested, OffsetType offsetType) {
        var layout = LayoutDescription.headerless(offsetType);
        var fields = fieldsInPlace(nested.fields(), offsetType);

        return new TableDescription(layout, OptionalLong.empty(), fields, nested.missing());
    }

    /**
     * Adds the field of a table of {@code offsetType} to the sizer with the method of its type, and
     * then a nested table's fields
     */
    private static void addField(TableSizer sizer, FieldDescription field, OffsetType offsetType) {
        switch (field) {
            // An absent field takes no bytes but its offset, which the table's count of fields adds
            case AbsentField ignored -> {}
            case ScalarField scalar -> scalar.type().add(sizer);
            case BoolField ignored -> sizer.addUint8();
            case ArrayField array -> array.type().addArray(sizer, array.values().length);
            case BoolArrayField array -> sizer.addBoolArray(array.values().length);
            case StringField string -> sizer.addString(string.value());
            case StructField struct -> sizer.addStruct(StructBytes.size(struct.types()));
            case StructArrayField array -> sizer.addStructArray(
                array.items().size(),
                StructBytes.size(array.fields()),
                StructBytes.alignment(array.fields())
            );
            case TableField table -> {
                sizer.addTable(alignmentOf(table));
                addNested(sizer, table.table(), offsetType);
            }
            case VectorField vector -> {
                sizer.addVector(vector.items().size());
                for (var item : vector.items()) {
                    // The padding of a vector with an alignment, which its writer writes before
                    // the count and after each item but the last
                    vector.alignment().ifPresent(sizer::addTable);
                    addNested(sizer, item.table(), offsetType);
                }
            }
            case StringVectorField vector -> sizer.addStringVector(vector.values());
        }
    }

    /**
     * Adds a nested table's fields, in its own offset type when it isn't {@code parentType}, that
     * of the table that holds it
     */
    private static void addNested(TableSizer sizer, TableDescription table, OffsetType parentType) {
        var offsetType = table.layout().offsetType();
        var fields = table.fields();

        if (offsetType == parentType) {
            var parent = sizer.startTable(fields.size());
            addFields(sizer, fields, offsetType);
            sizer.endTable(parent);
        } else {
            var parent = sizer.startTable(fields.size(), offsetType);
            addFields(sizer, fields, offsetType);
            sizer.endTableWithOffsetType(parent);
        }
    }

    private static void addFields(TableSizer sizer, List<FieldDescription> fields, OffsetType offsetType) {
        for (var field : fields) {
            addField(sizer, field, offsetType);
        }
    }

    private static void writeFields(
        TableWriter writer,
        List<FieldDescription> fields,
        OffsetType offsetType,
        IntUnaryOperator indices
    ) {
        for (int index = 0; index < fields.size(); index++) {
            writeField(writer, index, fields.get(index), offsetType, indices);
        }
    }

    /**
     * Writes field {@code index} of a table of {@code offsetType} with the setter of its type, and
     * then a nested table's fields
     */
    private static void writeField(
        TableWriter writer,
        int fieldIndex,
        FieldDescription field,
        OffsetType offsetType,
        IntUnaryOperator indices
    ) {
        var index = indices.applyAsInt(fieldIndex);
        switch (field) {
            case AbsentField ignored -> writer.setAbsent(index);
            case ScalarField scalar -> scalar.type().set(writer, index, scalar.value());
            case BoolField bool -> writer.setUint8(index, bool.uint8());
            case ArrayField array -> array.type().setArray(writer, index, array.values());
            case BoolArrayField array -> writer.setBoolArray(index, array.values());
            case StringField string -> writer.setString(index, string.value());
            case StructField struct -> writer.setStruct(index, StructBytes.pack(struct.types(), List.of(struct.values())));
            case StructArrayField array -> writer.setStructArray(
                index,
                StructBytes.pack(array.fields(), array.items()),
                StructBytes.size(array.fields()),
                StructBytes.alignment(array.fields())
            );
            case TableField table -> {
                writer.setTable(index, alignmentOf(table));
                writeNested(writer, table.table(), offsetType, indices);
            }
            case VectorField vector when vector.alignment().isPresent() ->
                writeVectorAligned(writer, index, vector, offsetType, indices);
            case VectorField vector -> writeVector(writer, index, vector.items(), offsetType, indices);
            case StringVectorField vector -> writer.setStringVector(index, vector.values());
        }
    }

    private static void writeVector(
        TableWriter writer,
        int index,
        List<NestedTable> items,
        OffsetType offsetType,
        IntUnaryOperator indices
    ) {
        var vector = writer.setVector(index, items.size());
        for (int item = 0; item < items.size(); item++) {
            writeNested(writer, items.get(item).table(), offsetType, indices);
            writer.setItemEnd(vector, indices.applyAsInt(item));
        }
    }

    /** Writes a vector whose description has an alignment, with the writer's aligned calls */
    private static void writeVectorAligned(
        TableWriter writer,
        int index,
        VectorField field,
        OffsetType offsetType,
        IntUnaryOperator indices
    ) {
        var items = field.items();
        var alignment = field.alignment().orElseThrow();

        var vector = writer.setVectorAligned(index, items.size(), alignment);
        for (int item = 0; item < items.size(); item++) {
            writeNested(writer, items.get(item).table(), offsetType, indices);
            writer.setItemEndAligned(vector, indices.applyAsInt(item), items.size(), alignment);
        }
    }

    /**
     * Writes a nested table's fields, in its own offset type when it isn't {@code parentType}, that
     * of the table that holds it
     */
    private static void writeNested(
        TableWriter writer,
        TableDescription table,
        OffsetType parentType,
        IntUnaryOperator indices
    ) {
        var offsetType = table.layout().offsetType();
        var fields = table.fields();

        if (offsetType == parentType) {
            var parent = writer.startTable(fields.size());
            writeFields(writer, fields, offsetType, indices);
            writer.endTable(parent);
        } else {
            var parent = writer.startTable(fields.size(), offsetType);
            writeFields(writer, fields, offsetType, indices);
            writer.endTableWithOffsetType(parent);
        }
    }

    /**
     * {@return the alignment that {@code SPEC.md} gives a nested table}: the one passed to
     * {@code setTable()}, or by default 4 for bytes, and for a builder the largest alignment of its
     * arrays, arrays of structs, own nested tables and vectors whose items are padded, or 1 if it
     * has none of them
     */
    static int alignmentOf(TableField field) {
        if (field.alignment().isPresent()) {
            return field.alignment().getAsInt();
        }

        if (field.from() == Source.BYTES) {
            return Integer.BYTES;
        }

        var alignment = 1;
        for (var nested : field.table().fields()) {
            var fieldAlignment = switch (nested) {
                case TableField table -> alignmentOf(table);
                case VectorField vector -> vector.alignment().orElse(1);
                default -> arrayAlignment(nested).orElse(1);
            };
            alignment = Math.max(alignment, fieldAlignment);
        }

        return alignment;
    }

    /**
     * {@return the alignment of an array's elements from the start of its table}: the size of a
     * scalar array's elements, or of the largest scalar of an array's structs, and nothing for a
     * field of any other type, such as an array of bools, which isn't padded
     */
    static OptionalInt arrayAlignment(FieldDescription field) {
        return switch (field) {
            case ArrayField array -> OptionalInt.of(array.type().size());
            case StructArrayField array -> OptionalInt.of(StructBytes.alignment(array.fields()));
            default -> OptionalInt.empty();
        };
    }
}
