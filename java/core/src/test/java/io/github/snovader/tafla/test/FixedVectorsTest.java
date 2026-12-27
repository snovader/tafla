package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.fixed_vectors.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;
import org.jspecify.annotations.Nullable;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.*;
import java.util.function.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * The code generated from {@code rust/gen/tests/fixed_vectors.tafla}, whose vectors hold tables
 * of 32, 33, 128 and 129 bytes. Their writer reserves each vector at once, and writes its items at
 * the positions that the schema fixes. Each table takes its fields from the start of a row of bytes.
 */
public class FixedVectorsTest {
    /** The bytes of the longest table's fields */
    private static final int ROW_LENGTH = 125;

    // The optional vectors hold rows of their own, so that a writer of one vector's items in
    // another's place fails

    @Property
    void a_batch_holds_the_bytes_that_TableBuilder_writes_and_reads_back_its_items(
        @ForAll("rows") List<byte[]> rows,
        @ForAll("optionalRows") Optional<List<byte[]>> optional32,
        @ForAll("optionalRows") Optional<List<byte[]>> optional128,
        @ForAll @IntRange(max = 16) int extra,
        @ForAll byte fill
    ) {
        var fields = new Batch.Fields(
            itemsOf(optional32, FixedVectorsTest::toAt32),
            itemsOf(rows, FixedVectorsTest::toAt32),
            itemsOf(rows, FixedVectorsTest::toPast32),
            itemsOf(optional128, FixedVectorsTest::toAt128),
            itemsOf(rows, FixedVectorsTest::toAt128),
            itemsOf(rows, FixedVectorsTest::toPast128)
        );

        var builder = new TableBuilder(6);
        setRows(builder, optional32, 3, FixedVectorsTest::setAt32);
        setRows(builder, rows, 3, FixedVectorsTest::setAt32);
        setRows(builder, rows, 3, FixedVectorsTest::setPast32);
        setRows(builder, optional128, 1, FixedVectorsTest::setAt128);
        setRows(builder, rows, 1, FixedVectorsTest::setAt128);
        setRows(builder, rows, 1, FixedVectorsTest::setPast128);

        var bytes = Batch.serialize(fields);
        assertArrayEquals(builder.bytes(), bytes);
        GivenBytesAssertions.assertWrittenInto(bytes, given -> Batch.serializeInto(fields, given), extra, fill);
        assertEquals(fields, readBatch(new Batch(bytes)));
    }

    @Property
    void a_pair_holds_the_bytes_that_TableBuilder_writes(
        @ForAll("rows") List<byte[]> rows,
        @ForAll("optionalRows") Optional<List<byte[]>> optional
    ) {
        var fields = new Pair.Fields(
            itemsOf(optional, FixedVectorsTest::toAt128),
            itemsOf(rows, FixedVectorsTest::toAt128)
        );

        var builder = new TableBuilder(2);
        setRows(builder, optional, 1, FixedVectorsTest::setAt128);
        setRows(builder, rows, 1, FixedVectorsTest::setAt128);

        assertArrayEquals(builder.bytes(), Pair.serialize(fields));
    }

    @Example
    void vectors_longer_than_a_table_can_be_throw_BuildException_before_any_item_is_written() {
        // 2^31 - 1 references to one item, which take no memory, but 256 GiB as tables
        var item = toAt128(new byte[ROW_LENGTH]);
        var fields = new Pair.Fields(null, Collections.nCopies(Integer.MAX_VALUE, item));

        assertThrows(BuildException.class, () -> Pair.serialize(fields));
        assertThrows(BuildException.class, () -> Pair.serializeInto(fields, new byte[1024]));
    }

    @Provide
    Arbitrary<List<byte[]>> rows() {
        return Arbitraries.bytes().array(byte[].class).ofSize(ROW_LENGTH).list().ofMaxSize(4);
    }

    @Provide
    Arbitrary<Optional<List<byte[]>>> optionalRows() {
        return rows().optional();
    }

