// Strings must be UTF-8, which readers check, as Unicode's table 3-7 defines
// its well-formed byte sequences

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <numeric>
#include <span>
#include <string>
#include <vector>

#include <tafla/tafla.hpp>

#include "common/strategy.hpp"

namespace tafla::test {
namespace {

bool valid(const std::vector<std::uint8_t>& bytes) {
    return detail::valid_utf8(bytes.data(), bytes.size());
}

/// The bytes that one byte of a well-formed sequence may hold
struct Range {
    std::uint8_t low;
    std::uint8_t high;

    [[nodiscard]] bool holds(std::uint8_t byte) const {
        return byte >= low && byte <= high;
    }
};

/// Unicode's table 3-7, a row of each well-formed sequence's bytes
const std::vector<std::vector<Range>> kWellFormed{
    {{0x00, 0x7f}},
    {{0xc2, 0xdf}, {0x80, 0xbf}},
    {{0xe0, 0xe0}, {0xa0, 0xbf}, {0x80, 0xbf}},
    {{0xe1, 0xec}, {0x80, 0xbf}, {0x80, 0xbf}},
    {{0xed, 0xed}, {0x80, 0x9f}, {0x80, 0xbf}},
    {{0xee, 0xef}, {0x80, 0xbf}, {0x80, 0xbf}},
    {{0xf0, 0xf0}, {0x90, 0xbf}, {0x80, 0xbf}, {0x80, 0xbf}},
    {{0xf1, 0xf3}, {0x80, 0xbf}, {0x80, 0xbf}, {0x80, 0xbf}},
    {{0xf4, 0xf4}, {0x80, 0x8f}, {0x80, 0xbf}, {0x80, 0xbf}},
};

/// Whether `bytes` are a series of the table's sequences, matched a byte at a
/// time, as the reference that `valid_utf8()` must agree with
bool well_formed(std::span<const std::uint8_t> bytes) {
    std::size_t index = 0;
    while (index < bytes.size()) {
        const auto lead = bytes[index];
        const auto row =
            std::ranges::find_if(kWellFormed, [lead](const auto& ranges) { return ranges[0].holds(lead); });
        if (row == kWellFormed.end() || bytes.size() - index < row->size()) {
            return false;
        }

        for (std::size_t next = 1; next < row->size(); ++next) {
            if (!(*row)[next].holds(bytes[index + next])) {
                return false;
            }
        }
        index += row->size();
    }

    return true;
}

/// Whether `bytes` are valid UTF-8 at `offset` from the start of an
/// allocation that ends where they do, after `offset` bytes that aren't
/// UTF-8, so that a read past their end is reported by AddressSanitizer at
/// every offset, and a read before their start is reported at offset 0 and
/// reads bytes that aren't UTF-8 at the others
bool valid_at(const std::vector<std::uint8_t>& bytes, std::size_t offset) {
    // Not zeroed, since every byte is written below. Zeroed, the bytes made
    // GCC 15's -Wrestrict see the copy as overlapping on 32-bit x86 and s390x
    const auto buffer = std::make_unique_for_overwrite<std::uint8_t[]>(offset + bytes.size());
    std::fill_n(buffer.get(), offset, std::uint8_t{0xff});
    std::ranges::copy(bytes, buffer.get() + offset);

    return detail::valid_utf8(buffer.get() + offset, bytes.size());
}

#if defined(TAFLA_UTF8_BLOCKS)
/// The position of the first byte of `bytes` that isn't ASCII, or their
/// length
std::size_t ascii_prefix(const std::vector<std::uint8_t>& bytes) {
    return static_cast<std::size_t>(std::ranges::find_if(bytes, [](auto byte) { return byte >= 0x80; }) -
                                    bytes.begin());
}
#endif

/// Whether `valid_utf8_blocks()` validates `bytes`, if there are 16 or more,
/// as the table matches them, and as `valid_utf8_from()` does, from each of
/// `starts` that it may start from: no later than their first byte that
/// isn't ASCII, and 16 bytes or more before their end. Also from the last
/// such start, which is where `valid_utf8()` starts it. On a target without
/// NEON or SSSE3, whether `valid_utf8_from()` validates them as the table
/// does.
bool blocks_validate_as_table(const std::vector<std::uint8_t>& bytes, std::span<const std::size_t> starts) {
    const bool expected = well_formed(bytes);
    if (detail::valid_utf8_from(bytes.data(), 0, bytes.size()) != expected) {
        return false;
    }

#if defined(TAFLA_UTF8_BLOCKS)
    if (bytes.size() < 16) {
        return true;
    }

    const std::size_t last = std::min(ascii_prefix(bytes), bytes.size() - 16);
    const auto validates_from = [&](std::size_t start) {
        return start > last || detail::valid_utf8_blocks(bytes.data(), start, bytes.size()) == expected;
    };
    return validates_from(last) && std::ranges::all_of(starts, validates_from);
#else
    static_cast<void>(starts);
    return true;
#endif
}

/// Whether `bytes` validate as the table matches them at every address modulo
/// the 8 bytes that ASCII is checked in at a time, and in blocks from their
/// start and from where `valid_utf8()` starts them
bool validates_as_table(const std::vector<std::uint8_t>& bytes) {
    const bool expected = well_formed(bytes);
    for (std::size_t offset = 0; offset < 8; ++offset) {
        if (valid_at(bytes, offset) != expected) {
            return false;
        }
    }
    return blocks_validate_as_table(bytes, std::array<std::size_t, 1>{0});
}

/// Whether `bytes` validate as `validates_as_table()` checks them, and in
/// blocks from every start that `valid_utf8()` could give them
bool validates_as_table_from_every_start(const std::vector<std::uint8_t>& bytes) {
    std::vector<std::size_t> starts(bytes.size());
    std::iota(starts.begin(), starts.end(), std::size_t{0});
    return validates_as_table(bytes) && blocks_validate_as_table(bytes, starts);
}

/// Strings of `bytes`, of every length to six words as likely as any other,
/// at every size, so that strings shorter than a word are common, or of
/// every length to 160 bytes, so that strings of several blocks of 16 bytes
/// and of 64 are too, and hold bytes of any value that `bytes` generates
rc::Gen<std::vector<std::uint8_t>> strings_of(rc::Gen<std::uint8_t> bytes, std::size_t max_length = 48) {
    return rc::gen::resize(
        rc::kNominalSize,
        rc::gen::mapcat(rc::gen::inRange<std::size_t>(0, max_length + 1), [bytes](std::size_t length) {
            return rc::gen::container<std::vector<std::uint8_t>>(length, bytes);
        }));
}

rc::Gen<std::vector<std::uint8_t>> ascii() {
    return strings_of(rc::gen::inRange<std::uint8_t>(0, 0x80));
}

/// `length` bytes of printable ASCII
std::vector<std::uint8_t> ascii_of(std::size_t length) {
    std::vector<std::uint8_t> bytes(length);
    for (std::size_t index = 0; index < length; ++index) {
        bytes[index] = static_cast<std::uint8_t>('!' + index % ('~' - '!' + 1));
    }
    return bytes;
}

/// `length` bytes of characters of 2, 3 and 4 bytes, U+00E9, U+20AC and
/// U+1D11E in turn, and as much ASCII after them as fills the bytes that they
/// don't
std::vector<std::uint8_t> text_of(std::size_t length) {
    const std::array<std::vector<std::uint8_t>, 3> characters{{
        {0xc3, 0xa9},
        {0xe2, 0x82, 0xac},
        {0xf0, 0x9d, 0x84, 0x9e},
    }};

    std::vector<std::uint8_t> text;
    for (std::size_t next = 0; text.size() + characters[next % 3].size() <= length; ++next) {
        text.insert(text.end(), characters[next % 3].begin(), characters[next % 3].end());
    }

    const auto padding = ascii_of(length - text.size());
    text.insert(text.end(), padding.begin(), padding.end());
    return text;
}

TEST(Utf8, AcceptsWellFormedSequencesAtTheirLimits) {
    const std::vector<std::vector<std::uint8_t>> cases{
        {},
        {0x00},
        {0x7f},
        {0xc2, 0x80},
        {0xdf, 0xbf},
        {0xe0, 0xa0, 0x80},
        {0xe1, 0x80, 0x80},
        {0xec, 0xbf, 0xbf},
        {0xed, 0x80, 0x80},
        {0xed, 0x9f, 0xbf},
        {0xee, 0x80, 0x80},
        {0xef, 0xbf, 0xbf},
        {0xef, 0xbb, 0xbf},
        {0xf0, 0x90, 0x80, 0x80},
        {0xf3, 0xbf, 0xbf, 0xbf},
        {0xf4, 0x80, 0x80, 0x80},
        {0xf4, 0x8f, 0xbf, 0xbf},
    };

    for (const auto& bytes : cases) {
        EXPECT_TRUE(valid(bytes)) << ::testing::PrintToString(bytes);
        EXPECT_TRUE(well_formed(bytes)) << ::testing::PrintToString(bytes);
    }
}

TEST(Utf8, RejectsIllFormedSequences) {
    const std::vector<std::vector<std::uint8_t>> cases{
        {0x80},  // a continuation byte without its lead
        {0xbf},
        {0xc0, 0x80},  // overlong encodings
        {0xc1, 0xbf},
        {0xe0, 0x9f, 0xbf},
        {0xf0, 0x8f, 0xbf, 0xbf},
        {0xed, 0xa0, 0x80},  // surrogates
        {0xed, 0xbf, 0xbf},
        {0xf4, 0x90, 0x80, 0x80},  // past U+10FFFF
        {0xf5, 0x80, 0x80, 0x80},
        {0xff},
        {0xc2},  // cut short at the end
        {0xe1, 0x80},
        {0xf1, 0x80, 0x80},
        {0xc2, 0x41},  // a lead without its continuation
        {0xe1, 0x80, 0x41},
        {0xf1, 0x80, 0x80, 0x41},
    };

    for (const auto& bytes : cases) {
        EXPECT_FALSE(valid(bytes)) << ::testing::PrintToString(bytes);
        EXPECT_FALSE(well_formed(bytes)) << ::testing::PrintToString(bytes);
    }
}

/// ASCII is checked from the first byte in blocks of four words, the last of
/// which overlaps the one before it, and in a string of a block or less in
/// fewer words, halves of a word or bytes, which overlap, so a byte that
/// isn't ASCII is found at any position of a string of any length to three
/// blocks and a word, at any address
TEST(Utf8, FindsAByteThatIsNotAsciiAtAnyPositionOfAnyLength) {
    for (std::size_t length = 0; length <= 104; ++length) {
        std::vector<std::uint8_t> bytes(length, 'a');
        EXPECT_TRUE(valid(bytes)) << length;
        EXPECT_TRUE(validates_as_table(bytes)) << length;

        for (std::size_t position = 0; position < length; ++position) {
            auto changed = bytes;
            for (const std::uint8_t byte : std::array<std::uint8_t, 4>{0x80, 0xc3, 0xf0, 0xff}) {
                // A continuation byte without its lead, or a lead cut short
                // by the ASCII after it
                changed[position] = byte;
                EXPECT_FALSE(valid(changed)) << length << " " << position << " " << int{byte};
                EXPECT_TRUE(validates_as_table(changed)) << length << " " << position << " " << int{byte};
            }

            // U+00E5 and U+1F600 where they fit
            changed = bytes;
            const std::vector<std::uint8_t> two{0xc3, 0xa5};
            std::copy_n(two.begin(), std::min(two.size(), length - position), changed.data() + position);
            EXPECT_EQ(valid(changed), position + two.size() <= length) << length << " " << position;
            EXPECT_TRUE(validates_as_table(changed)) << length << " " << position;

            changed = bytes;
            const std::vector<std::uint8_t> four{0xf0, 0x9f, 0x98, 0x80};
            std::copy_n(four.begin(), std::min(four.size(), length - position), changed.data() + position);
            EXPECT_EQ(valid(changed), position + four.size() <= length) << length << " " << position;
            EXPECT_TRUE(validates_as_table(changed)) << length << " " << position;
        }
    }
}

RC_GTEST_PROP(Utf8, ValidatesAsciiAsTheTableDoes, ()) {
    const auto bytes = *ascii();
    RC_ASSERT(well_formed(bytes));
    RC_ASSERT(validates_as_table(bytes));
}

RC_GTEST_PROP(Utf8, ValidatesAnyUtf8AsTheTableDoes, ()) {
    const auto string = *strategy::strings(48);
    const std::vector<std::uint8_t> bytes(string.begin(), string.end());
    RC_ASSERT(well_formed(bytes));
    RC_ASSERT(validates_as_table(bytes));
}

RC_GTEST_PROP(Utf8, ValidatesArbitraryBytesAsTheTableDoes, ()) {
    const auto bytes = *strings_of(rc::gen::arbitrary<std::uint8_t>());
    RC_ASSERT(validates_as_table(bytes));
}

RC_GTEST_PROP(Utf8, ValidatesAsciiWithOneArbitraryByteAnywhereAsTheTableDoes, ()) {
    const auto bytes = *rc::gen::nonEmpty(ascii());
    const auto byte = *rc::gen::resize(rc::kNominalSize, rc::gen::arbitrary<std::uint8_t>());

    for (std::size_t position = 0; position < bytes.size(); ++position) {
        auto changed = bytes;
        changed[position] = byte;
        RC_ASSERT(validates_as_table(changed));
    }
}

/// Characters of 1 to 4 bytes, valid and not, and the leads of those of 2 to
/// 4 bytes alone, starting on either side of the boundaries of the blocks of
/// 16 bytes and of 64 that a string of 16 bytes or more is checked in where
/// the target has NEON or SSSE3, after ASCII and after other characters, and
/// before 0, 1, 20 and 70 bytes of ASCII, validate as the table matches them.
/// A string of 17 bytes or more that isn't a multiple of 16 ends with a block
/// that overlaps the block before it, and 70 bytes of ASCII after an
/// incomplete character skip 64.
TEST(Utf8, ValidatesCharactersAcrossBlocksAsTheTableDoes) {
    const std::vector<std::vector<std::uint8_t>> valid{
        {0xc3, 0xa9},              // U+00E9
        {0xdf, 0xbf},              // U+07FF
        {0xe0, 0xa0, 0x80},        // U+0800
        {0xed, 0x9f, 0xbf},        // U+D7FF
        {0xee, 0x80, 0x80},        // U+E000
        {0xef, 0xbf, 0xbf},        // U+FFFF
        {0xf0, 0x90, 0x80, 0x80},  // U+10000
        {0xf4, 0x8f, 0xbf, 0xbf},  // U+10FFFF
    };
    std::vector<std::vector<std::uint8_t>> sequences{
        {0x80},  // continuations alone, and after a whole character
        {0xbf},
        {0xc3, 0xa9, 0xa9},
        {0xe0, 0xa0, 0x80, 0x80},
        {0xc0},  // overlong, and its lead alone, the least a block may not end with
        {0xc0, 0x80},
        {0xc1, 0xbf},
        {0xe0, 0x9f, 0xbf},
        {0xf0, 0x8f, 0xbf, 0xbf},
        {0xed, 0xa0, 0x80},  // surrogates
        {0xed, 0xbf, 0xbf},
        {0xf4, 0x90, 0x80, 0x80},  // past U+10FFFF
        {0xf5, 0x80, 0x80, 0x80},
        {0xff},
        {0xfe, 0x80},
    };
    for (const auto& character : valid) {
        // The character, and its first bytes, which a string can't end with
        // and ASCII can't follow
        for (std::size_t length = 1; length <= character.size(); ++length) {
            sequences.emplace_back(character.begin(), character.begin() + static_cast<std::ptrdiff_t>(length));
        }
    }

    for (const auto& sequence : sequences) {
        for (const std::size_t start : std::array<std::size_t, 11>{13, 14, 15, 16, 29, 30, 31, 61, 62, 63, 64}) {
            for (const auto& before : {ascii_of(start), text_of(start)}) {
                for (const std::size_t after : std::array<std::size_t, 4>{0, 1, 20, 70}) {
                    auto bytes = before;
                    bytes.insert(bytes.end(), sequence.begin(), sequence.end());
                    const auto rest = ascii_of(after);
                    bytes.insert(bytes.end(), rest.begin(), rest.end());
                    EXPECT_TRUE(validates_as_table_from_every_start(bytes)) << ::testing::PrintToString(bytes);
                }
            }
        }
    }
}

RC_GTEST_PROP(Utf8, ValidatesLongerUtf8AsTheTableDoes, ()) {
    const auto string = *strategy::strings(120);
    const std::vector<std::uint8_t> bytes(string.begin(), string.end());
    RC_ASSERT(well_formed(bytes));
    RC_ASSERT(validates_as_table_from_every_start(bytes));
}

RC_GTEST_PROP(Utf8, ValidatesLongerUtf8OverwrittenOrCutShortAsTheTableDoes, ()) {
    const auto string = *strategy::strings(120);
    std::vector<std::uint8_t> bytes(string.begin(), string.end());
    if (!bytes.empty()) {
        const auto overwrites = *rc::gen::inRange(0, 4);
        for (int overwrite = 0; overwrite < overwrites; ++overwrite) {
            const auto position = *rc::gen::inRange<std::size_t>(0, bytes.size());
            bytes[position] = *rc::gen::arbitrary<std::uint8_t>();
        }
    }
    bytes.resize(*rc::gen::inRange<std::size_t>(0, bytes.size() + 1));

    RC_ASSERT(validates_as_table_from_every_start(bytes));
}

RC_GTEST_PROP(Utf8, ValidatesLongerArbitraryBytesAsTheTableDoes, ()) {
    const auto bytes = *strings_of(rc::gen::arbitrary<std::uint8_t>(), 160);
    RC_ASSERT(validates_as_table_from_every_start(bytes));
}

RC_GTEST_PROP(Utf8, ValidatesLongerAsciiWithOneArbitraryByteAnywhereAsTheTableDoes, ()) {
    const auto bytes = *rc::gen::nonEmpty(strings_of(rc::gen::inRange<std::uint8_t>(0, 0x80), 160));
    const auto byte = *rc::gen::resize(rc::kNominalSize, rc::gen::arbitrary<std::uint8_t>());
    const auto position = *rc::gen::inRange<std::size_t>(0, bytes.size());

    auto changed = bytes;
    changed[position] = byte;
    RC_ASSERT(validates_as_table_from_every_start(changed));
}

}  // namespace
}  // namespace tafla::test
