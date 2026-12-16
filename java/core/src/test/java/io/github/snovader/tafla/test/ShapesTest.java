package io.github.snovader.tafla.test;

import io.github.snovader.tafla.*;
import io.github.snovader.tafla.test.generated.shapes.*;
import net.jqwik.api.*;

import java.time.Duration;
import java.util.Arrays;
import java.util.LinkedList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/**
 * What is particular to the code generated from {@code schemas/shapes.tafla}: a vector written
 * from a list without random access, and its items read in place, where an item's bytes may lead
 * past its end or be corrupt. {@link GeneratedMessagesTest} and {@link GeneratedStructsTest} check
 * its messages and structs as they check every other, and {@link ShapesCasesTest} reads and writes
 * the conformance suite's cases of it.
 */
public class ShapesTest {
    private static final GeneratedMessage ITEM_LIST = GeneratedCode.messageNamed("shapes.ItemList");

    // A LinkedList, without random access, is what these tests write from
    @Property
    @SuppressWarnings("JdkObsolete")
    void an_item_list_is_written_from_a_linked_list_as_from_any_other_list(
        @ForAll("itemLists") ItemList.Fields fields
    ) {
        var linked = new ItemList.Fields(new LinkedList<>(fields.items()));

        assertArrayEquals(ItemList.serialize(fields), ItemList.serialize(linked));
    }

    @Example
    @SuppressWarnings("JdkObsolete")
    void an_item_list_is_written_from_a_long_linked_list_in_time_proportional_to_its_length() {
        // Getting each item by its index would walk the list for each, which
        // would take minutes for these items rather than milliseconds
        var items = new LinkedList<Item.Fields>();
        for (int i = 0; i < 300_000; i++) {
            items.add(new Item.Fields(i, new Pair.Fields(i, -i)));
        }

        var bytes = assertTimeoutPreemptively(
            Duration.ofSeconds(5),
            () -> ItemList.serialize(new ItemList.Fields(items))
        );
        assertEquals(300_000, new ItemList(bytes).items().size());
    }

    // Reading in place

    @Example
    void an_item_is_read_in_place_past_its_end_within_the_bytes_of_its_item_list() {
        var item = new Item.Fields(1.5f, new Pair.Fields(2.5f, 3.5f));
        var bytes = ItemList.serialize(new ItemList.Fields(List.of(item)));
        // The vector at 4 holds its count and the item's end, 36, and then the item at 12: its two
        // offsets, its value at 20 and its Pair at 24. An end of 16 leaves the item only its
        // offsets, which point past it.
        assertArrayEquals(new byte[] {36, 0, 0, 0}, Arrays.copyOfRange(bytes, 8, 12));
        bytes[8] = 16;
        var itemList = new ItemList(bytes);

        assertEquals(List.of(item), itemList.items().stream().map(ShapesTest::readItem).toList());
        assertEquals(item, readItem(itemList.items().get(0)));
    }

    @Example
    void a_corrupted_item_throws_DecodeException_when_its_read_rather_than_from_the_getter() {
        var first = new Item.Fields(1.5f, new Pair.Fields(2.5f, 3.5f));
        var second = new Item.Fields(4.5f, new Pair.Fields(5.5f, 6.5f));
        var bytes = ItemList.serialize(new ItemList.Fields(List.of(first, second)));
        // The second item's end, after the vector's count and the first item's end, past the bytes
        var vector = new TableReader(bytes).rootOffset(0);
        Arrays.fill(bytes, vector + 2 * Integer.BYTES, vector + 3 * Integer.BYTES, (byte) 0x7f);

        var items = new ItemList(bytes).items();

        assertEquals(2, items.size());
        assertEquals(first, readItem(items.get(0)));
        assertThrows(DecodeException.class, () -> items.get(1));

        var iterator = items.iterator();
        assertEquals(first, readItem(iterator.next()));
        assertThrows(DecodeException.class, iterator::next);
    }

    private static Item.Fields readItem(Item item) {
        var pair = item.pair();
        return new Item.Fields(item.value(), new Pair.Fields(pair.first(), pair.second()));
    }

    @Provide
    Arbitrary<ItemList.Fields> itemLists() {
        return ITEM_LIST.fields().map(ItemList.Fields.class::cast);
    }
}
