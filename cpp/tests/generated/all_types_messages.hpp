// The messages and structs of `schemas/all_types.tafla`, of every type of
// field: each scalar and bool, each array, strings, tables nested in tables,
// vectors of tables that hold vectors of themselves, fields named after
// keywords, vectors of strings, structs alone, within structs, in tables and
// in arrays, and enums of every integer type

#ifndef TAFLA_TEST_GENERATED_ALL_TYPES_MESSAGES_HPP
#define TAFLA_TEST_GENERATED_ALL_TYPES_MESSAGES_HPP

#include <rapidcheck.h>

#include <cstddef>
#include <cstdint>
#include <list>
#include <span>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "all_types/all_types.hpp"
#include "common/strategy.hpp"
#include "common/values.hpp"
#include "messages.hpp"

namespace tafla::test::all_types_messages {

// Structs

struct Point : StructEntry<all_types::Point> {
    static constexpr std::string_view kName = "Point";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(strategy::float32(), strategy::float32());
    }

    static void push_scalars(const Struct& point, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{point.x}, {point.y}});
    }
};

struct Segment : StructEntry<all_types::Segment> {
    static constexpr std::string_view kName = "Segment";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(Point::values(), Point::values());
    }

    static void push_scalars(const Struct& segment, std::vector<Field>& scalars) {
        Point::push_scalars(segment.start, scalars);
        Point::push_scalars(segment.end, scalars);
    }
};

struct Packed : StructEntry<all_types::Packed> {
    static constexpr std::string_view kName = "Packed";

    /// A float16 of any bits as the float that it widens to, which reads
    /// back as it was, with a NaN as the quiet NaN of its sign that the
    /// writers write for it, so that its scalars are both what's written and
    /// what's read
    static rc::Gen<float> written_float16() {
        return rc::gen::map(strategy::float16(), [](Float16 value) { return Float16(value.to_float()).to_float(); });
    }

    static rc::Gen<Struct> values() {
        return rc::gen::exec([] {
            return Struct{
                .int8 = *values::integers<std::int8_t>(),
                .uint8 = *values::integers<std::uint8_t>(),
                .int16 = *values::integers<std::int16_t>(),
                .uint16 = *values::integers<std::uint16_t>(),
                .int32 = *values::integers<std::int32_t>(),
                .uint32 = *values::integers<std::uint32_t>(),
                .int64 = *values::integers<std::int64_t>(),
                .uint64 = *values::integers<std::uint64_t>(),
                .float32 = *strategy::float32(),
                .float64 = *strategy::float64(),
                .bool_ = *rc::gen::arbitrary<bool>(),
                .float16 = *written_float16(),
            };
        });
    }

    static void push_scalars(const Struct& packed, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{packed.int8},
                                       {packed.uint8},
                                       {packed.int16},
                                       {packed.uint16},
                                       {packed.int32},
                                       {packed.uint32},
                                       {packed.int64},
                                       {packed.uint64},
                                       {packed.float32},
                                       {packed.float64},
                                       {static_cast<std::uint8_t>(packed.bool_)},
                                       float16_read(packed.float16)});
    }
};

struct Documented : StructEntry<all_types::Documented> {
    static constexpr std::string_view kName = "Documented";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(values::integers<std::uint8_t>(), values::integers<std::uint16_t>(),
                                          values::integers<std::uint32_t>());
    }

    static void push_scalars(const Struct& documented, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{documented.one}, {documented.two}, {documented.undocumented}});
    }
};

/// A struct of enums, whose values are any integers of their types, most of
/// which the schema doesn't name
struct Turn : StructEntry<all_types::Turn> {
    static constexpr std::string_view kName = "Turn";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(values::enums<all_types::Direction>(), values::enums<all_types::Mask>());
    }

    static void push_scalars(const Struct& turn, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{std::to_underlying(turn.direction)}, {std::to_underlying(turn.mask)}});
    }
};

struct Mark : StructEntry<all_types::Mark> {
    static constexpr std::string_view kName = "Mark";

    static rc::Gen<Struct> values() {
        return rc::gen::construct<Struct>(values::enums<all_types::Level>(), values::enums<all_types::Change>(),
                                          strategy::float32(), values::enums<all_types::Extent>(), Turn::values());
    }

