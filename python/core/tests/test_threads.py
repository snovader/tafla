"""Use from several threads at once, which free-threaded Python runs in
parallel: threads share a reader, and a writer or builder, which one thread
at a time may use, rejects another's call rather than racing it"""

import _thread
import sys
import threading
import time
import unittest
from array import array
from collections.abc import Callable
from typing import Any, override

import tafla
from tafla import StringVector, TableBuilder, TableLayout, TableReader, TableWriter

THREADS = 8

# CPython's free-threaded builds, 3.14 and 3.15 at least, release a memoryview
# that threads slice at once, whose slices then raise ValueError, "operation
# forbidden on released memoryview object": python/cpython#127716
FREE_THREADED_MEMORYVIEWS = not sys._is_gil_enabled()
MEMORYVIEW_RACE = (
    "which CPython's free-threaded builds, 3.14 and 3.15 at least, release when "
    "threads slice it at once: https://github.com/python/cpython/issues/127716"
)


def run_together(work: Callable[[], object]) -> list[BaseException]:
    """Runs ``work`` in each of several threads, started together, and
    returns what they raised"""
    barrier = threading.Barrier(THREADS)
    raised: list[BaseException] = []

    def run() -> None:
        barrier.wait()
        try:
            work()
        except BaseException as error:  # noqa: BLE001
            raised.append(error)

    threads = [threading.Thread(target=run) for _ in range(THREADS)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    return raised


def shared_reader() -> TableReader:
    layout = TableLayout(sized=True, version=1)
    builder = TableBuilder(3, layout)
    builder.set_float64(59.3293)
    builder.set_string("Europe/Stockholm")
    builder.set_float32_array(array("f", range(1000)))
    return TableReader(builder.bytes(), layout)


class TestThreads(unittest.TestCase):
    def test_reads_the_same_values_from_a_reader_that_threads_share(self) -> None:
        reader = shared_reader()

        def read() -> None:
            for _ in range(2000):
                assert reader.get_float64(reader.root_offset(0)) == 59.3293

        self.assertEqual(run_together(read), [])

    @unittest.skipIf(
        FREE_THREADED_MEMORYVIEWS and tafla.IMPLEMENTATION == "python",
        "the pure-Python reader slices a string's bytes from the buffer's "
        f"memoryview, {MEMORYVIEW_RACE}",
    )
    def test_reads_the_same_strings_from_a_reader_that_threads_share(self) -> None:
        reader = shared_reader()

        def read() -> None:
            for _ in range(2000):
                assert reader.get_string(reader.root_offset(1)) == "Europe/Stockholm"

        self.assertEqual(run_together(read), [])

    @unittest.skipIf(
        FREE_THREADED_MEMORYVIEWS and tafla.IMPLEMENTATION == "python",
        "the pure-Python reader slices the strings' bytes from the buffer's "
        f"memoryview, {MEMORYVIEW_RACE}",
    )
    def test_reads_the_same_vectors_of_strings_from_a_reader_that_threads_share(
        self,
    ) -> None:
        strings = ["Stockholm", "Zürich", "東京", "a" * 40]
        builder = TableBuilder(1)
        builder.set_string_vector(strings)
        reader = TableReader(builder.bytes())
        vector = StringVector(reader, reader.root_offset(0))

        def read() -> None:
            for _ in range(500):
                assert vector.tolist() == strings
                assert vector[2] == "東京"

        self.assertEqual(run_together(read), [])

    @unittest.skipIf(
        FREE_THREADED_MEMORYVIEWS,
        f"each reader slices an array from the buffer's memoryview, {MEMORYVIEW_RACE}",
    )
    def test_reads_the_same_arrays_from_a_reader_that_threads_share(self) -> None:
        reader = shared_reader()

        def read() -> None:
            for _ in range(2000):
                assert reader.get_float32_array(reader.root_offset(2))[999] == 999

        self.assertEqual(run_together(read), [])

    @unittest.skipIf(
        tafla.IMPLEMENTATION == "python",
        "a pure-Python writer used by threads at once writes undefined bytes",
    )
    def test_rejects_a_call_to_a_writer_that_another_thread_is_using(self) -> None:
        """Each call borrows the writer, and another thread's call meanwhile
        raises RuntimeError; with the GIL, calls don't overlap"""
        writer = TableWriter(1)
        values = array("d", range(10_000))

        def write() -> None:
            for _ in range(50):
                try:
                    writer.start_table(1)
                    writer.set_float64_array(0, values)
                except RuntimeError:
                    pass

        self.assertEqual(run_together(write), [])
        self.assertGreater(len(writer.bytes()), 0)

    @unittest.skipIf(
        tafla.IMPLEMENTATION == "python",
        "a pure-Python builder used by threads at once writes undefined bytes",
    )
    def test_rejects_a_call_to_a_builder_that_another_thread_is_using(self) -> None:
        """Each call borrows the builder, and another thread's call meanwhile
        raises RuntimeError, so every field that a call set reads back whole;
        with the GIL, calls don't overlap"""
        fields = THREADS * 50
        builder = TableBuilder(fields)
        values = array("d", range(10_000))
        set_fields: list[None] = []

        def write() -> None:
            for _ in range(50):
                try:
                    builder.set_float64_array(values)
                    set_fields.append(None)
                except RuntimeError:
                    pass

        self.assertEqual(run_together(write), [])
        for _ in range(fields - len(set_fields)):
            builder.set_uint8(0)

        buffer = builder.finalize()
        for index in range(len(set_fields)):
            written = buffer.get_float64_array(buffer.root_offset(index))
            self.assertEqual(written[-1], 9999)

    def test_nests_a_builder_that_threads_share_whole_in_each_table(self) -> None:
        """A complete builder that threads nest at once, long enough for each
        table to keep it, is written whole in each, without a RuntimeError
        for the threads that take it at once"""
        shared = TableBuilder(1)
        shared.set_float64_array(array("d", range(4000)))
        written: list[bytes] = []

        def nest() -> None:
            for _ in range(50):
                builder = TableBuilder(2)
                builder.set_table(shared)
                builder.set_vector([shared, shared])
                written.append(builder.to_bytes())

        self.assertEqual(run_together(nest), [])
        expected = TableBuilder(2)
        expected.set_table(shared.to_bytes(), 8)
        expected.set_vector([shared.to_bytes()] * 2)
        self.assertEqual(set(written), {expected.to_bytes()})

    @unittest.skipIf(
        tafla.IMPLEMENTATION == "python",
        "a pure-Python builder used by threads at once writes undefined bytes",
    )
    def test_ends_a_nested_table_once_another_threads_call_lets_go_of_the_builder(
        self,
    ) -> None:
        """A fill that returns while another thread's call holds the builder:
        the in-place setter waits for that call to end, rather than raising
        RuntimeError and leaving the builder in the nested table's state. The
        other call holds the builder while array() reads a list's items,
        which can take any time, with the GIL released or without one."""
        builder = TableBuilder(2)
        inside = threading.Event()

        class Slow(list[float]):
            """A list that array() reads item by item, through
            __getitem__(), which takes a while"""

            @override
            def __getitem__(self, index: Any) -> Any:
                inside.set()
                time.sleep(0.2)
                return super().__getitem__(index)

        raised: list[BaseException] = []

        def set_array() -> None:
            try:
                builder.set_float64_array(Slow([1.5]))
            except BaseException as error:  # noqa: BLE001
                raised.append(error)

        other = threading.Thread(target=set_array)

        def fill(table: TableBuilder) -> None:
            # The other thread's array is this table's second field
            table.set_float32(0.5)
            other.start()
            inside.wait()

        builder.set_table_in_place(fill, fields=2)
        other.join()
        builder.set_uint8(7)

        buffer = builder.finalize()
        table = buffer.root_offset(0)
        self.assertEqual(raised, [])
        self.assertEqual(buffer.get_float32(buffer.field_offset(table, 0)), 0.5)
        array_field = buffer.field_offset(table, 1)
        self.assertEqual(buffer.get_float64_array(array_field).tolist(), [1.5])
        self.assertEqual(buffer.get_uint8(buffer.root_offset(1)), 7)

    @unittest.skipIf(
        tafla.IMPLEMENTATION == "python",
        "a pure-Python builder used by threads at once writes undefined bytes",
    )
    def test_ends_a_block_once_another_threads_call_lets_go_of_the_builder(
        self,
    ) -> None:
        """A table() block that exits while another thread's call holds the
        builder waits for that call to end, as an in-place setter does once
        its fill returns"""
        builder = TableBuilder(2)
        inside = threading.Event()

        class Slow(list[float]):
            @override
            def __getitem__(self, index: Any) -> Any:
                inside.set()
                time.sleep(0.2)
                return super().__getitem__(index)

        raised: list[BaseException] = []

        def set_array() -> None:
            try:
                builder.set_float64_array(Slow([1.5]))
            except BaseException as error:  # noqa: BLE001
                raised.append(error)

        other = threading.Thread(target=set_array)
        with builder.table(2) as table:
            table.set_float32(0.5)
            other.start()
            inside.wait()
        other.join()
        builder.set_uint8(7)

        reader = builder.finalize()
        nested = reader.root_offset(0)
        self.assertEqual(raised, [])
        self.assertEqual(reader.get_float32(reader.field_offset(nested, 0)), 0.5)
        array_field = reader.field_offset(nested, 1)
        self.assertEqual(reader.get_float64_array(array_field).tolist(), [1.5])
        self.assertEqual(reader.get_uint8(reader.root_offset(1)), 7)

    @unittest.skipIf(
        tafla.IMPLEMENTATION == "python",
        "a pure-Python builder used by threads at once writes undefined bytes",
    )
    def test_an_interrupt_while_a_fill_waits_for_another_thread_raises(
        self,
    ) -> None:
        """An interrupt, such as Ctrl-C's, while an in-place setter waits for
        another thread's call raises, rather than wait for a call that may be
        waiting for this thread. The nested table is left unfinished, so
        writing the builder raises, and an in-place setter that it's nested
        in rolls it back and raises RuntimeError once its fill returns."""
        builder = TableBuilder(1)
        inside = threading.Event()
        release = threading.Event()

        class Held(list[float]):
            """A list that array() reads through __getitem__(), which holds
            the builder until it's released"""

            @override
            def __getitem__(self, index: Any) -> Any:
                inside.set()
                release.wait(10)
                return super().__getitem__(index)

        other = threading.Thread(target=lambda: builder.set_float64_array(Held([1.5])))

        def inner(table: TableBuilder) -> None:
            other.start()
            inside.wait()
            threading.Timer(0.2, _thread.interrupt_main).start()

        def outer(table: TableBuilder) -> None:
            with self.assertRaises(KeyboardInterrupt):
                table.set_table_in_place(inner, fields=1)
            release.set()
            other.join()
            with self.assertRaisesRegex(ValueError, "was written while"):
                table.bytes()

        try:
            with self.assertRaisesRegex(RuntimeError, "left unfinished"):
                builder.set_table_in_place(outer, fields=1)
        finally:
            release.set()
            if other.is_alive():
                other.join()

        builder.set_uint8(7)
        expected = TableBuilder(1)
        expected.set_uint8(7)
        self.assertEqual(builder.bytes(), expected.bytes())

    @unittest.skipIf(
        tafla.IMPLEMENTATION == "python" and not sys._is_gil_enabled(),
        "array() reads a list item by item, which another thread changes "
        "between them on a free-threaded build",
    )
    def test_writes_a_list_as_it_is_at_once_while_another_thread_replaces_it(
        self,
    ) -> None:
        """A list's elements are written as they are at one moment, whatever
        another thread does to the list meanwhile: each state of this one
        holds a single value, and a length that the value gives"""
        values = [0.0] * 1000
        stop = threading.Event()

        def replace() -> None:
            count = 0
            while not stop.is_set():
                count += 1
                values[:] = [float(count)] * (1000 + count % 3)

        def write() -> None:
            for _ in range(200):
                writer = TableWriter(1)
                writer.set_float64_array(0, values)
                builder = TableBuilder(1)
                builder.set_float64_array(values)
                for data in (writer.bytes(), builder.bytes()):
                    reader = TableReader(bytes(data))
                    written = reader.get_float64_array(reader.root_offset(0))
                    assert len(set(written)) == 1, "the elements of two states"
                    assert len(written) == 1000 + int(written[0]) % 3, "another length"

        replacer = threading.Thread(target=replace)
        replacer.start()
        try:
            self.assertEqual(run_together(write), [])
        finally:
            stop.set()
            replacer.join()


if __name__ == "__main__":
    unittest.main()
