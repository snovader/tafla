"""Checks that every codec reads back exactly what it wrote for every workload,
so that the benchmarks can't time a codec that skips or corrupts part of the
work"""

import os
import subprocess
import sys
import unittest
from collections.abc import Buffer
from dataclasses import replace
from pathlib import Path
from typing import Any, cast, override

from tafla import TableReader
from tafla_benchmarks.check import (
    RoundTripError,
    comparable,
    serialize_checked,
    serialize_like,
)
from tafla_benchmarks.codecs import (
    ALIGNED_SERIES_LIST,
    CODECS,
    IMPLEMENTATION_VARIABLE,
    MSGPACK,
    MSGPACK_PURE,
    NARROW_LIST,
    PROTOBUF,
    PROTOBUF_NAMES,
    SERIES_LIST,
    TAFLA,
    TAFLA_GEN,
    Codec,
    Workload,
    samples,
)
from tafla_benchmarks.codecs.tafla import DOCUMENT_FROM_BUILDERS, LIST_FROM_BUILDERS
from tafla_benchmarks.item_access import (
    ACCESSES,
    ItemBytes,
    every_narrow_table_of_getter,
    last_narrow_table_of_getter,
    sum_item,
    write_items,
    write_narrow_items,
)
from tafla_benchmarks.suite import (
    ALIGNED_SERIES_VECTOR,
    NARROW_VECTOR,
    NESTED_WRITERS,
    SERIES_VECTOR,
    Call,
    expected_series_sum,
    groups,
    selected_groups,
)
from tafla_benchmarks.workloads import (
    DOCUMENT_ROWS,
    LIST_ITEMS,
    RECORD,
    SAMPLE,
    DocumentInput,
    ListInput,
    SampleInput,
    document_input,
    document_lists,
    list_input,
    series_list_input,
)