    static void push_scalars(const Struct& mark, std::vector<Field>& scalars) {
        scalars.insert(scalars.end(), {{std::to_underlying(mark.level)},
                                       {std::to_underlying(mark.change)},
                                       {mark.weight},
                                       {std::to_underlying(mark.extent)}});
        Turn::push_scalars(mark.turn, scalars);
    }
};

// Messages

template <class Reader, class Fields>
struct AllTypesMessage : Message<Reader, Fields> {
    static constexpr std::string_view kSchema = "all_types";
};

struct Scalars : AllTypesMessage<all_types::Scalars, all_types::ScalarsFields> {
    static constexpr std::string_view kName = "Scalars";

    static rc::Gen<Fields> values() {
        return rc::gen::exec([] {
            return Fields{
                .int8 = *values::integers<std::int8_t>(),
                .uint8 = *values::integers<std::uint8_t>(),
                .int16 = *values::integers<std::int16_t>(),
                .uint16 = *values::integers<std::uint16_t>(),
                .int32 = *values::integers<std::int32_t>(),
                .uint32 = *values::integers<std::uint32_t>(),
                .int64 = *values::integers<std::int64_t>(),
                .uint64 = *values::integers<std::uint64_t>(),
                .float32 = *strategy::float32(),
                .float64 = *strategy::float64(),
                .bool_ = *rc::gen::arbitrary<bool>(),
                // Any float, which the writers round
                .float16 = *strategy::float32(),
            };
        });
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.int8},
                {fields.uint8},
                {fields.int16},
                {fields.uint16},
                {fields.int32},
                {fields.uint32},
                {fields.int64},
                {fields.uint64},
                {fields.float32},
                {fields.float64},
                {Bool{fields.bool_}},
                // Rounded, as the writers round it
                float16_field(fields.float16)};
    }

    static std::vector<Field> read(const Reader& scalars, Items /*way*/) {
        return {{scalars.int8()},    {scalars.uint8()},   {scalars.int16()},       {scalars.uint16()},
                {scalars.int32()},   {scalars.uint32()},  {scalars.int64()},       {scalars.uint64()},
                {scalars.float32()}, {scalars.float64()}, {Bool{scalars.bool_()}}, float16_read(scalars.float16())};
    }
};

struct Arrays : AllTypesMessage<all_types::Arrays, all_types::ArraysFields> {
    static constexpr std::string_view kName = "Arrays";

    struct Values {
        std::vector<std::int8_t> int8;
        std::vector<std::uint8_t> uint8;
        std::vector<std::int16_t> int16;
        std::vector<std::uint16_t> uint16;
        std::vector<std::int32_t> int32;
        std::vector<std::uint32_t> uint32;
        std::vector<std::int64_t> int64;
        std::vector<std::uint64_t> uint64;
        std::vector<float> float32;
        std::vector<double> float64;
        Bools bools;
        std::vector<Float16> float16;
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(
            values::arrays(values::integers<std::int8_t>()), values::arrays(values::integers<std::uint8_t>()),
            values::arrays(values::integers<std::int16_t>()), values::arrays(values::integers<std::uint16_t>()),
            values::arrays(values::integers<std::int32_t>()), values::arrays(values::integers<std::uint32_t>()),
            values::arrays(values::integers<std::int64_t>()), values::arrays(values::integers<std::uint64_t>()),
            values::arrays(strategy::float32()), values::arrays(strategy::float64()), values::bools(),
            values::arrays(strategy::float16()));
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{values.int8, values.uint8, values.int16, values.uint16, values.int32, values.uint32, values.int64,
                   values.uint64, values.float32, values.float64, values.bools, values.float16});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{vector_of(fields.int8)},    {vector_of(fields.uint8)},  {vector_of(fields.int16)},
                {vector_of(fields.uint16)},  {vector_of(fields.int32)},  {vector_of(fields.uint32)},
                {vector_of(fields.int64)},   {vector_of(fields.uint64)}, {vector_of(fields.float32)},
                {vector_of(fields.float64)}, {Bools(fields.bool_)},      {vector_of(fields.float16)}};
    }

    static std::vector<Field> read(const Reader& arrays, Items /*way*/) {
        return {{arrays.int8().to_vector()},
                {vector_of(arrays.uint8())},
                {arrays.int16().to_vector()},
                {arrays.uint16().to_vector()},
                {arrays.int32().to_vector()},
                {arrays.uint32().to_vector()},
                {arrays.int64().to_vector()},
                {arrays.uint64().to_vector()},
                {arrays.float32().to_vector()},
                {arrays.float64().to_vector()},
                // The bytes in place, true where they aren't 0
                {Bools::from_bytes(arrays.bool_())},
                {arrays.float16().to_vector()}};
    }
};