    // The fields that a generated writer takes, from each row

    private static <T> List<T> itemsOf(List<byte[]> rows, Function<byte[], T> convert) {
        return rows.stream().map(convert).toList();
    }

    private static <T> @Nullable List<T> itemsOf(Optional<List<byte[]>> rows, Function<byte[], T> convert) {
        return rows.map(present -> itemsOf(present, convert)).orElse(null);
    }

    private static At32.Fields toAt32(byte[] row) {
        var view = littleEndian(row);
        return new At32.Fields(view.getLong(0), view.getLong(8), Integer.toUnsignedLong(view.getInt(16)));
    }

    private static Past32.Fields toPast32(byte[] row) {
        var view = littleEndian(row);
        return new Past32.Fields(view.getLong(0), view.getLong(8), Tagged.read(row, 16));
    }

    private static At128.Fields toAt128(byte[] row) {
        return new At128.Fields(Block.read(row, 0));
    }

    private static Past128ByteItemLimit.Fields toPast128(byte[] row) {
        return new Past128ByteItemLimit.Fields(TaggedBlock.read(row, 0));
    }

    private static ByteBuffer littleEndian(byte[] row) {
        return ByteBuffer.wrap(row).order(ByteOrder.LITTLE_ENDIAN);
    }

    // The same fields, set on a builder

    private static void setRows(
        TableBuilder builder,
        List<byte[]> rows,
        int fields,
        BiConsumer<TableBuilder.Item, byte[]> set
    ) {
        builder.setVector(rows.size(), fields, (item, index) -> set.accept(item, rows.get(index)));
    }

    private static void setRows(
        TableBuilder builder,
        Optional<List<byte[]>> rows,
        int fields,
        BiConsumer<TableBuilder.Item, byte[]> set
    ) {
        rows.ifPresentOrElse(present -> setRows(builder, present, fields, set), builder::setAbsent);
    }

    private static void setAt32(TableBuilder.Item item, byte[] row) {
        item.setStruct(Arrays.copyOf(row, 8));
        item.setStruct(Arrays.copyOfRange(row, 8, 16));
        item.setStruct(Arrays.copyOfRange(row, 16, 20));
    }

    private static void setPast32(TableBuilder.Item item, byte[] row) {
        item.setStruct(Arrays.copyOf(row, 8));
        item.setStruct(Arrays.copyOfRange(row, 8, 16));
        item.setStruct(Arrays.copyOfRange(row, 16, 21));
    }

    private static void setAt128(TableBuilder.Item item, byte[] row) {
        item.setStruct(Arrays.copyOf(row, 124));
    }

    private static void setPast128(TableBuilder.Item item, byte[] row) {
        item.setStruct(row);
    }

    // The fields read back through each table's getters

    private static Batch.Fields readBatch(Batch batch) {
        var optional32 = batch.optional32();
        var optional128 = batch.optional128();

        return new Batch.Fields(
            optional32 == null ? null : optional32.stream().map(FixedVectorsTest::readAt32).toList(),
            batch.at32().stream().map(FixedVectorsTest::readAt32).toList(),
            batch.past32().stream().map(FixedVectorsTest::readPast32).toList(),
            optional128 == null ? null : optional128.stream().map(FixedVectorsTest::readAt128).toList(),
            batch.at128().stream().map(FixedVectorsTest::readAt128).toList(),
            batch.past128().stream().map(FixedVectorsTest::readPast128).toList()
        );
    }

    private static At32.Fields readAt32(At32 item) {
        return new At32.Fields(item.x(), item.y(), item.z());
    }

    private static Past32.Fields readPast32(Past32 item) {
        return new Past32.Fields(item.x(), item.y(), item.z());
    }

    private static At128.Fields readAt128(At128 item) {
        return new At128.Fields(item.value());
    }

    private static Past128ByteItemLimit.Fields readPast128(Past128ByteItemLimit item) {
        return new Past128ByteItemLimit.Fields(item.value());
    }
}
