package io.github.snovader.tafla.benchmarks.jmh;

import io.github.snovader.tafla.benchmarks.codecs.*;
import org.openjdk.jmh.annotations.*;

import java.util.function.*;

/**
 * Tables nested in one another by tafla's {@code TableBuilder} alone, from a builder of each nested
 * table and in place, from {@link BuilderShapes}, whose variants the rows are. The longest of them,
 * the vector of 100,000 tables, is {@link LongBuilderBenchmark}'s.
 */
@State(Scope.Benchmark)
public class BuilderBenchmark {
    /** The one codec, which the {@code jmh} task's tables of results need */
    @Param({"tafla"})
    public String codec;

    @Param({
        "chain of 10 builders",
        "chain of 10 tables in place",
        "chain of 200 builders",
        "chain of 200 tables in place",
        "chain of 400 builders",
        "chain of 400 tables in place",
        "deep tree (depth 12 and fanout 2) of builders",
        "deep tree (depth 12 and fanout 2) in place",
        "wide tree (depth 4 and fanout 10) of builders",
        "wide tree (depth 4 and fanout 10) in place",
        "vector of 5000 builders of a string",
        "vector of 5000 tables of a string in place",
        "vector of 5000 tables of 32 B from builders",
        "vector of 5000 tables of 32 B in place",
        "vector of 1000 tables of 512 B from builders",
        "vector of 1000 tables of 512 B in place",
        "rejected vector of 2000 tables of 1000 B from builders",
        "rejected vector of 2000 tables of 1000 B in place"
    })
    public String table;

    // A field rather than a constant, so that the JIT can't fold the variant into the code
    private Supplier<byte[]> build;

    /**
     * Checks this variant alone, so that the fork's profile holds no other variant. The round-trip
     * test checks that each shape's variants write the same bytes.
     */
    @Setup
    public void setUp() {
        var variant = BuilderShapes.variant(table);
        variant.buildChecked();
        build = variant.build();
    }

    @Benchmark
    public byte[] build() {
        return build.get();
    }
}
