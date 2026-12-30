package io.github.snovader.tafla.benchmarks.codecs;

import io.github.snovader.tafla.benchmarks.*;
import io.github.snovader.tafla.benchmarks.generated.tafla.AlignedSeriesList;
import io.github.snovader.tafla.benchmarks.generated.tafla.Series;
import io.github.snovader.tafla.benchmarks.generated.tafla.SeriesList;
import io.github.snovader.tafla.benchmarks.generated.tafla.SeriesVector;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * The vector of 100 series, and the same vector aligned: tables of an array of eight float64s and
 * a uint8, 81 bytes each, written and read by the code that tafla-gen generates from
 * {@code SeriesList} and {@code AlignedSeriesList} in the repository's {@code
 * benchmarks/schemas/workloads.tafla}. Only tafla-gen's code encodes them.
 *
 * <p>The two differ in the schema alone: the items of {@code SeriesList} follow one another, so
 * most of their arrays lie unaligned in the message, and the vector of {@code AlignedSeriesList}
 * is {@code (aligned)}, which pads each item to 8, so that every array lies aligned. Each is
 * written and read by the same calls here. Java reads an array as a copy, or as a view, wherever
 * it lies, so the padding costs it bytes to write and gives its reads nothing: the rows show that
 * cost, beside the reads that the padding is for in the languages whose typed arrays need it.</p>
 */
public abstract sealed class SeriesListWorkload implements Workload<SeriesListInput> {
    /** The name of the code that encodes the workloads, tafla-gen's */
    public static final String CODEC = "tafla-gen";

    /** The vector whose items follow one another */
    public static final String UNALIGNED = "unaligned";
    /** The vector whose items are each padded to 8 */
    public static final String ALIGNED = "aligned";

    private SeriesListWorkload() {}

    /**
     * {@return the workload of the vector named {@link #UNALIGNED} or {@link #ALIGNED}}
     *
     * @throws IllegalArgumentException if the name is neither
     */
    public static SeriesListWorkload named(String vector) {
        return switch (vector) {
            case UNALIGNED -> new Unaligned();
            case ALIGNED -> new Aligned();
            default -> throw new IllegalArgumentException("No vector of series is named " + vector);
        };
    }

    /** {@return the message of the series, as the generated code of its vector writes it} */
    abstract byte[] write(List<Series.Fields> series);

    /** {@return the view of the message's series, from the generated getter of its vector} */
    abstract SeriesVector read(byte[] bytes);

    @Override
    public final byte[] serialize(SeriesListInput input) {
        var series = input.series();
        var fields = new ArrayList<Series.Fields>(series.size());
        for (var item : series) {
            fields.add(new Series.Fields(item.values(), item.id()));
        }

        return write(fields);
    }

    @Override
    public final SeriesListInput deserialize(byte[] bytes) {
        var tables = read(bytes);

        // Iterated, which reads each item's end once, where get(i) reads two
        var series = new SeriesInput[tables.size()];
        var i = 0;
        for (var item : tables) {
            series[i++] = new SeriesInput(item.values(), item.id());
        }

        return new SeriesListInput(Arrays.asList(series));
    }

    /**
     * {@return the sum of the last series' array}, read with its getter as a {@code double[]},
     * without reading the other series
     */
    public final double sumLastItem(byte[] bytes) {
        var series = read(bytes);

        return sum(series.get(series.size() - 1).values());
    }

    /** {@return the sum of every series' array, each read with its getter, in order} */
    public final double sumEveryItem(byte[] bytes) {
        double sum = 0;
        for (var item : read(bytes)) {
            sum += sum(item.values());
        }

        return sum;
    }

    private static double sum(double[] values) {
        double sum = 0;
        for (var value : values) {
            sum += value;
        }

        return sum;
    }

    private static final class Unaligned extends SeriesListWorkload {
        @Override
        byte[] write(List<Series.Fields> series) {
            return SeriesList.serialize(new SeriesList.Fields(series));
        }

        @Override
        SeriesVector read(byte[] bytes) {
            return new SeriesList(bytes).series();
        }
    }

    private static final class Aligned extends SeriesListWorkload {
        @Override
        byte[] write(List<Series.Fields> series) {
            return AlignedSeriesList.serialize(new AlignedSeriesList.Fields(series));
        }

        @Override
        SeriesVector read(byte[] bytes) {
            return new AlignedSeriesList(bytes).series();
        }
    }
}
