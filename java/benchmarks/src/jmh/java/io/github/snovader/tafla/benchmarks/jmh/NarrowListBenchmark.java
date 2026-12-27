package io.github.snovader.tafla.benchmarks.jmh;

import io.github.snovader.tafla.benchmarks.*;
import io.github.snovader.tafla.benchmarks.codecs.*;
import org.openjdk.jmh.annotations.*;

/**
 * The vector of 100 nested tables, narrow offsets: the items of {@link ListBenchmark} in tables of
 * uint8 offsets, in a table of uint16 offsets, which only tafla-gen's code encodes. It's written
 * and read as {@link ListBenchmark} times the vector with the default offsets, and its last item
 * and every item are summed as {@link ItemAccessBenchmark} sums that vector's.
 */
@State(Scope.Benchmark)
public class NarrowListBenchmark {
    // The one codec, a parameter so that the results name it as the other benchmarks' do
    @Param({NarrowListWorkload.CODEC})
    public String codec;

    private ListInput input;
    private NarrowListWorkload workload;
    private byte[] bytes;

    @Setup
    public void setUp() {
        input = Workloads.listInput(Workloads.LIST_ITEMS);
        workload = new NarrowListWorkload();
        bytes = Codecs.serializeChecked(workload, input);

        var items = input.items();
        double every = 0;
        for (var item : items) {
            every += ItemAccesses.sum(item);
        }
        checkSum("the last item", workload.sumLastItem(bytes), ItemAccesses.sum(items.getLast()));
        checkSum("every item", workload.sumEveryItem(bytes), every);
    }

    @Benchmark
    public byte[] serialize() {
        return workload.serialize(input);
    }

    @Benchmark
    public ListInput deserialize() {
        return workload.deserialize(bytes);
    }

    @Benchmark
    public double lastItem() {
        return workload.sumLastItem(bytes);
    }

    @Benchmark
    public double everyItem() {
        return workload.sumEveryItem(bytes);
    }

    /** Checks the sum by its bits, so that a broken read isn't timed */
    private static void checkSum(String items, double actual, double expected) {
        if (Double.doubleToRawLongBits(actual) != Double.doubleToRawLongBits(expected)) {
            throw new IllegalStateException(
                String.format("The narrow vector's %s summed as %s rather than %s", items, actual, expected)
            );
        }
    }
}
