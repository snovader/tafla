package io.github.snovader.tafla.benchmarks.jmh;

import io.github.snovader.tafla.benchmarks.*;
import io.github.snovader.tafla.benchmarks.codecs.*;
import org.openjdk.jmh.annotations.*;

/**
 * The vector of 100 series, and the vector of 100 series, aligned: tables of an array of eight
 * float64s and a uint8, in a vector whose items follow one another, and in one that pads each
 * item to 8, which only tafla-gen's code encodes. Each is written and read, and the array of its
 * last series and of every series is summed.
 */
@State(Scope.Benchmark)
public class SeriesListBenchmark {
    @Param({SeriesListWorkload.UNALIGNED, SeriesListWorkload.ALIGNED})
    public String vector;

    // The one codec, a parameter so that the results name it as the other benchmarks' do
    @Param({SeriesListWorkload.CODEC})
    public String codec;

    private SeriesListInput input;
    private SeriesListWorkload workload;
    private byte[] bytes;

    @Setup
    public void setUp() {
        input = Workloads.seriesListInput(Workloads.LIST_ITEMS);
        workload = SeriesListWorkload.named(vector);
        bytes = Codecs.serializeChecked(workload, input);

        var series = input.series();
        double every = 0;
        for (var item : series) {
            every += sum(item.values());
        }
        checkSum("the last series", workload.sumLastItem(bytes), sum(series.getLast().values()));
        checkSum("every series", workload.sumEveryItem(bytes), every);
    }

    @Benchmark
    public byte[] serialize() {
        return workload.serialize(input);
    }

    @Benchmark
    public SeriesListInput deserialize() {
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

    private static double sum(double[] values) {
        double sum = 0;
        for (var value : values) {
            sum += value;
        }

        return sum;
    }

    /** Checks the sum by its bits, so that a broken read isn't timed */
    private void checkSum(String items, double actual, double expected) {
        if (Double.doubleToRawLongBits(actual) != Double.doubleToRawLongBits(expected)) {
            throw new IllegalStateException(
                String.format("The %s vector's %s summed as %s rather than %s", vector, items, actual, expected)
            );
        }
    }
}