struct Nested : AllTypesMessage<all_types::Nested, all_types::NestedFields> {
    static constexpr std::string_view kName = "Nested";

    /// A tree of values, which `TreeFields` view through spans of their
    /// children
    struct Tree {
        std::int32_t value;
        std::vector<Tree> children;
    };

    struct Values {
        std::string label;
        std::uint32_t count;
        std::string name;
        std::vector<double> values;
        std::vector<Tree> trees;
    };

    static rc::Gen<std::vector<Tree>> forests(int depth) {
        return values::arrays(rc::gen::exec([depth] {
                                  Tree tree{*values::integers<std::int32_t>(), {}};
                                  if (depth > 0) {
                                      tree.children = *forests(depth - 1);
                                  }
                                  return tree;
                              }),
                              3);
    }

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(values::strings(), values::integers<std::uint32_t>(), values::strings(),
                                          values::arrays(strategy::float64()), forests(2));
    }

    /// The fields structs of trees, which point into storage that keeps each
    /// level's children where they are
    static std::vector<all_types::TreeFields> tree_fields(const std::vector<Tree>& trees,
                                                          std::list<std::vector<all_types::TreeFields>>& storage) {
        std::vector<all_types::TreeFields> fields;
        for (const auto& tree : trees) {
            const auto& children = storage.emplace_back(tree_fields(tree.children, storage));
            fields.push_back({.value = tree.value, .children = children});
        }
        return fields;
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        std::list<std::vector<all_types::TreeFields>> storage;
        const auto trees = tree_fields(values.trees, storage);
        use(Fields{
            .label = values.label,
            .outer = {.count = values.count, .inner = {.name = values.name, .values = values.values}},
            .trees = trees,
        });
    }

    static std::vector<Field> describe_tree(const all_types::TreeFields& tree) {
        return {{tree.value}, vector_field(tree.children, describe_tree)};
    }

    static std::vector<Field> read_tree(const all_types::Tree& tree, Items way) {
        const auto read_child = [way](const all_types::Tree& child) { return read_tree(child, way); };
        return {{tree.value()}, vector_field(items_of(tree.children(), way), read_child)};
    }

    static std::vector<Field> describe(const Fields& fields) {
        const auto& inner = fields.outer.inner;
        return {string_field(fields.label),
                nested({{fields.outer.count}, nested({string_field(inner.name), {vector_of(inner.values)}})}),
                vector_field(fields.trees, describe_tree)};
    }

    static std::vector<Field> read(const Reader& nested_table, Items way) {
        const auto outer = nested_table.outer();
        const auto inner = outer.inner();
        const auto read_child = [way](const all_types::Tree& tree) { return read_tree(tree, way); };
        return {string_field(nested_table.label()),
                nested({{outer.count()}, nested({string_field(inner.name()), {inner.values().to_vector()}})}),
                vector_field(items_of(nested_table.trees(), way), read_child)};
    }
};

struct Reserved : AllTypesMessage<all_types::Reserved, all_types::ReservedFields> {
    static constexpr std::string_view kName = "Reserved";

    struct Values {
        std::uint8_t class_;
        std::uint8_t default_;
        std::uint8_t in;
        std::uint8_t match;
        std::uint8_t self;
        std::string type;
    };

    static rc::Gen<Values> values() {
        const auto byte = values::integers<std::uint8_t>();
        return rc::gen::construct<Values>(byte, byte, byte, byte, byte, values::strings());
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(Fields{.keywords = {.class_ = values.class_,
                                .default_ = values.default_,
                                .in = values.in,
                                .match = values.match,
                                .self = values.self,
                                .type = values.type}});
    }

