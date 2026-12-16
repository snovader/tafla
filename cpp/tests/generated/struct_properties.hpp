// The properties of every struct of the example schemas' generated code,
// written once as GoogleTest's type-parameterized tests, which each schema's
// test instantiates with its list of structs' entries, as `messages.hpp`
// describes them:
//
//     INSTANTIATE_TYPED_TEST_SUITE_P(Shapes, GeneratedStruct, ShapesStructs::Types, EntryNames);
//
// A struct is written in its `SIZE` bytes, its scalars little-endian at
// fixed offsets one after another, and read back from them wherever they
// lie, from the start of longer bytes too, and fails with the decode error
// from fewer. An array of structs is their bytes one after another.

#ifndef TAFLA_TEST_GENERATED_STRUCT_PROPERTIES_HPP
#define TAFLA_TEST_GENERATED_STRUCT_PROPERTIES_HPP

#include <gtest/gtest.h>
#include <rapidcheck/gtest.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <span>
#include <vector>

#include "common/values.hpp"
#include "message_properties.hpp"
#include "messages.hpp"

namespace tafla::test {

/// A struct's bytes `before` bytes into a buffer of `fill`, which runs on 3
/// bytes past them
template <class S>
std::vector<std::uint8_t> struct_written(const typename S::Struct& value, std::size_t before, std::uint8_t fill) {
    std::vector<std::uint8_t> buffer(before + S::Struct::SIZE + 3, fill);
    value.to_bytes(buffer.data() + before);
    return buffer;
}

template <class S>
class GeneratedStruct : public ::testing::Test {};

TYPED_TEST_SUITE_P(GeneratedStruct);

/// Its size and alignment are its scalars', and it writes them in its size,
/// leaving the bytes around them as they were
TYPED_TEST_P(GeneratedStruct, IsWrittenInItsSizeAsItsScalarsLittleEndianOneAfterAnother) {
    check_property([] {
        using S = TypeParam;
        const auto value = *S::values();
        const auto before = *rc::gen::inRange<std::size_t>(0, 8);
        const auto fill = *rc::gen::arbitrary<std::uint8_t>();

        const auto scalars = scalars_of<S>(value);
        RC_ASSERT(S::Struct::SIZE == struct_size(struct_types(scalars)));
        RC_ASSERT(S::Struct::ALIGNMENT == struct_alignment(struct_types(scalars)));

        const auto buffer = struct_written<S>(value, before, fill);
        const auto is_fill = [fill](std::uint8_t byte) { return byte == fill; };
        RC_ASSERT(std::ranges::equal(std::span(buffer).subspan(before, S::Struct::SIZE), struct_bytes(scalars)));
        RC_ASSERT(std::ranges::all_of(std::span(buffer).first(before), is_fill));
        RC_ASSERT(std::ranges::all_of(std::span(buffer).last(3), is_fill));
    });
}

/// From the start of bytes that run on past it, at any byte offset from an
/// aligned address, and from a pointer to its bytes
TYPED_TEST_P(GeneratedStruct, ReadsBackFromItsBytesWhereverTheyLie) {
    check_property([] {
        using S = TypeParam;
        const auto value = *S::values();
        const auto before = *rc::gen::inRange<std::size_t>(0, 8);

        const auto buffer = struct_written<S>(value, before, 0xa5);
        const auto bytes = std::span(buffer).subspan(before);
        RC_ASSERT(scalars_of<S>(S::Struct::read(bytes)) == scalars_of<S>(value));
        RC_ASSERT(scalars_of<S>(S::Struct::from_bytes(bytes.data())) == scalars_of<S>(value));
    });
}

TYPED_TEST_P(GeneratedStruct, FailsWithTheDecodeErrorFromFewerBytesThanItsSize) {
    check_property([] {
        using S = TypeParam;
        const auto length = *rc::gen::inRange<std::size_t>(0, S::Struct::SIZE);
        const auto bytes = *rc::gen::container<std::vector<std::uint8_t>>(length, rc::gen::arbitrary<std::uint8_t>());

        try {
            static_cast<void>(S::Struct::read(bytes));
            RC_FAIL("A struct was read from fewer bytes than its size");
        } catch (const DecodeError& error) {
            RC_ASSERT(error.kind() == DecodeError::Kind::out_of_range);
            RC_ASSERT(error.position() == 0U);
            RC_ASSERT(error.byte_length() == S::Struct::SIZE);
            RC_ASSERT(error.available() == length);
        }
    });
}

TYPED_TEST_P(GeneratedStruct, WritesAnArrayOfItAsTheirBytesOneAfterAnother) {
    check_property([] {
        using S = TypeParam;
        const auto items = *values::arrays(S::values(), 8);

        std::vector<std::uint8_t> expected;
        for (const auto& item : items) {
            const auto bytes = struct_bytes(scalars_of<S>(item));
            expected.insert(expected.end(), bytes.begin(), bytes.end());
        }
        RC_ASSERT(S::Struct::array_to_bytes(items) == expected);
    });
}

REGISTER_TYPED_TEST_SUITE_P(GeneratedStruct, IsWrittenInItsSizeAsItsScalarsLittleEndianOneAfterAnother,
                            ReadsBackFromItsBytesWhereverTheyLie, FailsWithTheDecodeErrorFromFewerBytesThanItsSize,
                            WritesAnArrayOfItAsTheirBytesOneAfterAnother);

}  // namespace tafla::test

#endif
