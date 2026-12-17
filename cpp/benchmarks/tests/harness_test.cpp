#include <gtest/gtest.h>
#include <nlohmann/json.hpp>

#include <algorithm>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "harness.hpp"
#include "report.hpp"

namespace tafla::benchmarks {
namespace {

const Options quick{5, 1, std::chrono::microseconds(10)};

Variant example(std::string name) {
    return variant(std::move(name), [] { return 1; });
}

TEST(Harness, BalancesPositionsAndPredecessorsOverWholeRotations) {
    std::vector<Variant> variants;
    for (std::size_t count = 1; count <= 8; ++count) {
        variants.push_back(example(std::to_string(count)));
        const auto measured = measure(variants, quick);
        const auto total = measured.size();
        ASSERT_EQ(total, count + 1);
        EXPECT_TRUE(measured.back().aa);
        EXPECT_EQ(measured.back().name, "1 A/A");
        const auto rounds = measured.front().samples.size();
        ASSERT_GE(rounds, quick.rounds);
        EXPECT_EQ(rounds % (total % 2 == 0 ? total : 2 * total), 0U);
        std::vector<std::vector<std::size_t>> orders(rounds, std::vector<std::size_t>(total, total));
        for (std::size_t i = 0; i < total; ++i) {
            const auto& result = measured[i];
            ASSERT_EQ(result.samples.size(), rounds);
            ASSERT_EQ(result.positions.size(), rounds);
            EXPECT_GT(result.repetitions, 0U);
            std::vector<std::size_t> positions(total);
            for (std::size_t r = 0; r < rounds; ++r) {
                const auto position = result.positions[r];
                ASSERT_LT(position, total);
                ASSERT_EQ(orders[r][position], total);
                orders[r][position] = i;
                ++positions[position];
            }
            EXPECT_EQ(positions, std::vector<std::size_t>(total, rounds / total));
        }
        std::vector<std::vector<std::size_t>> follows(total, std::vector<std::size_t>(total));
        for (const auto& order : orders) {
            for (std::size_t i = 1; i < total; ++i) {
                ++follows[order[i - 1]][order[i]];
            }
        }
        for (std::size_t i = 0; i < total; ++i) {
            for (std::size_t j = 0; j < total; ++j) {
                EXPECT_EQ(follows[i][j], i == j ? 0U : rounds / total);
            }
        }
    }
}

TEST(Harness, RecordsTheExistingReferenceCopyAndKeepsRoundOrder) {
    const auto results = measure({example("a"), example("b A/A"), example("a A/A")}, quick);
    ASSERT_EQ(results.size(), 3U);
    const auto path = std::filesystem::path(testing::TempDir()) / "tafla-benchmark-rounds.json";
    write_run(path.string(), "example", quick, {"start", "end"}, {{"quoted \"name\"", results}});
    const auto run = nlohmann::json::parse(std::ifstream(path));
    std::filesystem::remove(path);

    EXPECT_EQ(run.at("schema"), 2);
    EXPECT_EQ(run.at("options").at("sampleTime"), 0.01);
    const auto& group = run.at("groups").at(0);
    EXPECT_EQ(group.at("name"), "quoted \"name\"");
    const auto& variants = group.at("variants");
    EXPECT_EQ(variants.at(1).at("aa"), false);
    EXPECT_EQ(variants.at(2).at("aa"), true);
    EXPECT_EQ(variants.at(2).at("samples"), results[2].samples);
    EXPECT_EQ(variants.at(2).at("positions"), results[2].positions);
}
}  // namespace
}  // namespace tafla::benchmarks
