// Times every benchmark of the suite of nested builders, its variants
// interleaved, and prints each one's fastest round per call and its ratio to
// the builders moved into their parents, and the median round. It takes the
// comparison's arguments, and `--long`, which adds the long shapes. See
// README.md for the suite.

#include <string_view>
#include <vector>

#include "nested_builders.hpp"
#include "runner.hpp"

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
    run(arguments, nested_builder_benchmarks(shapes));
    return 0;
}
