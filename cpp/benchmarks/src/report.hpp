#ifndef TAFLA_BENCHMARKS_REPORT_HPP
#define TAFLA_BENCHMARKS_REPORT_HPP

#include <array>
#include <string>
#include <vector>

#include "harness.hpp"

namespace tafla::benchmarks {
struct Result {
    std::string name;
    std::vector<Measurement> measurements;
};

/// One process's rounds in the schema of typescript/benchmarks/report.
void write_run(const std::string& path, const std::string& suite, const Options& options,
               const std::array<std::string, 2>& load, const std::vector<Result>& results);
}  // namespace tafla::benchmarks

#endif
