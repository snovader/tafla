package io.github.snovader.tafla.benchmarks.jmh;

import io.github.snovader.tafla.benchmarks.codecs.*;
import org.openjdk.jmh.annotations.*;

import java.util.function.*;

/**
 * Tables of {@link BuilderShapes}, written by tafla's {@code TableBuilder} alone, to compare one
 * version of it with another
 */
@State(Scope.Benchmark)
public class BuilderBenchmark {
    /** The one codec, tafla's {@code TableBuilder}, which the task's table of results needs */
    @Param({"tafla"})
    public String codec;

    @Param({
        "1 int8[100]",
        "4 int8[100]",
        "8 int8[255]",
        "8 int8[256]",
        "1000 int8[255]",
        "10 float64[16]",
        "5 float64[100]",
        "33 float64[100]",
        "mixed",
        "nested builder",
        "chain of builders",
        "padded chain in place of 10",
        "padded chain in place of 100",
        "padded chain in place",
        "document of 100 rows from builders",
        "document of 100 rows from bytes",
        "padded document of 100 rows",
        "document of 100000 rows from builders",
        "document of 100000 rows from bytes",
        "padded document of 100000 rows",
        "vector of 100 tables from builders",
        "vector of 100 tables from bytes",
        "vector of 100000 builders of 4 uint32",
        "chain of 10 builders of a string",
        "chain of 100 builders of a string",
        "chain of 1000 builders of a string",
        "tree of depth 4 and fanout 10",
        "tree of depth 12 and fanout 2",
        "vector of 5000 builders of a string",
        "vector of 1000 builders of 32 bytes",
        "vector of 1000 builders of 64 bytes",
        "vector of 1000 builders of 128 bytes",
        "vector of 1000 builders of 256 bytes",
        "vector of 1000 builders of 512 bytes"
    })
    public String shape;

    private Supplier<byte[]> build;

    @Setup
    public void setUp() {
        var shape = BuilderShapes.named(this.shape);
        BuilderShapes.buildChecked(this.shape, shape);
        build = shape.build();
    }

    @Benchmark
    public byte[] build() {
        return build.get();
    }
}
