package io.github.snovader.tafla.benchmarks.codecs;

import io.github.snovader.tafla.benchmarks.*;
import io.github.snovader.tafla.benchmarks.generated.tafla.NarrowItem;
import io.github.snovader.tafla.benchmarks.generated.tafla.NarrowItemList;
import io.github.snovader.tafla.benchmarks.generated.tafla.NarrowPair;

import java.util.ArrayList;
import java.util.Arrays;

/**
 * The vector of 100 nested tables, narrow offsets: the items of the vector of nested tables in
 * tables of uint8 offsets, in a table of uint16 offsets, written and read by the code that
 * tafla-gen generates from {@code NarrowItemList} in the repository's {@code
 * benchmarks/schemas/workloads.tafla}. Only tafla-gen's code encodes it, as its codec encodes the
 * vector with the default offsets, so that the two compare.
 *
 * <p>An item's offset type differs from that of the table that holds it, so each is read by a
 * reader that its end bounds, where the items with the default offsets are read in place.</p>
 */
public final class NarrowListWorkload implements Workload<ListInput> {
    /** The name of the code that encodes the workload, tafla-gen's */
    public static final String CODEC = "tafla-gen";

    @Override
    public byte[] serialize(ListInput input) {
        var items = input.items();
        var fields = new ArrayList<NarrowItem.Fields>(items.size());
        for (var item : items) {
            fields.add(new NarrowItem.Fields(item.value(), new NarrowPair.Fields(item.first(), item.second())));
        }

        return NarrowItemList.serialize(new NarrowItemList.Fields(fields));
    }

    @Override
    public ListInput deserialize(byte[] bytes) {
        var tables = new NarrowItemList(bytes).items();

        // Iterated, which reads each item's end once, where get(i) reads two
        var items = new ItemInput[tables.size()];
        var i = 0;
        for (var item : tables) {
            var pair = item.pair();
            items[i++] = new ItemInput(item.value(), pair.first(), pair.second());
        }

        return new ListInput(Arrays.asList(items));
    }

    /**
     * {@return the sum of the last item's three float32s as doubles}, as {@link ItemAccess} sums
     * the last item of the vector with the default offsets, without reading the other items
     */
    public double sumLastItem(byte[] bytes) {
        var items = new NarrowItemList(bytes).items();
        var item = items.get(items.size() - 1);
        var pair = item.pair();

        return (double) item.value() + pair.first() + pair.second();
    }

    /** {@return the sum of every item's three float32s as doubles, in order} */
    public double sumEveryItem(byte[] bytes) {
        double sum = 0;
        for (var item : new NarrowItemList(bytes).items()) {
            var pair = item.pair();
            sum += (double) item.value() + pair.first() + pair.second();
        }

        return sum;
    }
}
