// A setter that throws leaves its builder as it was, even when an allocation
// fails partway through it, and a builder allocates in proportion to its
// table. The test replaces the global `operator new`, so that it can fail
// each allocation of a setter in turn, or the allocation that takes more
// bytes in all than a budget, and count the allocations still live. It
// replaces every other unaligned form of `new` and `delete` too, so that
// memory from any of them is freed by its own, as AddressSanitizer checks.

#include <gtest/gtest.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <new>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include <tafla/tafla.hpp>

namespace {

/// The allocations left before one fails, or -1 while none is to fail
long allocations_left = -1;

/// The bytes that allocations may yet ask for in all before one fails, or
/// `SIZE_MAX` while they're unlimited
std::size_t bytes_left = SIZE_MAX;

/// The allocations not yet freed
long live_allocations = 0;

}  // namespace

void* operator new(std::size_t size) {
    if (bytes_left != SIZE_MAX) {
        if (size > bytes_left) {
            throw std::bad_alloc();
        }
        bytes_left -= size;
    }
    if (allocations_left == 0) {
        allocations_left = -1;
        throw std::bad_alloc();
    }
    if (allocations_left > 0) {
        --allocations_left;
    }

    // NOLINTNEXTLINE(cppcoreguidelines-no-malloc): this is the allocator
    if (void* allocated = std::malloc(size == 0 ? 1 : size)) {
        ++live_allocations;
        return allocated;
    }
    throw std::bad_alloc();
}

// GCC sees the pointers that `new` expressions return, which this allocator
// takes from `std::malloc()`, freed with `std::free()`, as a mismatch
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC diagnostic ignored "-Wmismatched-new-delete"
#endif

void* operator new[](std::size_t size) {
    return ::operator new(size);
}

void* operator new(std::size_t size, const std::nothrow_t& /*nothrow*/) noexcept {
    try {
        return ::operator new(size);
    } catch (const std::bad_alloc&) {
        return nullptr;
    }
}

void* operator new[](std::size_t size, const std::nothrow_t& nothrow) noexcept {
    return ::operator new(size, nothrow);
}

void operator delete(void* allocated) noexcept {
    if (allocated != nullptr) {
        --live_allocations;
    }
    std::free(allocated);  // NOLINT(cppcoreguidelines-no-malloc)
}

void operator delete(void* allocated, std::size_t /*size*/) noexcept {
    ::operator delete(allocated);
}

void operator delete(void* allocated, const std::nothrow_t& /*nothrow*/) noexcept {
    ::operator delete(allocated);
}

void operator delete[](void* allocated) noexcept {
    ::operator delete(allocated);
}

void operator delete[](void* allocated, std::size_t /*size*/) noexcept {
    ::operator delete(allocated);
}

void operator delete[](void* allocated, const std::nothrow_t& /*nothrow*/) noexcept {
    ::operator delete(allocated);
}

namespace tafla::test {
namespace {

/// Fails the allocation after `allocations` more, when it's called
class Arm {
public:
    explicit Arm(long allocations) noexcept : allocations_(allocations) {}

