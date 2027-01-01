package io.github.snovader.tafla.benchmarks;

import org.jspecify.annotations.*;

import java.util.*;

/**
 * A series: a table of an array of float64s and a uint8 after it, which makes the table's length
 * odd.
 *
 * <p>Series are equal when their arrays hold the same values, compared by their bits as
 * {@link Arrays#equals(double[], double[])} compares them, and their ids are equal.</p>
 */
// The values are an array because the codec reads and writes them as one, and equals() and
// hashCode() compare its elements
@SuppressWarnings("ArrayRecordComponent")
public record SeriesInput(double[] values, short id) {
    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof SeriesInput series && id == series.id && Arrays.equals(values, series.values);
    }

    @Override
    public int hashCode() {
        return 31 * Arrays.hashCode(values) + id;
    }

    @Override
    public String toString() {
        return String.format("SeriesInput[values=%s, id=%d]", Arrays.toString(values), id);
    }
}
