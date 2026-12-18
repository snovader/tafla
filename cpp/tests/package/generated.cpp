// Writes and reads a generated message with the installed headers, which the
// generated code includes as tafla/generated.hpp, without TableBuilder

#include "shapes/shapes.hpp"

#include <string_view>

bool reads_a_generated_message() {
    const auto bytes = shapes::PointFields{.x = 1.5, .y = -2.0, .id = 3, .name = "generated"}.serialize();

    const shapes::Point point(bytes);
    return point.id() == 3 && point.name() == std::string_view("generated");
}