    void operator()() const noexcept {
        allocations_left = allocations_;
    }

private:
    long allocations_;
};

/// Sets a field of `parent`, after preparing its value and then calling
/// `arm()`, so that only the setter's allocations fail
using Setter = void (*)(TableBuilder& parent, const Arm& arm);

/// A builder of a table without a header, which owns a string and an array
TableBuilder owning() {
    TableBuilder builder(2, TableLayout());
    builder.set_string(std::string(40, 's'));
    builder.set_float64_array(std::vector<double>{1.5, -0.0});
    return builder;
}

/// A builder of a sized table, which is nested as its own bytes
TableBuilder sized() {
    TableBuilder builder(1, TableLayout().sized());
    builder.set_string(std::string(40, 'z'));
    return builder;
}

const std::vector<Setter> setters{
    [](TableBuilder& parent, const Arm& arm) {
        std::string value(40, 's');
        arm();
        parent.set_string(std::move(value));
    },
    [](TableBuilder& parent, const Arm& arm) {
        std::vector<std::uint16_t> values{1, 2, 3};
        arm();
        parent.set_uint16_array(std::move(values));
    },
    [](TableBuilder& parent, const Arm& arm) {
        Bools values{true, false, true};
        arm();
        parent.set_bool_array(std::move(values));
    },
    [](TableBuilder& parent, const Arm& arm) {
        std::vector<Float16> values{Float16(1.5F), Float16(-0.0F)};
        arm();
        parent.set_float16_array(std::move(values));
    },
    // Both short and long arrays of floats rounded into float16s that
    // the builder allocates and owns
    [](TableBuilder& parent, const Arm& arm) {
        const std::vector<float> values{1.5F, -0.0F, 65520.0F};
        arm();
        parent.set_float16_array(values);
    },
    [](TableBuilder& parent, const Arm& arm) {
        const std::vector<float> values(47, 0.1F);
        arm();
        parent.set_float16_array(values);
    },
    [](TableBuilder& parent, const Arm& arm) {
        std::vector<std::uint8_t> bytes{1, 2, 3, 4};
        arm();
        parent.set_struct_array(std::move(bytes), 2, Alignment::two);
    },
    [](TableBuilder& parent, const Arm& arm) {
        std::vector<std::string> strings{"a", std::string(40, 's'), ""};
        arm();
        parent.set_string_vector(std::move(strings));
    },
    [](TableBuilder& parent, const Arm& arm) {
        auto nested = owning();
        arm();
        parent.set_table(std::move(nested));
    },
    [](TableBuilder& parent, const Arm& arm) {
        TableBuilder nested(1, TableLayout());
        nested.set_vector(32, 1, [](std::size_t, TableBuilder::Item& item) { item.set_string(std::string(40, 's')); });
        arm();
        parent.set_table(std::move(nested));
    },
    [](TableBuilder& parent, const Arm& arm) {
        const auto nested = owning();
        arm();
        parent.set_table(nested);
    },
    [](TableBuilder& parent, const Arm& arm) {
        const auto nested = sized();
        arm();
        parent.set_table(nested);
    },
    [](TableBuilder& parent, const Arm& arm) {
        auto bytes = owning().to_bytes();
        arm();
        parent.set_table(std::move(bytes));
    },
    [](TableBuilder& parent, const Arm& arm) {
        const auto borrowed = owning();
        std::vector<NestedTable> items;
        items.emplace_back(owning());
        items.emplace_back(borrowed);
        items.emplace_back(sized());
        items.emplace_back(owning().to_bytes());
        items.emplace_back(owning().to_bytes().to_vector());
        items.emplace_back(owning());
        arm();
        parent.set_vector(std::move(items));
    },
};

/// The parent of the field that `set` sets, between two others. The first
/// leaves the field's padding to it and owns a value that a failed setter
/// must keep.
TableBuilder parent_before() {
    TableBuilder parent(3, TableLayout());
    parent.set_string(std::string(41, 'p'));
    return parent;
}

Bytes parent_after(TableBuilder& parent, Setter set) {
    set(parent, Arm(-1));
    parent.set_string(std::string(30, 'a'));
    return parent.to_bytes();
}

TEST(ExceptionSafety, ASetterWhoseAllocationFailsLeavesTheBuilderAsItWas) {
    for (std::size_t setter = 0; setter < setters.size(); ++setter) {
        const auto set = setters[setter];
        auto unfailed = parent_before();
        const auto expected = parent_after(unfailed, set);

        // Each allocation in turn, until the setter makes no more
        for (long allocations = 0;; ++allocations) {
            auto parent = parent_before();
            const auto length = parent.byte_length();
            const auto alignment = parent.alignment();

            bool failed = false;
            try {
                set(parent, Arm(allocations));
            } catch (const std::bad_alloc&) {
                failed = true;
            }
            allocations_left = -1;

            if (!failed) {
                parent.set_string(std::string(30, 'a'));
                EXPECT_EQ(parent.to_bytes(), expected) << "setter " << setter;
                break;
            }

            EXPECT_EQ(parent.byte_length(), length) << "setter " << setter << ", allocation " << allocations;
            EXPECT_EQ(parent.alignment(), alignment) << "setter " << setter << ", allocation " << allocations;
            EXPECT_EQ(parent_after(parent, set), expected) << "setter " << setter << ", allocation " << allocations;
        }
    }
}

/// The two setters of an array of structs, the one that views its bytes and
/// the one that owns them, each of which records two fields, three words
const std::vector<Setter> struct_array_setters{
    [](TableBuilder& builder, const Arm& arm) {
        static const std::vector<std::uint8_t> bytes{1, 2, 3, 4, 5, 6};
        arm();
        builder.set_struct_array(bytes, 2, Alignment::two);
    },
    [](TableBuilder& builder, const Arm& arm) {
        std::vector<std::uint8_t> bytes{1, 2, 3, 4, 5, 6};
        arm();
        builder.set_struct_array(std::move(bytes), 2, Alignment::two);
    },
};

/// A builder of a table of `fields` fields, of which it sets `scalars`
/// uint8s and then `arrays` arrays of structs, which `set` sets
TableBuilder struct_arrays(std::size_t fields, std::size_t scalars, std::size_t arrays, Setter set) {
    TableBuilder builder(fields, TableLayout());
    for (std::size_t scalar = 0; scalar < scalars; ++scalar) {
        builder.set_uint8(7);
    }
    for (std::size_t array = 0; array < arrays; ++array) {
        set(builder, Arm(-1));
    }
    return builder;
}

/// Fails each allocation in turn of setting the array of structs at `array`
/// of a table of `scalars` scalars and `arrays` arrays, until the setter
/// makes no more, and checks that the builder is left as it was, and then
/// writes `expected` once that array and the others are set
void fail_struct_array_allocations(Setter set, std::size_t scalars, std::size_t arrays, std::size_t array,
                                   const Bytes& expected) {
    for (long allocations = 0;; ++allocations) {
        auto builder = struct_arrays(scalars + arrays, scalars, array, set);
        const auto length = builder.byte_length();

        bool failed = false;
        try {
            set(builder, Arm(allocations));
        } catch (const std::bad_alloc&) {
            failed = true;
        }
        allocations_left = -1;

        const auto at = ::testing::Message() << scalars << " scalars, " << arrays << " arrays, array " << array
                                             << ", allocation " << allocations;
        if (failed) {
            EXPECT_EQ(builder.byte_length(), length) << at;
            set(builder, Arm(-1));
        }
        for (std::size_t after = array + 1; after < arrays; ++after) {
            set(builder, Arm(-1));
        }
        EXPECT_EQ(builder.to_bytes(), expected) << at;

        if (!failed) {
            return;
        }
    }
}

/// An array of structs, in a table of a few scalars and any number of them,
/// leaves the builder as it was when an allocation that setting it makes
/// fails, wherever in the table the builder's room for its fields runs out,
/// whether it views its bytes or owns them. Its three words follow 1 to 3
/// scalars of a word each, so that the room runs out at each of them.
TEST(ExceptionSafety, AnArrayOfStructsWhoseAllocationFailsLeavesTheBuilderAsItWasAtAnyField) {
    for (std::size_t setter = 0; setter < struct_array_setters.size(); ++setter) {
        SCOPED_TRACE(::testing::Message() << "setter " << setter);
        const auto set = struct_array_setters[setter];

        for (std::size_t scalars = 1; scalars <= 3; ++scalars) {
            for (std::size_t arrays = 1; arrays <= 24; ++arrays) {
                const auto expected = struct_arrays(scalars + arrays, scalars, arrays, set).to_bytes();
                for (std::size_t array = 0; array < arrays; ++array) {
                    fail_struct_array_allocations(set, scalars, arrays, array, expected);
                }
            }
        }
    }
}

/// Fails the allocation that takes the bytes allocated while it lives past
/// `bytes`, freed or not
class AllocationBudget {
public:
    explicit AllocationBudget(std::size_t bytes) noexcept {
        bytes_left = bytes;
    }