    static std::vector<Field> describe(const Fields& fields) {
        const auto& keywords = fields.keywords;
        return {nested({{keywords.class_},
                        {keywords.default_},
                        {keywords.in},
                        {keywords.match},
                        {keywords.self},
                        string_field(keywords.type)})};
    }

    static std::vector<Field> read(const Reader& reserved, Items /*way*/) {
        const auto keywords = reserved.keywords();
        return {nested({{keywords.class_()},
                        {keywords.default_()},
                        {keywords.in()},
                        {keywords.match()},
                        {keywords.self()},
                        string_field(keywords.type())})};
    }
};

struct StringVectors : AllTypesMessage<all_types::StringVectors, all_types::StringVectorsFields> {
    static constexpr std::string_view kName = "StringVectors";

    struct Entry {
        std::string key;
        std::vector<std::string> aliases;
    };

    struct Values {
        std::uint32_t id;
        std::vector<std::string> tags;
        std::vector<std::string> labels;
        std::vector<Entry> entries;
    };

    static rc::Gen<std::vector<std::string>> string_lists() {
        return values::arrays(values::strings(), 6);
    }

    static rc::Gen<Values> values() {
        const auto entries = values::arrays(rc::gen::construct<Entry>(values::strings(), string_lists()), 3);
        return rc::gen::construct<Values>(values::integers<std::uint32_t>(), string_lists(), string_lists(), entries);
    }

    /// The views of the values, which the fields hold spans of, and which
    /// stay where they are while the views live
    class Views {
    public:
        explicit Views(const Values& values)
            : id_(values.id), tags_(views_of(values.tags)), labels_(views_of(values.labels)) {
            for (const auto& entry : values.entries) {
                aliases_.push_back(views_of(entry.aliases));
            }
            for (std::size_t index = 0; index < values.entries.size(); ++index) {
                entries_.push_back({.key = values.entries[index].key, .aliases = aliases_[index]});
            }
        }

        Views(const Views&) = delete;
        Views& operator=(const Views&) = delete;

        [[nodiscard]] Fields fields() const {
            return {.id = id_, .tags = tags_, .labels = {.values = labels_}, .entries = entries_};
        }

    private:
        std::uint32_t id_;
        std::vector<std::string_view> tags_;
        std::vector<std::string_view> labels_;
        std::vector<std::vector<std::string_view>> aliases_;
        std::vector<all_types::EntryFields> entries_;
    };

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        const Views views(values);
        use(views.fields());
    }

    static std::vector<Field> describe_entry(const all_types::EntryFields& entry) {
        return {string_field(entry.key), strings_field(entry.aliases)};
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {{fields.id},
                strings_field(fields.tags),
                nested({strings_field(fields.labels.values)}),
                vector_field(fields.entries, describe_entry)};
    }

    static std::vector<Field> read(const Reader& table, Items way) {
        const auto read_entry = [way](const all_types::Entry& entry) {
            return std::vector<Field>{string_field(entry.key()), strings_read(entry.aliases(), way)};
        };
        return {{table.id()},
                strings_read(table.tags(), way),
                nested({strings_read(table.labels().values(), way)}),
                vector_field(items_of(table.entries(), way), read_entry)};
    }
};

struct NarrowStringVectors : AllTypesMessage<all_types::NarrowStringVectors, all_types::NarrowStringVectorsFields> {
    static constexpr std::string_view kName = "NarrowStringVectors";

    struct Values {
        std::vector<std::string> names;
        std::uint8_t count;
    };

    /// Names of up to 8 letters, six of which fit in a table of `uint16`
    /// offsets
    static rc::Gen<Values> values() {
        const auto names = rc::gen::mapcat(rc::gen::inRange<std::size_t>(0, 9), [](std::size_t length) {
            return rc::gen::container<std::string>(length, rc::gen::inRange<char>('a', 'z' + 1));
        });
        return rc::gen::construct<Values>(values::arrays(names, 6), values::integers<std::uint8_t>());
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        const auto names = views_of(values.names);
        use(Fields{.names = names, .count = values.count});
    }

    static std::vector<Field> describe(const Fields& fields) {
        return {strings_field(fields.names), {fields.count}};
    }

