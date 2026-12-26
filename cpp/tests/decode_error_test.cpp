// Readers decode untrusted bytes: any bytes, and valid tables cut short or
// overwritten, read as values or fail with a `DecodeError`, and never crash.
// The examples document the errors.

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <cstddef>
#include <cstdint>
#include <limits>
#include <sstream>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "common/at_byte_offset.hpp"
#include "common/build.hpp"
#include "common/read.hpp"
#include "common/strategy.hpp"

namespace tafla::test {
namespace {

/// Bytes, mostly small, so that offsets, counts and lengths often lie within
/// them, and some 0xff
rc::Gen<std::uint8_t> byte() {
    return rc::gen::weightedOneOf<std::uint8_t>({
        {4, rc::gen::just(std::uint8_t{0})},
        {4, rc::gen::inRange<std::uint8_t>(1, 16)},
        {1, rc::gen::just(std::uint8_t{0xff})},
        {1, rc::gen::arbitrary<std::uint8_t>()},
    });
}

rc::Gen<std::vector<std::uint8_t>> bytes(std::size_t min, std::size_t max) {
    return rc::gen::mapcat(rc::gen::inRange(min, max), [](std::size_t count) {
        return rc::gen::container<std::vector<std::uint8_t>>(count, byte());
    });
}

/// Positions or indexes within small bytes, up to `small`, and up to the
/// largest
rc::Gen<std::size_t> up_to_largest(std::size_t small) {
    return rc::gen::resize(rc::kNominalSize, rc::gen::weightedOneOf<std::size_t>({
                                                 {8, rc::gen::inRange<std::size_t>(0, small)},
                                                 {1, rc::gen::just(SIZE_MAX)},
                                                 {1, rc::gen::arbitrary<std::size_t>()},
                                             }));
}

/// What a read returned, its value or its error, as text to compare between
/// copies of bytes
template <class Read>
std::string result_of(Read read) {
    std::ostringstream text;
    try {
        if constexpr (std::is_same_v<decltype(read()), std::span<const std::uint8_t>>) {
            const auto bytes = read();
            for (auto byte : bytes) {
                text << static_cast<int>(byte) << " ";
            }
        } else {
            text << read();
        }
    } catch (const DecodeError& error) {
        text << "DecodeError: " << error.what();
    } catch (const ReadMismatch& error) {
        text << "ReadMismatch: " << error.what();
    }
    return text.str();
}

/// Strings as text to compare between copies of bytes, each after its length
std::string joined(const std::vector<std::string_view>& strings) {
    std::string text;
    for (const auto string : strings) {
        text += std::to_string(string.size()) + ":" + std::string(string) + " ";
    }
    return text;
}

/// The errors of each read, which must be decode errors of reads that would
/// leave the bytes, or read mismatches other than of finding vector items
struct Errors {
    std::vector<DecodeError> decode;
    std::vector<std::string> mismatches;
};

template <class Read>
void collect(Errors& errors, Read read) {
    try {
        static_cast<void>(read());
    } catch (const DecodeError& error) {
        errors.decode.push_back(error);
    } catch (const ReadMismatch& error) {
        errors.mismatches.emplace_back(error.what());
    }
}

/// Reads `bytes` as `table`, and reads each of its root fields at its own root
/// offset, at root offset `index` and at `position`, and a struct and an
/// array of structs of `size` bytes and every string of a vector of strings
/// at `position`, as text of each read
std::vector<std::string> reads_of(std::span<const std::uint8_t> bytes, const Table& table, std::size_t position,
                                  std::size_t index, std::size_t size, Errors* errors) {
    const auto& layout = table.layout;
    const TableReader reader(bytes, layout.unversioned());
    const TableReader versioned(bytes, layout.unversioned().with_version(0));

    std::vector<std::string> reads;
    const auto read = [&](auto function) {
        reads.push_back(result_of(function));
        if (errors != nullptr) {
            collect(*errors, function);
        }
    };

    read([&] { return read_table(bytes, table); });
    for (std::size_t root_index = 0; root_index < table.fields.size(); ++root_index) {
        const auto& field = table.fields[root_index];
        read([&] { return read_root_field(bytes, layout, root_index, field); });
        read([&] { return read_root_field(bytes, layout, index, field); });
        read([&] { return read_field(bytes, layout, position, field); });
    }

    read([&] { return reader.size(); });
    read([&] { return versioned.version(); });
    read([&] { return reader.field_offset(position, index); });
    read([&] { return reader.get_struct(position, size); });
    read([&] { return reader.get_struct_array(position, size); });
    read([&] { return joined(reader.get_string_vector(position).to_vector()); });
    return reads;
}

/// A field that lies before the cut reads the value that the table was built
/// with, and any other fails with `out_of_range`
RC_GTEST_PROP(DecodeError, TruncatedTablesReadTheirValuesOrOutOfRange, ()) {
    const auto table = *strategy::table();
    const auto cuts = *rc::gen::resize(
        rc::kNominalSize, rc::gen::mapcat(rc::gen::inRange<std::size_t>(1, 17), [](std::size_t count) {
            return rc::gen::container<std::vector<std::uint64_t>>(count, rc::gen::arbitrary<std::uint64_t>());
        }));

    const auto bytes = to_bytes(table).to_vector();
    RC_PRE(!bytes.empty());

    for (const auto cut : cuts) {
        // A copy, so that no read can reach the bytes after the cut
        const std::vector<std::uint8_t> truncated(bytes.begin(),
                                                  bytes.begin() + static_cast<std::ptrdiff_t>(cut % bytes.size()));

        for (std::size_t index = 0; index < table.fields.size(); ++index) {
            try {
                RC_ASSERT(read_root_field(truncated, table.layout, index, table.fields[index]) == table.fields[index]);
            } catch (const tafla::DecodeError& error) {
                RC_ASSERT(error.kind() == tafla::DecodeError::Kind::out_of_range);
            }
        }
    }
}

/// Overwritten bytes can hold other values, offsets, counts and item ends,
/// which read as other values, as vectors of another number of items or as a
/// size other than the table's length, or fail with a `DecodeError`. Finding a
/// vector item from its ends finds what iterating finds, whatever they hold.
RC_GTEST_PROP(DecodeError, OverwrittenTablesReadValuesOrDecodeErrors, ()) {
    const auto table = *strategy::table();
    const auto overwrites =
        *rc::gen::resize(rc::kNominalSize, rc::gen::mapcat(rc::gen::inRange<std::size_t>(1, 5), [](std::size_t count) {
                             return rc::gen::container<std::vector<std::pair<std::uint64_t, std::uint8_t>>>(
                                 count, rc::gen::pair(rc::gen::arbitrary<std::uint64_t>(), byte()));
                         }));

    auto bytes = to_bytes(table).to_vector();
    RC_PRE(!bytes.empty());

    for (const auto& [index, byte] : overwrites) {
        // Less than the size, so within a size_t
        bytes[static_cast<std::size_t>(index % bytes.size())] = byte;
    }

    Errors errors;
    collect(errors, [&] { return read_table(bytes, table); });
    for (std::size_t index = 0; index < table.fields.size(); ++index) {
        collect(errors, [&] { return read_root_field(bytes, table.layout, index, table.fields[index]); });
    }

    for (const auto& mismatch : errors.mismatches) {
        RC_ASSERT(mismatch.find("Finding item") == std::string::npos);
    }
}

/// Every getter, at the root offsets of a table of any layout, in the tables
/// nested in it and in its vectors, and at any position and field offset, and
/// structs of any size, returns a value or a `DecodeError`. Bytes read the
/// same within larger bytes as on their own, at any address, and an
/// `out_of_range` error describes a read that would leave them. Finding a
/// vector item from its ends finds what iterating finds.
RC_GTEST_PROP(DecodeError, ArbitraryBytesReadAsValuesOrDecodeErrors, ()) {
    const auto table_bytes = *bytes(0, 64);
    const auto before = *bytes(0, 8);
    const auto after = *bytes(0, 8);
    const auto byte_offset = *rc::gen::inRange<std::size_t>(0, 8);
    const auto table = *strategy::table();
    const auto position = *up_to_largest(80);
    const auto index = *up_to_largest(12);
    const auto size = *up_to_largest(16);

    auto backing = before;
    backing.insert(backing.end(), table_bytes.begin(), table_bytes.end());
    backing.insert(backing.end(), after.begin(), after.end());
    const std::span<const std::uint8_t> within(backing.data() + before.size(), table_bytes.size());
    const AtByteOffset copy(table_bytes, byte_offset);

    Errors errors;
    const auto reads = reads_of(copy.bytes(), table, position, index, size, &errors);
    RC_ASSERT(reads_of(within, table, position, index, size, nullptr) == reads);

    for (const auto& mismatch : errors.mismatches) {
        RC_ASSERT(mismatch.find("Finding item") == std::string::npos);
    }

    for (const auto& error : errors.decode) {
        if (error.kind() == tafla::DecodeError::Kind::out_of_range) {
            // The read ends past the bytes, without overflowing
            RC_ASSERT(error.position() > error.available() ||
                      error.byte_length() > error.available() - error.position());
            RC_ASSERT(error.available() <= table_bytes.size());
        }
    }
}

/// Throws the decode error of `read`
template <class Read>
tafla::DecodeError error_of(Read read) {
    try {
        static_cast<void>(read());
    } catch (const tafla::DecodeError& error) {
        return error;
    }
    throw std::logic_error("The read didn't fail");
}

// Positions are size_t, which the conformance suite's reads can't reach:
// the largest fail with `out_of_range`, whose message names them
TEST(DecodeError, ThrownAtTheLargestPositions) {
    const std::vector<std::uint8_t> bytes(8, 0);
    const TableReader reader{bytes, TableLayout()};

    EXPECT_EQ(std::string(error_of([&] { return reader.get_int64(SIZE_MAX); }).what()),
              "Read exceeds the supplied buffer: 8 bytes at " + std::to_string(SIZE_MAX) + " of 8");
    EXPECT_THROW(static_cast<void>(reader.root_offset(SIZE_MAX)), tafla::DecodeError);
    EXPECT_THROW(static_cast<void>(reader.field_offset(SIZE_MAX, SIZE_MAX)), tafla::DecodeError);
}

TEST(DecodeError, DescribesAVectorItemThatEndsBeforeItStarts) {
    // A count of 2 puts the first item after the ends, at 12, but it ends at
    // 11
    const std::vector<std::uint8_t> bytes{2, 0, 0, 0, 11, 0, 0, 0, 12, 0, 0, 0};
    const auto vector = TableReader(bytes, TableLayout()).get_vector(0);
    EXPECT_STREQ(error_of([&] { return vector.get(0); }).what(), "The vector item at 12 ends before it starts, at 11");

    // The item after it starts where it ends, and is read past it
    auto items = vector.items().begin();
    ++items;
    EXPECT_EQ((*items).data(), vector.get(1).data());
    EXPECT_EQ((*items).size(), 1U);

    // An index past the count is the caller's mistake rather than the bytes'
    EXPECT_THROW(static_cast<void>(vector.get_in_place(2)), std::out_of_range);
    EXPECT_THROW(static_cast<void>(vector.get(2)), std::out_of_range);
}

// Structs as large as a size_t make byte lengths past 2^64 on 64-bit hosts,
// which saturate
TEST(DecodeError, SaturatesTheByteLengthOfStructsAsLargeAsASizeT) {
    const std::vector<std::uint8_t> bytes{255, 255, 255, 255, 0, 0, 0, 0};
    const TableReader reader(bytes, TableLayout());

    const auto error = error_of([&] { return reader.get_struct_array(0, SIZE_MAX); });
    EXPECT_EQ(error.kind(), tafla::DecodeError::Kind::out_of_range);
    EXPECT_EQ(error.position(), 4U);
    EXPECT_EQ(error.byte_length(), sizeof(std::size_t) == 8 ? UINT64_MAX : 0xffff'ffffULL * SIZE_MAX);
    EXPECT_EQ(error.available(), 8U);
}

TEST(DecodeError, DescribesInvalidUtf8) {
    const std::vector<std::uint8_t> bytes{1, 0, 0, 0, 0x80};
    const auto error = error_of([&] { return TableReader(bytes, TableLayout()).get_string(0); });
    EXPECT_STREQ(error.what(), "The string at 0 isn't valid UTF-8");
}

TEST(DecodeError, DescribesAnUnsupportedVersion) {
    const auto layout = TableLayout().sized().with_version(2);
    TableBuilder builder(1, layout);
    builder.set_uint8(42);
    const auto bytes = builder.to_bytes();

    const auto version = TableReader(bytes, layout).version();
    const auto error = tafla::DecodeError::unsupported_version(version, 1);

    EXPECT_EQ(error.kind(), tafla::DecodeError::Kind::unsupported_version);
    EXPECT_EQ(error.version(), 2U);
    EXPECT_EQ(error.supported(), 1U);
    EXPECT_EQ(error.first_supported(), 1U);
    EXPECT_STREQ(error.what(), "Unsupported format version 2; the reader reads version 1");
}

TEST(DecodeError, DescribesAVersionOutsideTheVersionsThatAReaderReads) {
    const auto error = tafla::DecodeError::unsupported_version(4, 2, 3);

    EXPECT_EQ(error.kind(), tafla::DecodeError::Kind::unsupported_version);
    EXPECT_EQ(error.version(), 4U);
    EXPECT_EQ(error.first_supported(), 2U);
    EXPECT_EQ(error.supported(), 3U);
    EXPECT_STREQ(error.what(), "Unsupported format version 4; the reader reads versions 2 to 3");
}

TEST(DecodeError, DescribesTheSmallestAndLargestNumbers) {
    using tafla::DecodeError;
    const auto largest = std::to_string(SIZE_MAX);
    const std::vector<std::pair<DecodeError, std::string>> cases{
        {DecodeError::out_of_range(0, 0, 0), "Read exceeds the supplied buffer: 0 bytes at 0 of 0"},
        {DecodeError::out_of_range(SIZE_MAX, UINT64_MAX, 10),
         "Read exceeds the supplied buffer: 18446744073709551615 bytes at " + largest + " of 10"},
        {DecodeError::invalid_utf8(SIZE_MAX), "The string at " + largest + " isn't valid UTF-8"},
        {DecodeError::item_ends_before_start(SIZE_MAX, 0),
         "The vector item at " + largest + " ends before it starts, at 0"},
        {DecodeError::unsupported_version(0, UINT32_MAX),
         "Unsupported format version 0; the reader reads version 4294967295"},
        {DecodeError::unsupported_version(UINT32_MAX, 0, 10),
         "Unsupported format version 4294967295; the reader reads versions 0 to 10"},
    };

    for (const auto& [error, message] : cases) {
        EXPECT_EQ(error.what(), message);
    }
}

TEST(DecodeError, IsAnErrorOfTafla) {
    const auto error = tafla::DecodeError::invalid_utf8(3);
    const tafla::Error& base = error;
    const std::runtime_error& standard = error;
    EXPECT_STREQ(base.what(), standard.what());
}

}  // namespace
}  // namespace tafla::test