    AllocationBudget(const AllocationBudget&) = delete;
    AllocationBudget& operator=(const AllocationBudget&) = delete;

    ~AllocationBudget() {
        bytes_left = SIZE_MAX;
    }
};

/// Each level owns a string, so copying either the fields or their owners
/// into each new parent would take space quadratic in the depth. Count all
/// allocations, including the strings, their owners and the output bytes.
TEST(Allocation, AChainOfMovedBuildersAllocatesInProportionToItsTable) {
    constexpr std::uint32_t depth = 2'000;
    // One uint32 at the bottom, then three offsets, a string and a uint32 per level
    constexpr std::size_t length = 8 + depth * (3 * 4 + 4 + 100 + 4);
    constexpr std::size_t allowed = 8 * length;
    const std::string value(100, 's');

    Bytes bytes;
    try {
        const AllocationBudget budget(allowed);
        TableBuilder child(1, TableLayout());
        child.set_uint32(0);
        for (std::uint32_t level = 1; level <= depth; ++level) {
            TableBuilder parent(3, TableLayout());
            parent.set_string(std::string(value));
            parent.set_table(std::move(child));
            parent.set_uint32(level);
            child = std::move(parent);
        }
        bytes = child.to_bytes();
    } catch (const std::bad_alloc&) {
        FAIL() << "Recording and writing the chain allocated more than " << allowed << " bytes in all";
    }

    ASSERT_EQ(bytes.size(), length);
    const TableReader reader(bytes, TableLayout());
    std::size_t table = 0;
    for (auto level = depth; level > 0; --level) {
        ASSERT_EQ(reader.get_string(reader.field_offset(table, 0)), value);
        ASSERT_EQ(reader.get_uint32(reader.field_offset(table, 2)), level);
        table = reader.field_offset(table, 1);
    }
    EXPECT_EQ(reader.get_uint32(reader.field_offset(table, 0)), 0U);
}

/// A vector recorded in place whose first item is far longer than the
/// others, here a vector of 5,000 strings of 200 bytes before 9,999 items of
/// one byte, allocates in proportion to the fields that it records, rather
/// than making room for 9,999 more items as long as the first. The budget is
/// this table's: recording and writing its 1.15 MB allocated 2.95 times its
/// bytes in all on a 64-bit host when this test was written, so that 4
/// times them fails an over-reservation of 2 or 4 times. It's no bound of
/// the builder's, whose allocations follow the fields recorded rather than
/// the bytes written: the same vector of shorter strings takes more times
/// its table's bytes.
TEST(Allocation, AVectorOfUnevenItemsAllocatesInProportionToItsTable) {
    constexpr std::size_t length = 1'150'011;
    constexpr std::size_t allowed = 4 * length;
    const std::string string(200, 's');

    std::size_t written = 0;
    try {
        const AllocationBudget budget(allowed);

        TableBuilder builder(1, TableLayout());
        builder.set_vector(10'000, 1, [&](std::size_t index, TableBuilder::Item& item) {
            if (index == 0) {
                item.set_vector(5'000, 1, [&](std::size_t, TableBuilder::Item& inner) {
                    inner.set_string(std::string_view(string));
                });
            } else {
                item.set_uint8(1);
            }
        });
        written = builder.to_bytes().size();
    } catch (const std::bad_alloc&) {
        FAIL() << "Recording and writing the table allocated more than " << allowed << " bytes in all";
    }
    EXPECT_EQ(written, length);
}

