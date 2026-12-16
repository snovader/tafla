// Times variants of a benchmark interleaved, as the TypeScript and Java
// comparisons do

#ifndef TAFLA_BENCHMARKS_HARNESS_HPP
#define TAFLA_BENCHMARKS_HARNESS_HPP

#include <algorithm>
#include <chrono>
#include <cstddef>
#include <functional>
#include <limits>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace tafla::benchmarks {

/// Keeps a value alive, so that the compiler can't eliminate the work that
/// made it
template <class T>
inline void keep(const T& value) {
#if defined(__GNUC__) || defined(__clang__)
    asm volatile("" : : "r,m"(&value) : "memory");
#else
    static_cast<void>(value);
#endif
}

/// Hides where a pointer points, so that the compiler can't fold a constant
/// input into the code that reads it
template <class T>
inline T* opaque(T* pointer) {
#if defined(__GNUC__) || defined(__clang__)
    asm volatile("" : "+r"(pointer));
#endif
    return pointer;
}

/// A variant of a benchmark: a loop of its calls, compiled for its call alone,
/// that runs a number of repetitions and frees each call's result in the loop,
/// as a caller frees its bytes
struct Variant {
    std::string name;
    std::function<void(std::size_t)> loop;
};

template <class Call>
Variant variant(std::string name, Call call) {
    return {std::move(name), [call](std::size_t repetitions) {
                for (std::size_t repetition = 0; repetition < repetitions; ++repetition) {
                    const auto result = call();
                    keep(result);
                }
            }};
}

/// A benchmark: the variants that are timed against each other, the first of
/// which the others' ratios compare with
struct Benchmark {
    std::string name;
    std::vector<Variant> variants;
};

struct Options {
    std::size_t rounds = 30;
    std::size_t warmup_rounds = 5;
    /// The time that one round of one variant should take
    std::chrono::nanoseconds sample_time = std::chrono::milliseconds(10);
};

struct Measurement {
    std::string name;
    bool aa;
    std::size_t repetitions;
    /// Nanoseconds per call and position in the round, in measurement order.
    std::vector<double> samples;
    std::vector<std::size_t> positions;

    double fastest() const {
        return *std::min_element(samples.begin(), samples.end());
    }

    double median() const {
        auto sorted = samples;
        std::sort(sorted.begin(), sorted.end());
        return sorted[sorted.size() / 2];
    }
};

namespace detail {

using Clock = std::chrono::steady_clock;

/// The time per call of one round of `repetitions` calls, in nanoseconds
inline double time_round(const Variant& variant, std::size_t repetitions) {
    const auto start = Clock::now();
    variant.loop(repetitions);
    const auto elapsed = std::chrono::duration<double, std::nano>(Clock::now() - start).count();
    return elapsed / static_cast<double>(repetitions);
}

/// The repetitions of a call of `nanoseconds` that take about `sample_time`
inline std::size_t repetitions_of(double nanoseconds, std::chrono::nanoseconds sample_time) {
    const auto repetitions = static_cast<double>(sample_time.count()) / std::max(nanoseconds, 0.01);
    return std::max<std::size_t>(1, static_cast<std::size_t>(repetitions));
}

/// The repetitions that make one round of the variant's first calls take
/// about `sample_time`, doubling them until a round takes a quarter of it
inline std::size_t calibrate(const Variant& variant, std::chrono::nanoseconds sample_time) {
    for (std::size_t repetitions = 1;; repetitions *= 2) {
        const auto start = Clock::now();
        variant.loop(repetitions);
        const auto elapsed = Clock::now() - start;

        if (elapsed >= sample_time / 4 || repetitions >= (std::size_t{1} << 30)) {
            const auto per_call =
                std::chrono::duration<double, std::nano>(elapsed).count() / static_cast<double>(repetitions);
            return repetitions_of(per_call, sample_time);
        }
    }
}

/// Williams' design. Shift 0, 1, n-1, 2, n-2, ... through all n labels.
/// For odd n the reversed orders supply the other half of the ordered pairs.
inline std::vector<std::vector<std::size_t>> rotation(std::size_t count) {
    const auto rounds = count % 2 == 0 ? count : 2 * count;
    std::vector<std::vector<std::size_t>> orders(rounds, std::vector<std::size_t>(count));
    for (std::size_t shift = 0; shift < count; ++shift) {
        for (std::size_t position = 0; position < count; ++position) {
            const auto offset = position % 2 == 0 ? count - position / 2 : (position + 1) / 2;
            orders[shift][position] = (offset + shift) % count;
        }
        if (count % 2 != 0) {
            std::reverse_copy(orders[shift].begin(), orders[shift].end(), orders[count + shift].begin());
        }
    }
    return orders;
}

}  // namespace detail

/// Time each variant once per round, in whole rotations so each position
/// and each predecessor within a round occur equally often. Some suites
/// already supply the reference's A/A loop, with its own inputs. Keep it
/// and any secondary controls, such as tafla-gen A/A on the item reads.
inline std::vector<Measurement> measure(std::vector<Variant> variants, const Options& options) {
    if (variants.empty() || options.rounds == 0 || options.sample_time.count() <= 0) {
        throw std::invalid_argument("Expected variants, positive rounds and positive sample time");
    }

    const auto copy = variants.front().name + " A/A";
    if (std::ranges::find(variants, copy, &Variant::name) == variants.end()) {
        variants.push_back({copy, variants.front().loop});
    }
    const auto orders = detail::rotation(variants.size());
    if (options.rounds > std::numeric_limits<std::size_t>::max() - (orders.size() - 1)) {
        throw std::invalid_argument("Too many rounds");
    }
    const auto count = ((options.rounds - 1) / orders.size() + 1) * orders.size();
    std::vector<Measurement> results;
    for (const auto& variant : variants) {
        const auto repetitions = detail::calibrate(variant, options.sample_time);
        results.push_back({variant.name, variant.name == copy, repetitions, {}, {}});
        results.back().samples.reserve(count);
        results.back().positions.reserve(count);
    }

    const auto rounds = [&](std::size_t number) {
        for (std::size_t round = 0; round < number; ++round) {
            const auto& order = orders[round % orders.size()];
            for (std::size_t position = 0; position < order.size(); ++position) {
                const auto index = order[position];
                auto& result = results[index];
                result.samples.push_back(detail::time_round(variants[index], result.repetitions));
                result.positions.push_back(position);
            }
        }
    };
    if (options.warmup_rounds > 0) {
        rounds(options.warmup_rounds);
        for (auto& result : results) {
            result.repetitions = detail::repetitions_of(result.fastest(), options.sample_time);
            result.samples.clear();
            result.positions.clear();
        }
    }
    rounds(count);
    return results;
}

}  // namespace tafla::benchmarks

#endif
