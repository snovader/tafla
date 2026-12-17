// Writes and reads a table with the installed headers

#include <tafla/tafla.hpp>

// In generated.cpp, which includes generated code alone
bool reads_a_generated_message();

int main() {
    tafla::TableBuilder builder(1, tafla::TableLayout());
    builder.set_string("installed");
    const auto bytes = builder.to_bytes();

    const tafla::TableReader reader(bytes, tafla::TableLayout());
    return reader.get_string(reader.root_offset(0)) == "installed" && reads_a_generated_message() ? 0 : 1;
}
