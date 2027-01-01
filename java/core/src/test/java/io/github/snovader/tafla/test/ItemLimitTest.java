package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.item_limit.*;
import net.jqwik.api.*;
import net.jqwik.api.constraints.*;

import java.util.*;
import java.util.function.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * The code generated from {@code rust/gen/tests/java_item_limit.tafla}, whose vectors hold tables
 * of 1,024 and 1,025 bytes, on either side of the longest item that a vector's writer reserves at
 * once and writes at the positions that the schema fixes. Each table takes its fields from the
 * start of a row of bytes.
 */
public class ItemLimitTest {
    /** The bytes of the longer table's fields: a {@code Half} and a {@code HalfAndTag} */
    private static final int ROW_LENGTH = Half.SIZE + HalfAndTag.SIZE;

    @Property
    void rows_hold_the_bytes_that_TableBuilder_writes_and_read_back_their_items(
        @ForAll("rows") List<byte[]> rows,
        @ForAll @IntRange(max = 16) int extra,
        @ForAll byte fill
    ) {
        var fields = new Rows.Fields(
            rows.stream().map(ItemLimitTest::toAt1024).toList(),
            rows.stream().map(ItemLimitTest::toPast1024).toList()
        );

        var builder = new TableBuilder(2);
        setRows(builder, rows, Half.SIZE);
        setRows(builder, rows, HalfAndTag.SIZE);

        var bytes = Rows.serialize(fields);
        assertArrayEquals(builder.bytes(), bytes);
        GivenBytesAssertions.assertWrittenInto(bytes, given -> Rows.serializeInto(fields, given), extra, fill);
        assertEquals(fields, readRows(new Rows(bytes)));
    }

    @Provide
    Arbitrary<List<byte[]>> rows() {
        return Arbitraries.bytes().array(byte[].class).ofSize(ROW_LENGTH).list().ofMaxSize(3);
    }

    private static At1024.Fields toAt1024(byte[] row) {
        return new At1024.Fields(Half.read(row, 0), Half.read(row, Half.SIZE));
    }

    private static Past1024.Fields toPast1024(byte[] row) {
        return new Past1024.Fields(Half.read(row, 0), HalfAndTag.read(row, Half.SIZE));
    }

    /** Sets a vector of the rows, each a {@code Half} and a struct of the next {@code second} bytes */
    private static void setRows(TableBuilder builder, List<byte[]> rows, int second) {
        BiConsumer<TableBuilder.Item, Integer> set = (item, index) -> {
            var row = rows.get(index);
            item.setStruct(Arrays.copyOf(row, Half.SIZE));
            item.setStruct(Arrays.copyOfRange(row, Half.SIZE, Half.SIZE + second));
        };

        builder.setVector(rows.size(), 2, set::accept);
    }

    private static Rows.Fields readRows(Rows rows) {
        return new Rows.Fields(
            rows.at1024().stream().map(item -> new At1024.Fields(item.first(), item.second())).toList(),
            rows.past1024().stream().map(item -> new Past1024.Fields(item.first(), item.second())).toList()
        );
    }
}