    static std::vector<Field> read(const Reader& table, Items way) {
        return {strings_read(table.names(), way), {table.count()}};
    }
};

struct Structs : AllTypesMessage<all_types::Structs, all_types::StructsFields> {
    static constexpr std::string_view kName = "Structs";

    struct Values {
        all_types::Packed packed;
        std::vector<all_types::Documented> documented;
        all_types::Segment segment;
        std::vector<all_types::Segment> segments;
        all_types::Point start;
        std::vector<all_types::Point> points;

        [[nodiscard]] Fields fields() const {
            return {packed, documented, segment, segments, {start, points}};
        }
    };

    static rc::Gen<Values> values() {
        return rc::gen::construct<Values>(Packed::values(), values::arrays(Documented::values(), 8), Segment::values(),
                                          values::arrays(Segment::values(), 8), Point::values(),
                                          values::arrays(Point::values(), 8));
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        use(values.fields());
    }

    static std::vector<Field> describe(const Fields& fields) {
        // The path's array of structs aligns it to 4
        return {struct_field<Packed>(fields.packed), struct_array_field<Documented>(fields.documented),
                struct_field<Segment>(fields.segment), struct_array_field<Segment>(fields.segments),
                nested({struct_field<Point>(fields.path.start), struct_array_field<Point>(fields.path.points)})};
    }

    static std::vector<Field> read(const Reader& structs, Items way) {
        const auto path = structs.path();
        return {
            struct_field<Packed>(structs.packed()), struct_array_field<Documented>(items_of(structs.documented(), way)),
            struct_field<Segment>(structs.segment()), struct_array_field<Segment>(items_of(structs.segments(), way)),
            nested({struct_field<Point>(path.start()), struct_array_field<Point>(items_of(path.points(), way))})};
    }
};

struct Enums : AllTypesMessage<all_types::Enums, all_types::EnumsFields> {
    static constexpr std::string_view kName = "Enums";

    /// The values of a `Step`, whose fields struct views its name
    struct Step {
        all_types::Level level;
        all_types::Mark mark;
        std::string name;
    };

    /// The values of an `Enums`, which `EnumsFields` views, but for the
    /// fields of its steps, which view their own values
    struct Values {
        all_types::Level level;
        std::vector<std::uint8_t> levels;
        all_types::Direction direction;
        std::vector<std::int8_t> directions;
        all_types::Unit unit;
        std::vector<std::uint16_t> units;
        all_types::Change change;
        std::vector<std::int16_t> changes;
        all_types::Status status;
        std::vector<std::uint32_t> statuses;
        all_types::Sign sign;
        std::vector<std::int32_t> signs;
        all_types::Mask mask;
        std::vector<std::uint64_t> masks;
        all_types::Extent extent;
        std::vector<std::int64_t> extents;
        all_types::Word word;
        all_types::Mark mark;
        std::vector<all_types::Mark> marks;
        std::vector<Step> steps;

        /// The fields of these values with the fields of the steps, which
        /// they view, as `EnumsFields` or as a generic fields struct of the
        /// same members
        template <class FieldsType = Fields, class Steps>
        [[nodiscard]] FieldsType fields(const Steps& steps_view) const {
            return {
                .level = level,
                .levels = levels,
                .direction = direction,
                .directions = directions,
                .unit = unit,
                .units = units,
                .change = change,
                .changes = changes,
                .status = status,
                .statuses = statuses,
                .sign = sign,
                .signs = signs,
                .mask = mask,
                .masks = masks,
                .extent = extent,
                .extents = extents,
                .word = word,
                .mark = mark,
                .marks = marks,
                .steps = steps_view,
            };
        }
    };

    static all_types::StepFields step_fields(const Step& step) {
        return {.level = step.level, .mark = step.mark, .name = step.name};
    }