/// A vector recorded in place stops at the item that makes its table too
/// long, without calling `fill` for the items after it, and throws with the
/// length up to that item: here 10,000 items of an array of 1,000 bytes, in a
/// table of `uint16` offsets that 45 of them fit in
TEST(Allocation, AVectorInPlaceStopsAtTheItemThatMakesItTooLong) {
    const auto layout = TableLayout().with_offset_type(OffsetType::uint16);
    const std::vector<std::uint8_t> array(1'000);

    TableBuilder builder(1, layout);
    std::size_t calls = 0;
    std::optional<BuildError> error;
    try {
        builder.set_vector(10'000, 1, [&](std::size_t, TableBuilder::Item& item) {
            ++calls;
            item.set_uint8_array(std::span(array));
        });
    } catch (const BuildError& thrown) {
        error = thrown;
    }

    // The offset, the count and the ends, then 46 items of an offset and an
    // array of a count and 1,000 bytes
    const std::uint64_t length = 2 + 2 + (10'000 * 2) + (46 * (2 + 2 + 1'000));
    ASSERT_TRUE(error.has_value());
    EXPECT_EQ(error->kind(), BuildError::Kind::too_long);
    EXPECT_EQ(error->index(), 0U);
    EXPECT_EQ(error->length(), length);
    EXPECT_EQ(calls, 46U);
    builder.set_vector(0, 0, [](std::size_t, TableBuilder::Item&) {});
    EXPECT_EQ(builder.to_bytes().to_vector(), (std::vector<std::uint8_t>{2, 0, 0, 0}));
}

