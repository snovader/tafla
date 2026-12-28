package io.github.snovader.tafla.benchmarks.test;

import io.github.snovader.tafla.OffsetType;
import io.github.snovader.tafla.TableBuilder;
import io.github.snovader.tafla.TableLayout;
import io.github.snovader.tafla.benchmarks.*;
import io.github.snovader.tafla.benchmarks.codecs.*;
import net.jqwik.api.*;

import java.util.*;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Checks that every codec reads back exactly what it wrote for every workload, so that the
 * benchmarks can't time a codec that skips or corrupts part of the work.
 */
public class RoundTripTest {
    @Provide
    Arbitrary<Codec> codecs() {
        return Arbitraries.of(Codecs.all());
    }

    @Provide
    Arbitrary<String> sampleCodecs() {
        return Arbitraries.of(List.copyOf(Codecs.samples().keySet()));
    }

    @Provide
    Arbitrary<String> structsCodecs() {
        return Arbitraries.of(List.copyOf(Codecs.structs().keySet()));
    }

    @Provide
    Arbitrary<String> reusedBytesCodecs() {
        return Arbitraries.of(List.copyOf(Codecs.reusedBytesDocuments().keySet()));
    }

    @Provide
    Arbitrary<Integer> documentRows() {
        return Arbitraries.of(Workloads.DOCUMENT_ROWS);
    }