    static rc::Gen<Values> values() {
        return rc::gen::exec([] {
            const auto steps =
                rc::gen::construct<Step>(values::enums<all_types::Level>(), Mark::values(), values::strings());
            return Values{
                .level = *values::enums<all_types::Level>(),
                .levels = *values::arrays(values::integers<std::uint8_t>(), 8),
                .direction = *values::enums<all_types::Direction>(),
                .directions = *values::arrays(values::integers<std::int8_t>(), 8),
                .unit = *values::enums<all_types::Unit>(),
                .units = *values::arrays(values::integers<std::uint16_t>(), 8),
                .change = *values::enums<all_types::Change>(),
                .changes = *values::arrays(values::integers<std::int16_t>(), 8),
                .status = *values::enums<all_types::Status>(),
                .statuses = *values::arrays(values::integers<std::uint32_t>(), 8),
                .sign = *values::enums<all_types::Sign>(),
                .signs = *values::arrays(values::integers<std::int32_t>(), 8),
                .mask = *values::enums<all_types::Mask>(),
                .masks = *values::arrays(values::integers<std::uint64_t>(), 8),
                .extent = *values::enums<all_types::Extent>(),
                .extents = *values::arrays(values::integers<std::int64_t>(), 8),
                .word = *values::enums<all_types::Word>(),
                .mark = *Mark::values(),
                .marks = *values::arrays(Mark::values(), 8),
                .steps = *values::arrays(steps, 8),
            };
        });
    }

    template <class Use>
    static void with_fields(const Values& values, Use use) {
        std::vector<all_types::StepFields> steps;
        for (const auto& step : values.steps) {
            steps.push_back(step_fields(step));
        }
        use(values.fields(steps));
    }

    static std::vector<Field> describe(const Fields& fields) {
        const auto describe_step = [](const all_types::StepFields& step) {
            return std::vector<Field>{
                {std::to_underlying(step.level)}, struct_field<Mark>(step.mark), string_field(step.name)};
        };
        return {{std::to_underlying(fields.level)},     {vector_of(fields.levels)},
                {std::to_underlying(fields.direction)}, {vector_of(fields.directions)},
                {std::to_underlying(fields.unit)},      {vector_of(fields.units)},
                {std::to_underlying(fields.change)},    {vector_of(fields.changes)},
                {std::to_underlying(fields.status)},    {vector_of(fields.statuses)},
                {std::to_underlying(fields.sign)},      {vector_of(fields.signs)},
                {std::to_underlying(fields.mask)},      {vector_of(fields.masks)},
                {std::to_underlying(fields.extent)},    {vector_of(fields.extents)},
                {std::to_underlying(fields.word)},      struct_field<Mark>(fields.mark),
                struct_array_field<Mark>(fields.marks), vector_field(fields.steps, describe_step)};
    }

    static std::vector<Field> read(const Reader& enums, Items way) {
        const auto read_step = [](const all_types::Step& step) {
            return std::vector<Field>{
                {std::to_underlying(step.level())}, struct_field<Mark>(step.mark()), string_field(step.name())};
        };
        return {{std::to_underlying(enums.level())},
                {vector_of(enums.levels())},
                {std::to_underlying(enums.direction())},
                {enums.directions().to_vector()},
                {std::to_underlying(enums.unit())},
                {enums.units().to_vector()},
                {std::to_underlying(enums.change())},
                {enums.changes().to_vector()},
                {std::to_underlying(enums.status())},
                {enums.statuses().to_vector()},
                {std::to_underlying(enums.sign())},
                {enums.signs().to_vector()},
                {std::to_underlying(enums.mask())},
                {enums.masks().to_vector()},
                {std::to_underlying(enums.extent())},
                {enums.extents().to_vector()},
                {std::to_underlying(enums.word())},
                struct_field<Mark>(enums.mark()),
                struct_array_field<Mark>(items_of(enums.marks(), way)),
                vector_field(items_of(enums.steps(), way), read_step)};
    }
};

}  // namespace tafla::test::all_types_messages

namespace tafla::test {

using AllTypesMessages =
    List<all_types_messages::Scalars, all_types_messages::Arrays, all_types_messages::Nested,
         all_types_messages::Reserved, all_types_messages::StringVectors, all_types_messages::NarrowStringVectors,
         all_types_messages::Structs, all_types_messages::Enums>;

using AllTypesStructs = List<all_types_messages::Segment, all_types_messages::Point, all_types_messages::Packed,
                             all_types_messages::Documented, all_types_messages::Mark, all_types_messages::Turn>;

}  // namespace tafla::test

#endif
