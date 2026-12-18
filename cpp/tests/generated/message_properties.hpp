// The properties of every message of the example schemas' generated code,
// written once as GoogleTest's type-parameterized tests, which each schema's
// test instantiates with its list of entries, as `messages.hpp` describes
// them, so that each test's name names the message:
//
//     INSTANTIATE_TYPED_TEST_SUITE_P(Shapes, GeneratedMessage, ShapesMessages::Types, EntryNames);
//
// A message writes the table that `TableBuilder` writes from the same
// fields, or fails as it fails, into new bytes and into the start of bytes
// that the caller gives. It reads back what it writes wherever its bytes lie,
// through the views of its vectors, vectors of strings and arrays of structs
// whichever way their items are read, and reads corrupted and arbitrary bytes
// as values or decode errors, alike whichever way. A versioned message reads
// its version from its header, rejects every version but those that its
// reader reads with the decode error of an unsupported version, and fails with
// the decode error from bytes too short for its header.
//
// Each check is a function as well, for the tests of a message that isn't in
// its schema's list, such as one that's always too long to write.

#ifndef TAFLA_TEST_GENERATED_MESSAGE_PROPERTIES_HPP
#define TAFLA_TEST_GENERATED_MESSAGE_PROPERTIES_HPP

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <optional>
#include <ostream>
#include <span>
#include <string>
#include <utility>
#include <vector>

#include "common/at_byte_offset.hpp"
#include "common/build.hpp"
#include "common/given_bytes.hpp"
#include "common/values.hpp"
#include "messages.hpp"
#include "schema.hpp"

namespace tafla::test {

/// Runs `property` as a RapidCheck property of the current test, as
/// `RC_GTEST_PROP` runs its body
template <class Property>
void check_property(Property property) {
    rc::detail::checkGTest(std::move(property));
}

/// What writing returned: the bytes, or the kind, index, length and offset
/// type of the `BuildError` that it threw
struct Written {
    struct Failure {
        BuildError::Kind kind;
        std::size_t index;
        std::uint64_t length;
        OffsetType offset_type;

        friend bool operator==(const Failure&, const Failure&) = default;
    };

    std::optional<std::vector<std::uint8_t>> bytes;
    std::optional<Failure> error;

    friend bool operator==(const Written&, const Written&) = default;

