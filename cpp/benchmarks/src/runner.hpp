// Runs a program's benchmarks as its arguments select them, their variants
// interleaved, and prints each one's fastest round per call and its ratio to
// the first variant's, and the median round. See README.md for the method
// and options.

#ifndef TAFLA_BENCHMARKS_RUNNER_HPP
#define TAFLA_BENCHMARKS_RUNNER_HPP

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

#if defined(__unix__) || defined(__APPLE__)
#include <stdlib.h>
#endif

#include "harness.hpp"
#include "report.hpp"

namespace tafla::benchmarks {

/// Returns the load average, when the system has one
inline std::string load_average() {
#if defined(__unix__) || defined(__APPLE__)
    double load[3] = {};
    if (getloadavg(load, 3) == 3) {
        char text[96];
        std::snprintf(text, sizeof text, "load averages %.2f %.2f %.2f", load[0], load[1], load[2]);
        return text;
    }
#endif
    return "load averages unknown";
}

/// Microseconds, with three significant digits or more
inline std::string microseconds(double nanoseconds) {
    const double value = nanoseconds / 1000.0;
    char text[32];
    if (value >= 100) {
        std::snprintf(text, sizeof text, "%.1f", value);
    } else if (value >= 1) {
        std::snprintf(text, sizeof text, "%.3f", value);
    } else {
        const int digits = std::max(3, 2 - static_cast<int>(std::floor(std::log10(value))));
        std::snprintf(text, sizeof text, "%.*f", digits, value);
    }
    return text;
}

inline std::string ratio(double value, double reference) {
    const double ratio = value / reference;
    char text[32];
    if (ratio >= 100) {
        std::snprintf(text, sizeof text, "%.0f×", ratio);
    } else if (ratio >= 10) {
        std::snprintf(text, sizeof text, "%.1f×", ratio);
    } else if (ratio >= 0.1) {
        std::snprintf(text, sizeof text, "%.2f×", ratio);
    } else {
        std::snprintf(text, sizeof text, "%.2g×", ratio);
    }
    return text;
}

struct Arguments {
    std::vector<std::string> filters;
    Options options;
    bool markdown = false;
    std::string json;
};

inline Arguments parse(int argc, char** argv) {
    Arguments arguments;
    for (int index = 1; index < argc; ++index) {
        const std::string argument = argv[index];
        const auto value = [&]() -> std::string {
            if (index + 1 >= argc) {
                throw std::invalid_argument(argument + " needs a value");
            }
            return argv[++index];
        };

        if (argument == "--rounds") {
            arguments.options.rounds = std::stoul(value());
        } else if (argument == "--warmup-rounds") {
            arguments.options.warmup_rounds = std::stoul(value());
        } else if (argument == "--sample-ms") {
            arguments.options.sample_time =
                std::chrono::microseconds(static_cast<std::int64_t>(std::stod(value()) * 1000));
        } else if (argument == "--quick") {
            arguments.options = {3, 1, std::chrono::milliseconds(1)};
        } else if (argument == "--json") {
            arguments.json = value();
        } else if (argument == "--markdown") {
            arguments.markdown = true;
        } else {
            arguments.filters.push_back(argument);
        }
    }
    return arguments;
}

/// Whether a benchmark's name contains one of the filters, or there are none
inline bool selected(const Arguments& arguments, const std::string& name) {
    if (arguments.filters.empty()) {
        return true;
    }
    return std::any_of(arguments.filters.begin(), arguments.filters.end(),
                       [&name](const std::string& filter) { return name.find(filter) != std::string::npos; });
}

/// Times the selected benchmarks, printing each one's results as it ends, and
/// then the load average and, if asked, a row of the README's table for each
inline void run(const std::string& suite, const Arguments& arguments, std::vector<Benchmark> all) {
    const auto start = load_average();
    std::cout << "Start: " << start << "\n";
    std::vector<Result> results;
    for (auto& benchmark : all) {
        if (!selected(arguments, benchmark.name)) {
            continue;
        }

        auto measurements = measure(std::move(benchmark.variants), arguments.options);
        std::cout << benchmark.name << "\n";
        for (const auto& measurement : measurements) {
            const auto fastest = measurement.fastest();
            const auto median = measurement.median();
            std::cout << "  " << measurement.name << ": " << microseconds(fastest) << " µs ("
                      << ratio(fastest, measurements.front().fastest()) << "), median " << microseconds(median)
                      << " µs (+" << std::lround((median / fastest - 1) * 100) << "%)\n";
        }
        std::cout.flush();
        results.push_back({benchmark.name, std::move(measurements)});
    }

    const auto end = load_average();
    std::cout << "End: " << end << "\n";
    if (!arguments.json.empty()) {
        if (results.empty()) {
            throw std::invalid_argument("No matching benchmarks");
        }
        write_run(arguments.json, suite, arguments.options, {start, end}, results);
    }

    if (arguments.markdown) {
        std::cout << "\n";
        for (const auto& [name, measurements] : results) {
            std::cout << "| " << name;
            for (const auto& measurement : measurements) {
                std::cout << " | " << measurement.name << " " << microseconds(measurement.fastest());
                if (&measurement != &measurements.front()) {
                    std::cout << " (" << ratio(measurement.fastest(), measurements.front().fastest()) << ")";
                }
            }
            std::cout << " |\n";
        }
    }
}

}  // namespace tafla::benchmarks

#endif
