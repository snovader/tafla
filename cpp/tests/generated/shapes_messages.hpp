// The messages and structs of `schemas/shapes.tafla`, which the conformance
// suite's `shapes.json` has cases of too

#ifndef TAFLA_TEST_GENERATED_SHAPES_MESSAGES_HPP
#define TAFLA_TEST_GENERATED_SHAPES_MESSAGES_HPP

#include <rapidcheck.h>

#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "common/strategy.hpp"
#include "common/values.hpp"
#include "messages.hpp"
#include "shapes/shapes.hpp"

namespace tafla::test::shapes_messages {

// Structs

struct Sample : StructEntry<shapes::Sample> {
    static constexpr std::string_view kName = "Sample";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(values::integers<std::uint32_t>(), strategy::float32(), strategy::float32());
    }

    static void push_scalars(const Struct& sample, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{sample.key}, {sample.a}, {sample.b}});
    }
};

/// A task's step, whose enums are any integers of their types, most of
/// which the schema doesn't name
struct Step : StructEntry<shapes::Step> {
    static constexpr std::string_view kName = "Step";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(values::enums<shapes::State>(), values::enums<shapes::Priority>(),
                                          values::integers<std::uint32_t>());
    }

    static void push_scalars(const Struct& step, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(),
                       {{std::to_underlying(step.state)}, {std::to_underlying(step.priority)}, {step.seconds}});
    }
};

// Messages

template <class Reader, class Fields>
struct ShapesMessage : Message<Reader, Fields> {
    static constexpr std::string_view kSchema = "shapes";
};

struct Point : ShapesMessage<shapes::Point, shapes::PointFields> {
    static constexpr std::string_view kName = "Point";

    struct Values {
        double x;
        double y;
        std::int64_t id;
        std::string name;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(strategy::float64(), strategy::float64(), values::integers<std::int64_t>(),
                                          values::strings());
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.x = values.x, .y = values.y, .id = values.id, .name = values.name});
    }

    static std::vector<Field> describe(const Fields& point) {
        return {{point.x}, {point.y}, {point.id}, string_field(point.name)};
    }

    static std::vector<Field> read(const Reader& point, Items /*way*/) {
        return {{point.x()}, {point.y()}, {point.id()}, string_field(point.name())};
    }
};

struct Document : ShapesMessage<shapes::Document, shapes::DocumentFields> {
    static constexpr std::string_view kName = "Document";

    struct Values {
        double x;
        double y;
        std::string name;
        std::int64_t base;
        std::vector<std::uint32_t> keys;
        std::vector<float> a;
        std::vector<float> b;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(strategy::float64(), strategy::float64(), values::strings(),
                                          values::integers<std::int64_t>(),
                                          values::arrays(values::integers<std::uint32_t>()),
                                          values::arrays(strategy::float32()), values::arrays(strategy::float32()));
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.x = values.x,
                   .y = values.y,
                   .name = values.name,
                   .columns = {.base = values.base, .keys = values.keys, .a = values.a, .b = values.b}});
    }

    static std::vector<Field> describe(const Fields& document) {
        const auto& columns = document.columns;
        return {{document.x},
                {document.y},
                string_field(document.name),
                nested({{columns.base}, {vector_of(columns.keys)}, {vector_of(columns.a)}, {vector_of(columns.b)}})};
    }

    static std::vector<Field> read(const Reader& document, Items /*way*/) {
        const auto columns = document.columns();
        return {
            {document.x()},
            {document.y()},
            string_field(document.name()),
            nested(
                {{columns.base()}, {columns.keys().to_vector()}, {columns.a().to_vector()}, {columns.b().to_vector()}}),
        };
    }
};

struct ItemList : ShapesMessage<shapes::ItemList, shapes::ItemListFields> {
    static constexpr std::string_view kName = "ItemList";

    static rc::Gen<shapes::ItemFields> items() {
        const auto pairs = rc::gen::construct<shapes::PairFields>(strategy::float32(), strategy::float32());
        return rc::gen::construct<shapes::ItemFields>(strategy::float32(), pairs);
    }

    static rc::Gen<std::vector<shapes::ItemFields>> values() {
        return values::arrays(items(), 8);
    }

    template <class Use>
    static void with_fields(const std::vector<shapes::ItemFields>& items, Use use) {
        use(Fields{.items = items});
    }

    static std::vector<Field> describe_item(const shapes::ItemFields& item) {
        return {{item.value}, nested({{item.pair.first}, {item.pair.second}})};
    }

    static std::vector<Field> read_item(const shapes::Item& item) {
        const auto pair = item.pair();
        return {{item.value()}, nested({{pair.first()}, {pair.second()}})};
    }

    static std::vector<Field> describe(const Fields& list) {
        return {vector_field(list.items, describe_item)};
    }

    static std::vector<Field> read(const Reader& list, Items way) {
        return {vector_field(items_of(list.items(), way), read_item)};
    }
};

/// A task, whose enums hold any integer of their types, most of which the
/// schema doesn't name, and are written and read as those integers
struct Task : ShapesMessage<shapes::Task, shapes::TaskFields> {
    static constexpr std::string_view kName = "Task";

    struct Values {
        shapes::Priority priority;
        std::vector<std::uint16_t> history;
        shapes::Step step;
        std::string name;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(values::enums<shapes::Priority>(),
                                          values::arrays(values::integers<std::uint16_t>()), Step::values(),
                                          values::strings());
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.priority = values.priority, .history = values.history, .step = values.step, .name = values.name});
    }

    static std::vector<Field> describe(const Fields& task) {
        return {{std::to_underlying(task.priority)},
                {vector_of(task.history)},
                struct_field<Step>(task.step),
                string_field(task.name)};
    }

    static std::vector<Field> read(const Reader& task, Items /*way*/) {
        return {{std::to_underlying(task.priority())},
                {task.history().to_vector()},
                struct_field<Step>(task.step()),
                string_field(task.name())};
    }
};

}  // namespace tafla::test::shapes_messages

namespace tafla::test {

using ShapesMessages =
    List<shapes_messages::Point, shapes_messages::Document, shapes_messages::ItemList, shapes_messages::Task>;

using ShapesStructs = List<shapes_messages::Sample, shapes_messages::Step>;

}  // namespace tafla::test

#endif
