#include "report.hpp"

#include <nlohmann/json.hpp>

#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <fstream>
#include <thread>

namespace tafla::benchmarks {
namespace {

std::string environment(const char* name) {
    const auto* value = std::getenv(name);
    return value == nullptr ? "" : value;
}

}  // namespace

void to_json(nlohmann::json& json, const Measurement& measurement) {
    json = {{"name", measurement.name},
            {"aa", measurement.aa},
            {"repetitions", measurement.repetitions},
            {"samples", measurement.samples},
            {"positions", measurement.positions}};
}

void to_json(nlohmann::json& json, const Result& result) {
    json = {{"name", result.name}, {"variants", result.measurements}};
}

void write_run(const std::string& path, const std::string& suite, const Options& options,
               const std::array<std::string, 2>& load, const std::vector<Result>& results) {
    const auto ms = std::chrono::duration<double, std::milli>(options.sample_time).count();
    const nlohmann::json run = {
        {"schema", 2},
        {"suite", suite},
        {"revision", environment("TAFLA_REVISION")},
        {"build", environment("TAFLA_BUILD")},
        {"runtime",
         {{"name", "C++"},
          {"version", TAFLA_COMPILER},
          {"platform", TAFLA_PLATFORM},
          {"arch", TAFLA_ARCH},
          {"cpus", std::max(1U, std::thread::hardware_concurrency())}}},
        {"options", {{"rounds", options.rounds}, {"warmupRounds", options.warmup_rounds}, {"sampleTime", ms}}},
        {"load", load},
        {"groups", results}};

    std::ofstream file;
    file.exceptions(std::ios::failbit | std::ios::badbit);
    file.open(path);
    file << run;
    file.close();
}
}  // namespace tafla::benchmarks
