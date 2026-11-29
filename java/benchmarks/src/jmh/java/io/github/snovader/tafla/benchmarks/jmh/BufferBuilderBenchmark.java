package io.github.snovader.tafla.benchmarks.jmh;

import io.github.snovader.tafla.benchmarks.codecs.*;
import org.openjdk.jmh.annotations.*;

import java.util.function.*;

/**
 * Tables of {@link BufferBuilderShapes}, written with what tafla's {@code TableBuilder} offers
 * beyond {@link BuilderBenchmark}'s calls, to compare with the same tables of that benchmark, or
 * of the workloads, written by a builder that lacks them
 */
@State(Scope.Benchmark)
public class BufferBuilderBenchmark {
    /** The one codec, tafla's {@code TableBuilder}, which the task's table of results needs */
    @Param({"tafla"})
    public String codec;

    @Param({
        "record view",
        "reused record",
        "document of 100 rows view",
        "reused document of 100 rows",
        "document of 100 rows with capacity",
        "declared padded document of 100 rows",
        "document of 100 rows from builders view",
        "document of 100000 rows view",
        "reused document of 100000 rows",
        "document of 100000 rows with capacity",
        "declared padded document of 100000 rows",
        "document of 100000 rows from builders view",
        "reused vector of 100 tables",
        "reused 4 int8[100]",
        "reused 5 float64[100]",
        "reused nested builder",
        "reused table in place",
        "declared padded chain in place of 10",
        "declared padded chain in place of 100",
        "declared padded chain in place"
    })
    public String shape;

    private Supplier<Object> build;

    @Setup
    public void setUp() {
        var shape = BufferBuilderShapes.named(this.shape);
        BufferBuilderShapes.buildChecked(this.shape, shape);
        build = shape.build();
    }

    @Benchmark
    public Object build() {
        return build.get();
    }
}