/// Items that make a vector too long throw at the item that makes it too
/// long, with the length up to that item, or what that item throws, without
/// the builder keeping their fields: here 30,000 items of 30 strings of 200
/// bytes, which would make 184 MB in a table of `uint16` offsets. The first
/// item makes it too long on its own, or, when its strings are empty, fits,
/// and the second makes the vector too long.
TEST(Allocation, AVectorOfItemsTooLongThrowsWithoutKeepingThem) {
    // What `fill` throws, which no error of the builder's is, so that only it
    // matches
    struct CallerError {};

    constexpr std::size_t count = 30'000;
    constexpr std::size_t fields = 30;
    const auto layout = TableLayout().with_offset_type(OffsetType::uint16);
    const std::string value(200, 'a');

    for (const bool first_empty : {false, true}) {
        const auto fill = [&value, first_empty](std::size_t throwing) {
            return [&value, first_empty, throwing](std::size_t index, TableBuilder::Item& item) {
                if (index == throwing) {
                    throw CallerError();
                }
                const auto string = first_empty && index == 0 ? std::string_view() : std::string_view(value);
                for (std::size_t field = 0; field < fields; ++field) {
                    item.set_string(string);
                }
            };
        };

        TableBuilder builder(1, layout);
        std::optional<BuildError> error;
        try {
            const AllocationBudget budget(std::size_t{1} << 20U);
            builder.set_vector(count, fields, fill(count));
        } catch (const BuildError& thrown) {
            error = thrown;
        } catch (const std::bad_alloc&) {
            FAIL() << "Recording the items allocated more than 1 MiB in all, first empty: " << first_empty;
        }

        // The offset, the count and the ends, then the items up to the one
        // that makes the table too long, of 30 offsets and 30 strings of a
        // count and 200 bytes, or none in the first
        const std::size_t too_long = first_empty ? 1 : 0;
        const std::uint64_t length =
            2 + 2 + (count * 2) + (fields * (2 + 2 + 200)) + (first_empty ? fields * (2 + 2) : 0);
        ASSERT_TRUE(error.has_value()) << "first empty: " << first_empty;
        EXPECT_EQ(error->kind(), BuildError::Kind::too_long) << "first empty: " << first_empty;
        EXPECT_EQ(error->index(), 0U) << "first empty: " << first_empty;
        EXPECT_EQ(error->length(), length) << "first empty: " << first_empty;

        EXPECT_THROW(builder.set_vector(count, fields, fill(too_long)), CallerError);
        builder.set_vector(0, 0, [](std::size_t, TableBuilder::Item&) {});
        EXPECT_EQ(builder.to_bytes().to_vector(), (std::vector<std::uint8_t>{2, 0, 0, 0}));
    }
}

/// Items that make a vector too long don't keep the values that they move
/// into the builder either: here the same 30,000 items, whose strings each
/// take two allocations, their bytes and the builder's hold of them, which
/// the vector would keep 1.8 million of. Each string is allocated anew, so
/// the allocations still live, rather than a budget of them all, show it.
TEST(Allocation, AVectorOfOwnedItemsTooLongThrowsWithoutKeepingTheirValues) {
    constexpr std::size_t count = 30'000;
    constexpr std::size_t fields = 30;
    const auto layout = TableLayout().with_offset_type(OffsetType::uint16);

    for (const bool first_empty : {false, true}) {
        TableBuilder builder(1, layout);
        const auto before = live_allocations;
        long most_live = 0;
        const auto fill = [&](std::size_t index, TableBuilder::Item& item) {
            most_live = (std::max)(most_live, live_allocations - before);
            const std::size_t length = first_empty && index == 0 ? 0 : 200;
            for (std::size_t field = 0; field < fields; ++field) {
                item.set_string(std::string(length, 'a'));
            }
        };

        std::optional<BuildError> error;
        try {
            builder.set_vector(count, fields, fill);
        } catch (const BuildError& thrown) {
            error = thrown;
        }

        ASSERT_TRUE(error.has_value()) << "first empty: " << first_empty;
        EXPECT_EQ(error->kind(), BuildError::Kind::too_long) << "first empty: " << first_empty;
        EXPECT_LT(most_live, 1'000) << "first empty: " << first_empty;
    }
}

}  // namespace
}  // namespace tafla::test
