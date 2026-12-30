// Rounds floats to float16s in blocks on x86-64. Only the conversion of a
// block needs AVX2, so the rest of the program can target any x86-64 CPU.

#ifndef TAFLA_FLOAT16_BLOCKS_HPP
#define TAFLA_FLOAT16_BLOCKS_HPP

// When optimizing for size, GCC and Clang left the block loop scalar and
// slower than Float16(value).
#if defined(__x86_64__) && !defined(__OPTIMIZE_SIZE__) && !defined(TAFLA_FORCE_BYTE_SWAP) && defined(__has_builtin)
#if __has_builtin(__builtin_cpu_supports) && __has_cpp_attribute(gnu::target)
#define TAFLA_FLOAT16_AVX2 1
#endif
#endif

#if defined(TAFLA_FLOAT16_AVX2)

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <span>

#include "float16.hpp"

namespace tafla::detail::float16_blocks {

inline constexpr std::size_t kSize = 16;

inline bool supported() noexcept {
#if defined(__AVX2__)
    return true;
#else
    // The compiler runtime caches the CPU features at startup.
    return __builtin_cpu_supports("avx2");
#endif
}

// Reading a whole block before writing it can change which floats a
// writer reads when the caller's two spans overlap.
inline bool overlap(std::span<std::uint8_t> output, std::span<const float> values) noexcept {
    const auto less = std::less<const void*>{};
    return less(output.data(), values.data() + values.size()) && less(values.data(), output.data() + output.size());
}

/// Writes complete blocks and returns the number of floats converted.
/// A fixed block separate from the possibly unaligned output lets even
/// GCC at -O2 vectorize the shifts, which differ from lane to lane.
[[gnu::target("avx2"), gnu::noinline]]
inline std::size_t write(std::span<std::byte> output, std::span<const float> values) noexcept {
    const auto count = values.size() / kSize * kSize;
    for (std::size_t pos = 0; pos < count; pos += kSize) {
        std::array<Float16, kSize> block;
        for (std::size_t i = 0; i < kSize; ++i) {
            block[i] = round_float16_element(values[pos + i]);
        }
        std::memcpy(output.data() + pos * sizeof(Float16), block.data(), kSize * sizeof(Float16));
    }
    return count;
}

}  // namespace tafla::detail::float16_blocks

#endif

#endif
