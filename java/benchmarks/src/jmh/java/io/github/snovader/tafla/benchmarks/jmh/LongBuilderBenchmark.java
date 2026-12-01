package io.github.snovader.tafla.benchmarks.jmh;

import io.github.snovader.tafla.benchmarks.codecs.*;
import org.openjdk.jmh.annotations.*;

import java.util.function.*;

/**
 * The longest of the tables of {@link BuilderBenchmark}, the vector of 100,000 tables, apart so
 * that the quick run can leave it out
 */
@State(Scope.Benchmark)
public class LongBuilderBenchmark {
    /** The one codec, which the {@code jmh} task's tables of results need */
    @Param({"tafla"})
    public String codec;

    @Param({
        "vector of 100000 builders of a uint32",
        "vector of 100000 tables of a uint32 in place"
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
