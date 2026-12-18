package io.github.snovader.tafla.benchmarks.test;

import io.github.snovader.tafla.TableBuilder;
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

    @Provide
    Arbitrary<BuilderShapes.Shape> builderShapes() {
        return Arbitraries.of(BuilderShapes.ALL);
    }

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_build_each_shape_from_builders_as_in_place(@ForAll("builderShapes") BuilderShapes.Shape shape) {
        var fromBuilders = shape.fromBuilders().buildChecked();
        var inPlace = shape.inPlace().buildChecked();

        assertArrayEquals(fromBuilders, inPlace);
        assertSame(shape.fromBuilders(), BuilderShapes.variant(shape.fromBuilders().name()));
        assertSame(shape.inPlace(), BuilderShapes.variant(shape.inPlace().name()));
    }

    /** The encoded size of each shape, in bytes, by the name of its variant from builders */
    private static final Map<String, Integer> BUILDER_SHAPE_SIZES = Map.ofEntries(
        Map.entry("chain of 10 builders", 1_228),
        Map.entry("chain of 200 builders", 22_508),
        Map.entry("chain of 400 builders", 44_908),
        Map.entry("deep tree (depth 12 and fanout 2) of builders", 294_888),
        Map.entry("wide tree (depth 4 and fanout 10) of builders", 542_216),
        Map.entry("vector of 100000 builders of a uint32", 1_200_008),
        Map.entry("vector of 5000 builders of a string", 1_600_008),
        Map.entry("padded nesting of depth 1 from builders", 104_080),
        Map.entry("padded nesting of depth 10 from builders", 104_224),
        Map.entry("padded nesting of depth 100 from builders", 105_664),
        Map.entry("padded nesting of depth 400 from builders", 110_464),
        Map.entry("table of 1000 uint8 arrays of 63 B from builders", 71_004),
        Map.entry("table of 1000 uint8 arrays of 255 B from builders", 263_004),
        Map.entry("table of 100 int16 arrays of 1000 from builders", 200_804),
        Map.entry("table of 100 float64 arrays of 1000 from builders", 801_216),
        Map.entry("table of 2000 strings of 63 B from builders", 142_004),
        Map.entry("table of 2000 strings of 64 B from builders", 144_004),
        Map.entry("table of 2000 strings of 255 B from builders", 526_004),
        Map.entry("table of 2000 strings of 256 B from builders", 528_004),
        Map.entry("padded document of 1000 rows from builders", 12_040),
        Map.entry("table of 16 strings of 8 B from builders", 260),
        Map.entry("table of 100 strings of 8 B from builders", 1_604),
        Map.entry("table of 20000 strings of 8 B from builders", 320_004),
        Map.entry("vector of 5000 tables of 32 B from builders", 180_008),
        Map.entry("vector of 1000 tables of 512 B from builders", 516_008),
        Map.entry("table of 20000 uint32s from builders", 160_004),
        Map.entry("rejected vector of 2000 tables of 1000 B from builders", 0)
    );

    @Property(generation = GenerationMode.EXHAUSTIVE)
    void should_write_each_shape_in_its_encoded_size(@ForAll("builderShapes") BuilderShapes.Shape shape) {
        var size = Objects.requireNonNull(BUILDER_SHAPE_SIZES.get(shape.fromBuilders().name()), shape::toString);

        assertEquals(size, shape.fromBuilders().build().get().length);
        assertEquals(size, shape.inPlace().build().get().length);
    }

    @Example
    void should_fail_the_check_of_a_chain_of_another_length() {
        var shorter = BuilderShapes.variant("chain of 10 builders");
        var longer = BuilderShapes.variant("chain of 200 builders");

        assertThrows(IllegalStateException.class, () -> shorter.check().accept(longer.build().get()));
        assertThrows(IllegalStateException.class, () -> longer.check().accept(shorter.build().get()));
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