    @Provide
    Arbitrary<StringShape> stringShapes() {
        return Arbitraries.of(StringShapes.ALL);
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_read_back_the_record(@ForAll("codecs") Codec codec) {
        assertReadBack(codec.record(), Workloads.RECORD);
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_read_back_documents(@ForAll("codecs") Codec codec, @ForAll("documentRows") int rows) {
        assertReadBack(codec.document(), Workloads.documentInput(rows));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_write_documents_into_reused_bytes_as_into_new_ones(
        @ForAll("reusedBytesCodecs") String codec,
        @ForAll("documentRows") int rows
    ) {
        var workload = Objects.requireNonNull(Codecs.reusedBytesDocuments().get(codec));
        var input = Workloads.documentInput(rows);

        assertArrayEquals(workload.serialize(input), Codecs.serializeIntoChecked(workload, input));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_sum_a_document_column_in_order(@ForAll("codecs") Codec codec, @ForAll("documentRows") int rows) {
        var input = Workloads.documentInput(rows);

        double expected = 0;
        for (var value : input.a()) {
            expected += value;
        }

        var bytes = codec.document().serialize(input);
        assertEquals(expected, codec.document().sumA(bytes));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_read_back_the_vector_of_nested_tables(@ForAll("codecs") Codec codec) {
        assertReadBack(codec.list(), Workloads.listInput(Workloads.LIST_ITEMS));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_read_back_the_array_of_structs(@ForAll("structsCodecs") String codec) {
        assertReadBack(Codecs.structs(codec), Workloads.listInput(Workloads.LIST_ITEMS));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_read_back_the_fixed_size_record(@ForAll("sampleCodecs") String codec) {
        assertReadBack(Codecs.sample(codec), Workloads.SAMPLE);
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_read_back_every_string_of_each_shape(
        @ForAll("codecs") Codec codec,
        @ForAll("stringShapes") StringShape shape
    ) {
        assertReadBack(codec.strings(), shape.strings());
    }

    @Provide
    Arbitrary<String> nestedWriteStrategies() {
        return Arbitraries.of(List.copyOf(TaflaCodec.nestedDocumentWrites().keySet()));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_write_the_bytes_of_documents_in_place_by_each_strategy(
        @ForAll("nestedWriteStrategies") String strategy,
        @ForAll("documentRows") int rows
    ) {
        var writes = TaflaCodec.nestedDocumentWrites();
        var workload = Objects.requireNonNull(writes.get(strategy));
        var input = Workloads.documentInput(rows);
        var bytes = workload.serialize(input);

        assertEquals(TaflaCodec.IN_PLACE, writes.firstEntry().getKey());
        assertArrayEquals(TaflaCodec.create().document().serialize(input), bytes);
        assertReadBack(workload, input);
        // The check that the nested writes run before timing
        assertArrayEquals(bytes, Codecs.serializeAsChecked(workload, writes.firstEntry().getValue(), input));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_write_the_bytes_of_the_vector_in_place_by_each_strategy(@ForAll("nestedWriteStrategies") String strategy) {
        var writes = TaflaCodec.nestedListWrites();
        var workload = Objects.requireNonNull(writes.get(strategy));
        var input = Workloads.listInput(Workloads.LIST_ITEMS);
        var bytes = workload.serialize(input);

        assertEquals(List.copyOf(TaflaCodec.nestedDocumentWrites().keySet()), List.copyOf(writes.keySet()));
        assertArrayEquals(TaflaCodec.create().list().serialize(input), bytes);
        assertReadBack(workload, input);
        assertArrayEquals(bytes, Codecs.serializeAsChecked(workload, writes.firstEntry().getValue(), input));
    }

    @Example
    void should_fail_the_check_of_a_write_of_other_bytes_that_read_back() {
        var input = Workloads.listInput(Workloads.LIST_ITEMS);
        var structs = TaflaCodec.create().structs();
        var tables = TaflaCodec.create().list();

        assertThrows(IllegalStateException.class, () -> Codecs.serializeAsChecked(structs, tables, input));
    }

    @Provide
    Arbitrary<String> listCodecs() {
        return Arbitraries.of(List.copyOf(StringListCodecs.all().keySet()));
    }

    @Provide
    Arbitrary<ListShape> listShapes() {
        return Arbitraries.of(ListShapes.ALL);
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_read_back_every_string_and_the_last_of_each_list(
        @ForAll("listCodecs") String codec,
        @ForAll("listShapes") ListShape shape
    ) {
        var workload = StringListCodecs.named(codec);
        var strings = shape.strings();

        assertReadBack(workload, strings);
        assertEquals(strings.getLast(), workload.readLast(workload.serialize(strings)));
        assertArrayEquals(workload.serialize(strings), StringListCodecs.serializeChecked(workload, strings));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_write_the_builders_vectors_of_strings_from_generated_code(@ForAll("listShapes") ListShape shape) {
        var builder = new TableBuilder(1);
        builder.setStringVector(shape.strings());

        var generated = StringListCodecs.named(StringListCodecs.STRING_VECTOR).serialize(shape.strings());
        assertArrayEquals(builder.bytes(), generated);
    }

    @Provide
    Arbitrary<String> accesses() {
        return Arbitraries.of(List.copyOf(ItemAccesses.all().keySet()));
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_sum_the_last_item_and_every_item_in_order(@ForAll("accesses") String name) {
        var access = ItemAccesses.named(name);
        var input = Workloads.listInput(Workloads.LIST_ITEMS);
        var tafla = TaflaCodec.create();
        var tables = tafla.list().serialize(input);
        var structs = tafla.structs().serialize(input);

        double every = 0;
        for (var item : input.items()) {
            every += ItemAccesses.sum(item);
        }
        var last = ItemAccesses.sum(input.items().getLast());

        assertEquals(last, access.lastTable(tables));
        assertEquals(every, access.everyTable(tables));
        assertEquals(last, access.lastStruct(structs));
        assertEquals(every, access.everyStruct(structs));
    }

    @Example
    void should_read_back_the_vector_of_nested_tables_with_narrow_offsets() {
        var workload = new NarrowListWorkload();
        var input = Workloads.listInput(Workloads.LIST_ITEMS);

        assertReadBack(workload, input);
    }

    @Example
    void should_sum_the_last_item_and_every_item_of_the_narrow_vector_in_order() {
        var workload = new NarrowListWorkload();
        var input = Workloads.listInput(Workloads.LIST_ITEMS);
        var bytes = workload.serialize(input);

        double every = 0;
        for (var item : input.items()) {
            every += ItemAccesses.sum(item);
        }

        assertEquals(ItemAccesses.sum(input.items().getLast()), workload.sumLastItem(bytes));
        assertEquals(every, workload.sumEveryItem(bytes));
    }

    @Example
    void should_write_the_narrow_vector_as_builders_of_its_offset_types_write_it() {
        var input = Workloads.listInput(Workloads.LIST_ITEMS);
        var narrow = TableLayout.builder().offsetType(OffsetType.UINT8).build();

        var items = new ArrayList<TableBuilder>();
        for (var item : input.items()) {
            var pair = new TableBuilder(2, narrow);
            pair.setFloat32(item.first());
            pair.setFloat32(item.second());

            var table = new TableBuilder(2, narrow);
            table.setFloat32(item.value());
            table.setTable(pair);
            items.add(table);
        }
        var list = new TableBuilder(1, TableLayout.builder().offsetType(OffsetType.UINT16).build());
        list.setVector(items);

        var generated = new NarrowListWorkload().serialize(input);
        assertArrayEquals(list.bytes(), generated);
        // Narrower than the same items with the default offsets
        assertTrue(generated.length < TaflaGenCodec.create().list().serialize(input).length);
    }

    @Example
    void should_read_back_the_vectors_of_series() {
        var input = Workloads.seriesListInput(Workloads.LIST_ITEMS);

        assertReadBack(SeriesListWorkload.named(SeriesListWorkload.UNALIGNED), input);
        assertReadBack(SeriesListWorkload.named(SeriesListWorkload.ALIGNED), input);
        assertThrows(IllegalArgumentException.class, () -> SeriesListWorkload.named("padded"));
    }

    @Example
    void should_sum_the_last_series_and_every_series_of_each_vector() {
        var input = Workloads.seriesListInput(Workloads.LIST_ITEMS);

        for (var vector : List.of(SeriesListWorkload.UNALIGNED, SeriesListWorkload.ALIGNED)) {
            var workload = SeriesListWorkload.named(vector);
            var bytes = workload.serialize(input);

            // The values are multiples of a quarter, so their sums are exact
            assertEquals(1_591, workload.sumLastItem(bytes), vector);
            assertEquals(79_900, workload.sumEveryItem(bytes), vector);
        }
    }

    @Example
    void should_write_the_vectors_of_series_as_builders_write_them_with_and_without_an_alignment() {
        var input = Workloads.seriesListInput(Workloads.LIST_ITEMS);

        var items = new ArrayList<TableBuilder>();
        for (var series : input.series()) {
            var table = new TableBuilder(2);
            table.setFloat64Array(series.values());
            table.setUint8(series.id());
            items.add(table);
        }
        var unaligned = new TableBuilder(1);
        unaligned.setVector(items);
        var aligned = new TableBuilder(1);
        aligned.setVector(items, Long.BYTES);

        var generated = SeriesListWorkload.named(SeriesListWorkload.UNALIGNED).serialize(input);
        assertArrayEquals(unaligned.bytes(), generated);
        assertEquals(8_508, generated.length);

        var generatedAligned = SeriesListWorkload.named(SeriesListWorkload.ALIGNED).serialize(input);
        assertArrayEquals(aligned.bytes(), generatedAligned);
        assertEquals(9_201, generatedAligned.length);
    }

    @Example
    void should_write_the_builders_tables_from_generated_code() {
        var built = TaflaCodec.create();
        var generated = TaflaGenCodec.create();
        var list = Workloads.listInput(Workloads.LIST_ITEMS);

        assertArrayEquals(built.record().serialize(Workloads.RECORD), generated.record().serialize(Workloads.RECORD));
        for (var rows : Workloads.DOCUMENT_ROWS) {
            var document = Workloads.documentInput(rows);
            assertArrayEquals(built.document().serialize(document), generated.document().serialize(document));
        }
        assertArrayEquals(built.list().serialize(list), generated.list().serialize(list));
        assertArrayEquals(built.structs().serialize(list), generated.structs().serialize(list));
        assertArrayEquals(built.sample().serialize(Workloads.SAMPLE), generated.sample().serialize(Workloads.SAMPLE));
        for (var shape : StringShapes.ALL) {
            assertArrayEquals(built.strings().serialize(shape.strings()), generated.strings().serialize(shape.strings()));
        }
    }

    @Example
    void should_fail_the_check_of_a_codec_that_loses_signed_zero() {
        var input = new SampleInput(1, -0.0f, 1);
        var lossy = new Workload<SampleInput>() {
            @Override
            public byte[] serialize(SampleInput sample) {
                return new byte[0];
            }

            @Override
            public SampleInput deserialize(byte[] bytes) {
                return new SampleInput(1, 0.0f, 1);
            }
        };

        assertThrows(IllegalStateException.class, () -> Codecs.serializeChecked(lossy, input));
    }

    private static <T> void assertReadBack(Workload<T> workload, T input) {
        var bytes = workload.serialize(input);

        assertEquals(input, workload.deserialize(bytes));
        // The check that each benchmark runs before timing
        assertArrayEquals(bytes, Codecs.serializeChecked(workload, input));
    }
}