class TestRoundTrips(unittest.TestCase):
    documents: list[DocumentInput]

    @classmethod
    @override
    def setUpClass(cls) -> None:
        cls.documents = [document_input(rows) for rows in DOCUMENT_ROWS]

    def assert_reads_back[I](self, workload: Workload[I, Any], input: I) -> None:
        data = workload.serialize(input)

        self.assertEqual(comparable(workload.deserialize(data)), comparable(input))
        # The check that each benchmark runs before timing
        self.assertEqual(bytes(serialize_checked(workload, input)), bytes(data))

    def test_reads_back_the_record(self) -> None:
        for codec in CODECS:
            with self.subTest(codec.name):
                self.assert_reads_back(codec.record, RECORD)

    def test_reads_back_documents_of_arrays_and_of_lists(self) -> None:
        for codec in CODECS:
            for document in self.documents:
                for input in (document, document_lists(document)):
                    columns = type(input.a).__name__
                    with self.subTest(codec.name, rows=len(input.a), columns=columns):
                        self.assert_reads_back(codec.document, input)

    def test_sums_a_document_column_in_order(self) -> None:
        for codec in CODECS:
            for document in self.documents:
                with self.subTest(codec.name, rows=len(document.a)):
                    expected = 0.0
                    for value in document.a:
                        expected += value

                    data = codec.document.serialize(document)
                    self.assertEqual(codec.document.sum_a(data), expected)

    def test_reads_back_the_vector_of_nested_tables(self) -> None:
        vector = list_input(LIST_ITEMS)
        for codec in CODECS:
            with self.subTest(codec.name):
                self.assert_reads_back(codec.list, vector)

    def test_reads_back_the_vector_of_nested_tables_with_narrow_offsets(self) -> None:
        vector = list_input(LIST_ITEMS)

        self.assert_reads_back(NARROW_LIST, vector)
        # A uint16 and 4 uint8s for each item's end and offsets, rather than
        # 5 uint32s, and 2 uint16s rather than uint32s for the vector
        default = bytes(TAFLA_GEN.list.serialize(vector))
        narrow = bytes(NARROW_LIST.serialize(vector))
        self.assertEqual(
            len(default) - len(narrow), LIST_ITEMS * (5 * 4 - 2 - 4) + 2 * (4 - 2)
        )
        self.assertEqual(bytes(write_narrow_items(vector)), narrow)

    def test_reads_the_items_of_the_vector_with_narrow_offsets(self) -> None:
        input = list_input(LIST_ITEMS)
        data = write_narrow_items(input)
        every = 0.0
        for item in input.items:
            every += sum_item(item)

        self.assertEqual(last_narrow_table_of_getter(data), sum_item(input.items[-1]))
        self.assertEqual(every_narrow_table_of_getter(data), every)

    def test_times_the_vector_with_narrow_offsets_with_generated_code_alone(
        self,
    ) -> None:
        """Beside the groups of the vector of the default offsets, under the
        TypeScript comparison's name, after the check of each variant"""
        names = [group.name for group in groups()]
        narrow = selected_groups(group=", narrow offsets")
        vector = f"vector of {LIST_ITEMS} nested tables"

        self.assertEqual(NARROW_VECTOR, f"{vector}, narrow offsets")
        self.assertEqual(
            [group.name for group in narrow],
            [
                f"{NARROW_VECTOR}: serialize",
                f"{NARROW_VECTOR}: deserialize",
                f"{NARROW_VECTOR}: read the last item",
                f"{NARROW_VECTOR}: sum every item",
            ],
        )
        self.assertEqual(
            names.index(f"{NARROW_VECTOR}: serialize"),
            names.index(f"{vector}: deserialize") + 1,
        )
        for group in narrow:
            with self.subTest(group.name):
                (variant,) = group.variants
                call = variant.prepare()

                self.assertEqual(variant.codec, TAFLA_GEN.name)
                self.assertIsNotNone(call.operation(call.argument))

    def test_reads_back_the_vectors_of_series_and_sums_their_arrays(self) -> None:
        input = series_list_input(LIST_ITEMS)
        # Each series is two offsets, the array's count after its padding,
        # eight float64s and the id: 81 bytes after the vector's end of it,
        # and 88 with the zeros that pad the next one
        lengths = {SERIES_VECTOR: 8_508, ALIGNED_SERIES_VECTOR: 9_201}

        for name, workload in (
            (SERIES_VECTOR, SERIES_LIST),
            (ALIGNED_SERIES_VECTOR, ALIGNED_SERIES_LIST),
        ):
            with self.subTest(name):
                self.assert_reads_back(workload, input)

                data = workload.serialize(input)
                self.assertEqual(memoryview(data).nbytes, lengths[name])
                self.assertEqual(workload.sum_last(data), 1_591.0)
                self.assertEqual(workload.sum_every(data), 79_900.0)

        self.assertEqual(expected_series_sum(input, last=True), 1_591.0)
        self.assertEqual(expected_series_sum(input, last=False), 79_900.0)

    def test_only_the_aligned_vector_starts_every_series_at_a_multiple_of_8(
        self,
    ) -> None:
        input = series_list_input(LIST_ITEMS)

        def misaligned(data: Buffer) -> int:
            reader = TableReader(data)
            offsets = reader.get_vector_offsets(reader.root_offset(0))
            return sum(1 for offset in offsets if offset % 8)

        self.assertEqual(misaligned(ALIGNED_SERIES_LIST.serialize(input)), 0)
        # A series of 81 bytes and its end of 4 move the next by 5 of 8
        self.assertGreater(misaligned(SERIES_LIST.serialize(input)), LIST_ITEMS // 2)

    def test_times_the_vectors_of_series_with_generated_code_alone(self) -> None:
        """After the vector with narrow offsets and before the array of
        structs, under the TypeScript comparison's names, after the check of
        each variant"""
        names = [group.name for group in groups()]
        series = selected_groups(group=r" series")
        expected = [
            f"{vector}: {operation}"
            for vector in (SERIES_VECTOR, ALIGNED_SERIES_VECTOR)
            for operation in (
                "serialize",
                "deserialize",
                "read the last item's array",
                "sum every item's array",
            )
        ]

        self.assertEqual(SERIES_VECTOR, f"vector of {LIST_ITEMS} series")
        self.assertEqual(ALIGNED_SERIES_VECTOR, f"{SERIES_VECTOR}, aligned")
        self.assertEqual([group.name for group in series], expected)

        first = names.index(expected[0])
        self.assertEqual(names[first - 1], f"{NARROW_VECTOR}: deserialize")
        self.assertEqual(names[first : first + len(expected)], expected)
        self.assertEqual(
            names[first + len(expected)], f"array of {LIST_ITEMS} structs: serialize"
        )
        for group in series:
            with self.subTest(group.name):
                (variant,) = group.variants
                call = variant.prepare()

                self.assertEqual(variant.codec, TAFLA_GEN.name)
                self.assertIsNotNone(call.operation(call.argument))

    def test_fails_the_check_of_a_vector_of_series_that_loses_a_value(self) -> None:
        input = series_list_input(LIST_ITEMS)

        def deserialize_without_last_id(data: Buffer) -> Any:
            read = SERIES_LIST.deserialize(data)
            read.series[-1].id = 0
            return read

        lossy = replace(SERIES_LIST, deserialize=deserialize_without_last_id)
        with self.assertRaisesRegex(RoundTripError, "didn't read back series of"):
            serialize_checked(lossy, input)

    def test_reads_back_the_array_of_structs(self) -> None:
        vector = list_input(LIST_ITEMS)
        for codec in CODECS:
            with self.subTest(codec.name):
                self.assert_reads_back(codec.structs, vector)

    def test_reads_back_the_fixed_size_record(self) -> None:
        for name, workload in samples().items():
            with self.subTest(name):
                self.assert_reads_back(workload, SAMPLE)

    def assert_writes_the_same_bytes(self, codec: Codec, reference: Codec) -> None:
        vector = list_input(LIST_ITEMS)
        documents = [
            input
            for document in self.documents
            for input in (document, document_lists(document))
        ]
        cases: list[tuple[str, Workload[Any, Any], Workload[Any, Any], object]] = [
            ("record", codec.record, reference.record, RECORD),
            *(
                ("document", codec.document, reference.document, document)
                for document in documents
            ),
            ("vector", codec.list, reference.list, vector),
            ("structs", codec.structs, reference.structs, vector),
            ("sample", codec.sample, reference.sample, SAMPLE),
        ]

        for name, workload, expected, input in cases:
            with self.subTest(name):
                self.assertEqual(
                    bytes(workload.serialize(input)), bytes(expected.serialize(input))
                )

    def test_generated_code_writes_the_builders_tables(self) -> None:
        self.assert_writes_the_same_bytes(TAFLA_GEN, TAFLA)

    def test_pure_msgpack_packs_the_c_extensions_bytes(self) -> None:
        self.assert_writes_the_same_bytes(MSGPACK_PURE, MSGPACK)

    def test_names_protobuf_after_the_implementation_selected(self) -> None:
        """When the variable is set, as it is in the process of the pure-Python
        round trips, the codec is named after the implementation it selects"""
        selected = os.environ.get(IMPLEMENTATION_VARIABLE)
        if selected is None:
            self.skipTest(f"{IMPLEMENTATION_VARIABLE} isn't set")

        self.assertEqual(PROTOBUF.name, PROTOBUF_NAMES[selected])

    def test_every_access_reads_the_items_of_tafla_and_tafla_gen(self) -> None:
        input = list_input(LIST_ITEMS)
        last = sum_item(input.items[-1])
        every = 0.0
        for item in input.items:
            every += sum_item(item)

        for data in (write_items(input), _items_by_tafla(input)):
            for access in ACCESSES:
                with self.subTest(access.name):
                    self.assertEqual(access.last_table(data.tables), last)
                    self.assertEqual(access.every_table(data.tables), every)
                    self.assertEqual(access.last_struct(data.structs), last)
                    self.assertEqual(access.every_struct(data.structs), every)

    def test_appends_the_nested_writes_in_every_way(self) -> None:
        names = [group.name for group in groups()]

        self.assertEqual(
            names[-3:],
            [
                "nested writes: document of 100 rows",
                "nested writes: document of 100,000 rows",
                "nested writes: vector of 100 nested tables",
            ],
        )
        for group in groups()[-3:]:
            with self.subTest(group.name):
                codecs = tuple(variant.codec for variant in group.variants)
                self.assertEqual(codecs, NESTED_WRITERS)

    def test_writes_the_codecs_bytes_from_separate_builders(self) -> None:
        cases: list[tuple[Workload[Any, Any], Workload[Any, Any], Any]] = [
            *((DOCUMENT_FROM_BUILDERS, TAFLA.document, d) for d in self.documents),
            (LIST_FROM_BUILDERS, TAFLA.list, list_input(LIST_ITEMS)),
        ]

        for workload, reference, input in cases:
            with self.subTest(type(input).__name__):
                self.assert_reads_back(workload, input)
                self.assertEqual(
                    bytes(workload.serialize(input)), bytes(reference.serialize(input))
                )

    def test_times_the_nested_writes_after_checking_their_bytes(self) -> None:
        """Each variant checks its bytes as it's prepared, and then times a
        write of the same bytes"""
        for group in selected_groups(group="^nested writes"):
            written = [_timed_bytes(variant.prepare()) for variant in group.variants]

            with self.subTest(group.name):
                self.assertEqual(written, [written[0]] * len(written))

    def test_fails_the_check_of_builders_that_write_other_bytes(self) -> None:
        vector = list_input(LIST_ITEMS)
        padded = Workload(_serialize_list_padded, TAFLA.list.deserialize)

        with self.assertRaisesRegex(
            RoundTripError, "didn't write the reference's bytes"
        ):
            serialize_like(padded, TAFLA.list, vector)

    def test_fails_the_check_of_a_codec_that_loses_signed_zero(self) -> None:
        input = SampleInput(key=1, a=-0.0, b=1.0)
        lossy = Workload(_serialize_nothing, _deserialize_positive_zero)

        with self.assertRaisesRegex(RoundTripError, "didn't read back a of"):
            serialize_checked(lossy, input)

    def test_compares_columns_by_their_bits(self) -> None:
        document = document_input(DOCUMENT_ROWS[0])
        signed = replace(document, a=[-0.0, *document.a[1:]])
        unsigned = replace(document, a=[0.0, *document.a[1:]])

        self.assertNotEqual(comparable(signed), comparable(unsigned))


class TestPureProtobuf(unittest.TestCase):
    """protobuf reads the variable that selects its implementation when a
    process first imports it, so its pure-Python implementation's round trips
    run in a process of their own"""

    @unittest.skipIf(
        PROTOBUF.name == PROTOBUF_NAMES["python"],
        "this process runs protobuf's pure-Python implementation",
    )
    def test_round_trips_pass_in_pure_python(self) -> None:
        tests = Path(__file__).resolve().parent
        command = [
            sys.executable,
            *("-m", "unittest", "discover"),
            *("-s", str(tests), "-t", str(tests.parent), "-p", Path(__file__).name),
        ]
        environment = os.environ | {IMPLEMENTATION_VARIABLE: "python"}

        result = subprocess.run(
            command, env=environment, capture_output=True, text=True, check=False
        )

        self.assertEqual(result.returncode, 0, result.stderr)


def _items_by_tafla(input: ListInput) -> ItemBytes:
    """The list as the tafla codec writes it, by hand"""
    return ItemBytes(TAFLA.list.serialize(input), TAFLA.structs.serialize(input))


def _timed_bytes(call: Call[Any]) -> bytes:
    return bytes(cast("Buffer", call.operation(call.argument)))


def _serialize_list_padded(input: ListInput) -> Buffer:
    """The list's bytes and a byte more, which a reader reads as the list"""
    return bytes(TAFLA.list.serialize(input)) + b"\0"


def _serialize_nothing(sample: SampleInput) -> Buffer:
    return b""


def _deserialize_positive_zero(data: Buffer) -> SampleInput:
    return SampleInput(key=1, a=0.0, b=1.0)


if __name__ == "__main__":
    unittest.main()