    friend std::ostream& operator<<(std::ostream& stream, const Written& written) {
        if (written.bytes) {
            stream << written.bytes->size() << " bytes:" << std::hex;
            for (const auto byte : *written.bytes) {
                stream << ' ' << static_cast<int>(byte);
            }
            return stream << std::dec;
        }
        const auto& failure = *written.error;
        return stream << "BuildError(kind " << static_cast<int>(failure.kind) << ", index " << failure.index
                      << ", length " << failure.length << ", offset type " << static_cast<int>(failure.offset_type)
                      << ")";
    }
};

template <class Write>
Written written_by(Write write) {
    try {
        return {write().to_vector(), std::nullopt};
    } catch (const BuildError& error) {
        return {std::nullopt, Written::Failure{error.kind(), error.index(), error.length(), error.offset_type()}};
    }
}

/// The message's fields are written as `TableBuilder` writes their
/// description, into new bytes and into given ones, or fail to write as it
/// fails, into given bytes that would hold the table too
template <class M>
void check_written(const typename M::Fields& fields) {
    const auto expected = expected_table<M>(fields);
    const auto written = written_by([&] { return fields.serialize(); });
    const auto built = written_by([&] { return to_bytes(expected); });
    RC_ASSERT(written == built);

    if (written.bytes) {
        RC_ASSERT(written_into_any_bytes(fields, *written.bytes));
        return;
    }

    std::vector<std::uint8_t> given(static_cast<std::size_t>(written.error->length));
    const auto into_given =
        written_by([&] { return Bytes::copy_of(std::span(given).first(fields.serialize_into(given))); });
    RC_ASSERT(into_given == built);
}

/// The message's reader reads `bytes`, which its fields wrote, as their
/// description, from a copy `byte_offset` bytes past an aligned address,
/// whichever way it reads the items of views
template <class M>
void check_read_back(const typename M::Fields& fields, std::span<const std::uint8_t> bytes, std::size_t byte_offset) {
    const auto expected = expected_table<M>(fields);
    const AtByteOffset copy(bytes, byte_offset);

    for (const auto way : kWays) {
        const auto read = read_message<M>(copy.bytes(), way);
        if (!(read == expected)) {
            RC_FAIL(difference(read, expected, M::kSchema, M::kName) + "\nreading items " + std::string(name_of(way)) +
                    " at byte offset " + std::to_string(byte_offset));
        }
    }
}

/// The message's reader reads `bytes` as values or decode errors, alike
/// whichever way it reads the items of views
template <class M>
void check_reads_values_or_decode_errors(std::span<const std::uint8_t> bytes) {
    const auto outcome = [](const std::optional<Table>& read) {
        return std::string(read ? "a table" : "a decode error");
    };

    const auto collected = try_read([&] { return read_message<M>(bytes, Items::collected); });
    for (const auto way : {Items::by_index, Items::iterated}) {
        const auto read = try_read([&] { return read_message<M>(bytes, way); });
        if (read == collected) {
            continue;
        }

        const auto how = read && collected ? difference(*read, *collected, M::kSchema, M::kName)
                                           : outcome(read) + " rather than " + outcome(collected);
        RC_FAIL("Reading items " + std::string(name_of(way)) + " read otherwise than collecting them: " + how);
    }
}

/// Versions that a message's header may hold: those around the versions
/// that its reader reads, small ones, and any that its offset type holds
template <class Reader>
rc::Gen<std::uint32_t> versions() {
    constexpr std::uint64_t count = std::uint64_t{max_value(Reader::LAYOUT.offset_type())} + 1;
    const auto in_slot = [](std::uint64_t version) { return static_cast<std::uint32_t>(version % count); };
    constexpr std::uint64_t first = *first_version_of<Reader>();
    constexpr std::uint64_t last = Reader::FORMAT_VERSION;

    return rc::gen::weightedOneOf<std::uint32_t>({
        {1, rc::gen::element(in_slot(first + count - 1), in_slot(first), in_slot(last), in_slot(last + 1))},
        {1, rc::gen::map(rc::gen::inRange<std::uint64_t>(0, 4), in_slot)},
        {2, rc::gen::map(rc::gen::arbitrary<std::uint32_t>(), in_slot)},
    });
}

/// A versioned message's header holding `version` reads as it, and its
/// reader reads the message if it reads that version, and otherwise rejects
/// it with the decode error of an unsupported version, which gives the
/// versions that it reads
template <class M>
void check_version(std::uint32_t version) {
    using Reader = typename M::Reader;
    constexpr auto layout = Reader::LAYOUT;
    constexpr auto first = *first_version_of<Reader>();

    // The version follows the length when the layout is sized. `at()` shows
    // GCC, whose warnings otherwise see a write into no bytes, that the bytes
    // hold its slot.
    auto bytes = typename M::Fields{}.serialize().to_vector();
    const auto slot = layout.is_sized() ? layout.offset_size() : 0;
    for (std::size_t byte = 0; byte < layout.offset_size(); ++byte) {
        bytes.at(slot + byte) = static_cast<std::uint8_t>(version >> (8 * byte));
    }

    RC_ASSERT(Reader::version_of(bytes) == version);
    if (version >= first && version <= Reader::FORMAT_VERSION) {
        static_cast<void>(Reader(bytes));
        return;
    }

    try {
        static_cast<void>(Reader(bytes));
        RC_FAIL("A message of a version that its reader doesn't read was read");
    } catch (const DecodeError& error) {
        RC_ASSERT(error.kind() == DecodeError::Kind::unsupported_version);
        RC_ASSERT(error.version() == version);
        RC_ASSERT(error.first_supported() == first);
        RC_ASSERT(error.supported() == Reader::FORMAT_VERSION);
    }
}

template <class M>
class GeneratedMessage : public ::testing::Test {};

TYPED_TEST_SUITE_P(GeneratedMessage);

/// The generated layout, which the message's writer writes and its reader
/// reads, and its versions, are those that the schema's attributes give it
TYPED_TEST_P(GeneratedMessage, HasTheLayoutAndVersionsOfItsSchemasAttributes) {
    using Reader = typename TypeParam::Reader;
    const auto schema = read_schema(TypeParam::kSchema);
    const auto* const declared = schema.message(TypeParam::kName);
    ASSERT_NE(declared, nullptr);

    EXPECT_EQ(layout_of<Reader>(), declared->layout);
    EXPECT_EQ(version_of<Reader>(), declared->version);
    EXPECT_EQ(first_version_of<Reader>(), declared->since ? declared->since : declared->version);
}

TYPED_TEST_P(GeneratedMessage, IsWrittenAsTableBuilderWritesItOrFailsAsItFails) {
    check_property([] {
        using M = TypeParam;
        with_fields<M>(*M::values(), [](const auto& fields) { check_written<M>(fields); });
    });
}

/// At any byte offset from an aligned address, so that arrays are read in
/// place where they're aligned in memory, and copied where they aren't
TYPED_TEST_P(GeneratedMessage, ReadsBackItsFieldsWhereverItsBytesLie) {
    check_property([] {
        using M = TypeParam;
        const auto values = *M::values();
        const auto byte_offset = *rc::gen::inRange<std::size_t>(0, 8);

        with_fields<M>(values, [byte_offset](const auto& fields) {
            // A table too long for its offsets, which the property above
            // checks fails as `TableBuilder` fails
            const auto written = written_by([&] { return fields.serialize(); });
            if (written.bytes) {
                check_read_back<M>(fields, *written.bytes, byte_offset);
            }
        });
    });
}

/// Copies of the message's bytes cut short, overwritten at a few positions,
/// and arbitrary bytes read as values or decode errors
TYPED_TEST_P(GeneratedMessage, ReadsCorruptedAndArbitraryBytesAsValuesOrDecodeErrors) {
    check_property([] {
        using M = TypeParam;
        const auto values = *M::values();
        const auto corruption = *values::corruptions();

        with_fields<M>(values, [&corruption](const auto& fields) {
            const auto written = written_by([&] { return fields.serialize(); });
            const auto bytes = written.bytes.value_or(std::vector<std::uint8_t>());
            for (const auto& corrupted : values::corrupted(bytes, corruption)) {
                check_reads_values_or_decode_errors<M>(corrupted);
            }
        });
    });
}

REGISTER_TYPED_TEST_SUITE_P(GeneratedMessage, HasTheLayoutAndVersionsOfItsSchemasAttributes,
                            IsWrittenAsTableBuilderWritesItOrFailsAsItFails, ReadsBackItsFieldsWhereverItsBytesLie,
                            ReadsCorruptedAndArbitraryBytesAsValuesOrDecodeErrors);

/// The tests of a versioned message, which each schema's test instantiates
/// with `VersionedMessages` of its list
template <class M>
class GeneratedVersionedMessage : public ::testing::Test {};

TYPED_TEST_SUITE_P(GeneratedVersionedMessage);

TYPED_TEST_P(GeneratedVersionedMessage, ReadsItsVersionAndRejectsTheVersionsThatItsReaderDoesntRead) {
    check_property([] { check_version<TypeParam>(*versions<typename TypeParam::Reader>()); });
}

/// Every length shorter than the header, whose version is the last slot, is
/// too short to read its version from
TYPED_TEST_P(GeneratedVersionedMessage, FailsWithTheDecodeErrorFromBytesShorterThanItsHeader) {
    using Reader = typename TypeParam::Reader;
    const auto bytes = typename TypeParam::Fields{}.serialize();

    for (std::size_t length = 0; length < Reader::LAYOUT.header_size(); ++length) {
        const auto header = bytes.span().first(length);
        for (const auto& read : {std::function<void()>([&] { static_cast<void>(Reader::version_of(header)); }),
                                 std::function<void()>([&] { static_cast<void>(Reader(header)); })}) {
            try {
                read();
                ADD_FAILURE() << "A version was read from " << length << " bytes";
            } catch (const DecodeError& error) {
                EXPECT_EQ(error.kind(), DecodeError::Kind::out_of_range) << length << " bytes";
                EXPECT_EQ(error.available(), length);
            }
        }
    }
}

REGISTER_TYPED_TEST_SUITE_P(GeneratedVersionedMessage, ReadsItsVersionAndRejectsTheVersionsThatItsReaderDoesntRead,
                            FailsWithTheDecodeErrorFromBytesShorterThanItsHeader);

/// The lists of a schema's messages and structs name every one that the
/// schema declares, in its order, but those that `own_tests` names, which
/// can't take the properties and have tests of their own
template <class Messages, class Structs>
void expect_lists_every_message_and_struct(std::string_view schema_name,
                                           const std::vector<std::string>& own_tests = {}) {
    const auto schema = read_schema(schema_name);

    auto declared = schema.message_names();
    std::erase_if(declared, [&](const std::string& name) { return std::ranges::count(own_tests, name) > 0; });
    EXPECT_EQ(Messages::names(), declared);
    EXPECT_EQ(Structs::names(), schema.structs);
}

}  // namespace tafla::test

#endif
