package io.github.snovader.tafla.benchmarks.jmh;

import io.github.snovader.tafla.benchmarks.*;
import io.github.snovader.tafla.benchmarks.codecs.*;
import org.openjdk.jmh.annotations.*;

import java.util.*;

/**
 * tafla's writes of the tables that the document and the vector of nested tables nest, by two
 * strategies from {@link TaflaCodec}: {@code in place}, the codec's own writes, which the other is
 * compared with, and {@code separate builders}, which nest a builder of each table. A method of its
 * own times each strategy, its name's suffix, so that each has its own call site, and so that a
 * regular expression can select one. The document's methods, {@code document…} with
 * {@code rows=100} and {@code rows=100000}, and the vector's, {@code vector…}, take states of their
 * own, so that the vector has no rows.
 */
public class NestedWritesBenchmark {
    @State(Scope.Benchmark)
    public static class Documents {
        @Param({"100", "100000"})
        public int rows;

        // Fields rather than constants, so that the JIT can't fold the input into the code
        private DocumentInput input;
        private DocumentWorkload inPlace;
        private DocumentWorkload separateBuilders;

        /**
         * Checks that separate builders write the bytes that tafla writes in place, which each
         * reads back, so that a fork of either runs both once
         */
        @Setup
        public void setUp() {
            var writes = TaflaCodec.nestedDocumentWrites();

            input = Workloads.documentInput(rows);
            inPlace = named(writes, TaflaCodec.IN_PLACE);
            separateBuilders = named(writes, TaflaCodec.SEPARATE_BUILDERS);
            Codecs.serializeAsChecked(separateBuilders, inPlace, input);
        }
    }

    @State(Scope.Benchmark)
    public static class Vectors {
        private ListInput input;
        private Workload<ListInput> inPlace;
        private Workload<ListInput> separateBuilders;

        /** Checks the strategies as {@link Documents#setUp()} does */
        @Setup
        public void setUp() {
            var writes = TaflaCodec.nestedListWrites();

            input = Workloads.listInput(Workloads.LIST_ITEMS);
            inPlace = named(writes, TaflaCodec.IN_PLACE);
            separateBuilders = named(writes, TaflaCodec.SEPARATE_BUILDERS);
            Codecs.serializeAsChecked(separateBuilders, inPlace, input);
        }
    }

    @Benchmark
    public byte[] documentInPlace(Documents documents) {
        return documents.inPlace.serialize(documents.input);
    }

    @Benchmark
    public byte[] documentSeparateBuilders(Documents documents) {
        return documents.separateBuilders.serialize(documents.input);
    }

    @Benchmark
    public byte[] vectorInPlace(Vectors vectors) {
        return vectors.inPlace.serialize(vectors.input);
    }

    @Benchmark
    public byte[] vectorSeparateBuilders(Vectors vectors) {
        return vectors.separateBuilders.serialize(vectors.input);
    }

    private static <W> W named(Map<String, W> writes, String strategy) {
        return Objects.requireNonNull(writes.get(strategy), strategy);
    }
}
