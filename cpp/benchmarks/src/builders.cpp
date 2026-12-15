// Times every benchmark of the suite of nested builders, its shapes and then
// the table shapes, its variants interleaved, and prints each one's fastest
// round per call and its ratio to the builders moved into their parents, and
// the median round. It takes the comparison's arguments, and `--long`, which
// adds the long shape. See README.md for the suite.

#include <algorithm>
#include <iterator>
#include <string_view>
#include <vector>

#include "nested_builders.hpp"
#include "runner.hpp"
#include "table_shapes.hpp"

int main(int argc, char** argv) {
    using namespace tafla::benchmarks;

    // `--long` is this program's own, which the runner's arguments don't take
    bool long_rows = false;
    std::vector<char*> rest;
    for (int index = 0; index < argc; ++index) {
        if (index > 0 && std::string_view(argv[index]) == "--long") {
            long_rows = true;
        } else {
            rest.push_back(argv[index]);
        }
    }

    const auto arguments = parse(static_cast<int>(rest.size()), rest.data());
    print_load("before");

    const auto shapes = nested_builder_shapes(long_rows);
    const auto tables = table_shapes();
    auto all = nested_builder_benchmarks(shapes);
    std::ranges::move(table_shape_benchmarks(tables), std::back_inserter(all));

    run(arguments, all);
    return 0;
}
