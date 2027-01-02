// Times every benchmark of the comparison, its codecs interleaved, and prints
// each one's fastest round per call and its ratio to tafla's, and the median
// round. See README.md for the method and options.

#include <string_view>

#include "moved_chain.hpp"
#include "runner.hpp"
#include "suite.hpp"

int main(int argc, char** argv) {
    using namespace tafla::benchmarks;

    if (argc > 1 && std::string_view(argv[1]) == "--chain") {
        run("chain", parse(argc - 1, argv + 1), {moved_chain_benchmark()});
        return 0;
    }

    const auto arguments = parse(argc, argv);
    const Inputs inputs;
    run("comparison", arguments, benchmarks(inputs));
    return 0;
}
