// Counts what each builder's call of each row allocates, over 20 calls after
// two: the bytes asked for and the allocations, per call, and the most bytes
// held at once during a call beyond those held before it. It replaces the
// global `operator new` and `operator delete`, which every builder allocates
// with, and measures what each allocation holds with `malloc_size()`. It
// prints each builder's size first. Arguments select rows by a part of their
// name.

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <new>
#include <string>
#include <vector>

#include <malloc/malloc.h>

#include "catalog.hpp"

namespace {

std::uint64_t allocations = 0;
std::uint64_t requested = 0;
std::uint64_t held = 0;
std::uint64_t most_held = 0;
bool counting = false;

/// Counts an allocation of `size` bytes asked for, which holds `pointer`
void counted(void* pointer, std::size_t size) {
    if (counting) {
        ++allocations;
        requested += size;
    }
    held += malloc_size(pointer);
    most_held = held > most_held ? held : most_held;
}

void* system_malloc(std::size_t size) {
    return malloc_zone_malloc(malloc_default_zone(), size == 0 ? 1 : size);
}

void* allocate(std::size_t size) {
    void* pointer = system_malloc(size);
    if (pointer == nullptr) {
        throw std::bad_alloc();
    }
    counted(pointer, size);
    return pointer;
}

void release(void* pointer) noexcept {
    if (pointer != nullptr) {
        held -= malloc_size(pointer);
        malloc_zone_free(malloc_zone_from_ptr(pointer), pointer);
    }
}

}  // namespace

// The C allocator, which the realloc variant grows its buffer with, counted
// as `operator new` is: a reallocation counts its new size
extern "C" {

void* malloc(std::size_t size) {
    void* pointer = system_malloc(size);
    if (pointer != nullptr) {
        counted(pointer, size);
    }
    return pointer;
}

void* calloc(std::size_t count, std::size_t size) {
    void* pointer = malloc_zone_calloc(malloc_default_zone(), count, size);
    if (pointer != nullptr) {
        counted(pointer, count * size);
    }
    return pointer;
}

void* realloc(void* pointer, std::size_t size) {
    if (pointer == nullptr) {
        return malloc(size);
    }
    const auto before = malloc_size(pointer);
    void* grown = malloc_zone_realloc(malloc_zone_from_ptr(pointer), pointer, size);
    if (grown != nullptr) {
        held -= before;
        counted(grown, size);
    }
    return grown;
}

void free(void* pointer) {
    release(pointer);
}
}

void* operator new(std::size_t size) {
    return allocate(size);
}

void* operator new[](std::size_t size) {
    return allocate(size);
}

void operator delete(void* pointer) noexcept {
    release(pointer);
}

void operator delete[](void* pointer) noexcept {
    release(pointer);
}

void operator delete(void* pointer, std::size_t /*size*/) noexcept {
    release(pointer);
}

void operator delete[](void* pointer, std::size_t /*size*/) noexcept {
    release(pointer);
}

int main(int argc, char** argv) {
    constexpr std::size_t calls = 20;
    std::vector<std::string> filters(argv + 1, argv + argc);

    std::printf(
        "# sizeof: main %zu, #212 %zu, this %zu, vector %zu, realloc %zu; NestedTable: main %zu, #212 %zu, this %zu\n",
        sizeof(tafla_main::TableBuilder), sizeof(tafla_212::TableBuilder), sizeof(tafla::TableBuilder),
        sizeof(tafla_vec::TableBuilder), sizeof(tafla_rea::TableBuilder), sizeof(tafla_main::NestedTable),
        sizeof(tafla_212::NestedTable), sizeof(tafla::NestedTable));
    std::printf("# row\tvariant\tbytes per call\tallocations per call\tmost held\n");

    const builder_rewrite::Inputs inputs;
    builder_rewrite::for_each_row(inputs, filters, [&](const builder_rewrite::Row& row) {
        for (const auto& variant : row.variants) {
            variant.loop(2);

            allocations = 0;
            requested = 0;
            std::uint64_t most = 0;
            counting = true;
            for (std::size_t call = 0; call < calls; ++call) {
                const auto before = held;
                most_held = held;
                variant.loop(1);
                most = most_held - before > most ? most_held - before : most;
            }
            counting = false;

            std::printf("%s\t%s\t%llu\t%.2f\t%llu\n", row.name.c_str(), variant.name.c_str(),
                        static_cast<unsigned long long>(requested / calls),
                        static_cast<double>(allocations) / static_cast<double>(calls),
                        static_cast<unsigned long long>(most));
        }
        std::fflush(stdout);
    });
    return 0;
}
