//! A builder whose setter fails is left as it was, whatever fails: a field
//! that the table has no room for, or the fill of a table nested in place,
//! which returns an error, panics or leaves fields unset. Setting the field
//! again, without the failure, sets it as a builder that never failed does,
//! and a builder whose field was rejected writes, on its own and nested in a
//! parent, what a builder that never set the field writes.
//!
//! Generated tables are built in their own offset types, or all in one, so
//! that their fields often pass its limits, with a field more or fewer than
//! they hold, from borrowed or owned values, and with the tables nested in
//! them from builders or in place, or with their fields in tables nested in
//! place, so that most builds call a fill to fail. A table built whole reads
//! back the values that it was built from. Vectors in place that make their
//! tables too long, with vectors in place in their items, fail as from
//! builders, whatever fails while their items run.

mod common;

use std::{
    cell::{Cell, RefCell},
    panic::{self, AssertUnwindSafe},
    sync::Once,
};

use common::{
    description::{Field, Layout, Nested, Source, Table},
    read::read_table,
    strategy,
};
use proptest::{
    collection::vec,
    option,
    prelude::*,
    sample::{Index, select},
};
use tafla::{BuildError, InPlaceTable, NestedTable, OffsetType, TableBuilder, TableLayout};

/// The message of the panics that a test's fill raises, which the panic hook
/// keeps quiet
const INJECTED_PANIC: &str = "A fill's panic, which the test injects";

/// How a test builds a table: the fields that the root is started with,
/// whether tables are nested in place where they can be, whether values are
/// given owned, and a fill that fails
#[derive(Clone, Copy, Debug)]
struct Plan {
    /// The root's fields beyond the description's: -1, 0 or 1
    extra_fields: isize,
    in_place: bool,
    owned: bool,
    failure: Option<Failure>,
}

/// The `fill`th call of a fill, counted from 0 over the whole table, fails
/// before it sets its `before`th field
#[derive(Clone, Copy, Debug)]
struct Failure {
    fill: usize,
    before: usize,
    how: Fails,
}

/// A failure of one of the fills that a build calls, chosen once a build
/// without failures has shown them, so that a fill fails whenever the build
/// calls one
#[derive(Clone, Copy, Debug)]
struct Choice {
    fill: Index,
    before: Index,
    how: Fails,
}

impl Choice {
    /// The failure of the chosen fill of those that set `fills` fields
    /// each, as a build without failures calls them, before the chosen
    /// field or after the last. A fill that returns early fails only before
    /// a field, which it leaves unset, so there's none when no fill sets
    /// one.
    fn failure(self, fills: &[usize]) -> Option<Failure> {
        let returns = matches!(self.how, Fails::Returns);
        let candidates = || {
            let can_fail = move |(_, fields): &(usize, &usize)| **fields > 0 || !returns;
            fills.iter().enumerate().filter(can_fail)
        };

        let count = candidates().count();
        if count == 0 {
            return None;
        }
        let (fill, fields) = candidates().nth(self.fill.index(count))?;

        let places = if returns { *fields } else { fields + 1 };
        Some(Failure {
            fill,
            before: self.before.index(places),
            how: self.how,
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum Fails {
    /// The fill returns an error of its own
    Error,
    Panics,
    /// The fill returns, leaving its other fields unset
    Returns,
}

/// An error of a setter, or of the test's fills
#[derive(Debug, PartialEq, Eq)]
enum Error {
    Build(BuildError),
    Injected,
    Panicked,
}

impl From<BuildError> for Error {
    fn from(error: BuildError) -> Self {
        Self::Build(error)
    }
}

/// What a builder did with a table: the result of each of the root's
/// setters, or of the constructor, of `to_bytes()`, and of `to_bytes()` of
/// a parent that nests the table after a uint8, the result of the setter
/// that the plan's failure failed, before it was set again, and whether the
/// failure failed a fill, the indexes of the root's fields that were
/// replaced by a uint8, and the number of fields of each fill that was
/// called
#[derive(Debug)]
struct Outcome {
    started: bool,
    steps: Vec<Result<(), Error>>,
    bytes: Result<Vec<u8>, BuildError>,
    nested: Result<Vec<u8>, BuildError>,
    failed: Option<Result<(), Error>>,
    fired: bool,
    replaced: Vec<usize>,
    fills: Vec<usize>,
}

/// The plan, and the fills called so far, as a table is built
struct Context {
    plan: Plan,
    /// The number of fields of each fill called so far
    fills: RefCell<Vec<usize>>,
    /// Whether the plan's failure has failed a fill
    failed: Cell<bool>,
}

impl Context {
    const fn new(plan: Plan) -> Self {
        Self {
            plan,
            fills: RefCell::new(Vec::new()),
            failed: Cell::new(false),
        }
    }

    /// Whether a table is nested in place in a table of `offset_type`
    /// offsets, when the plan nests tables in place, as
    /// `Table::to_bytes_in_place()` nests it
    fn in_place(&self, nested: &Nested, offset_type: OffsetType) -> bool {
        self.plan.in_place && nested.records_in_place(Some(offset_type))
    }

    /// Whether a vector of `items` is nested in place, when the plan nests
    /// tables in place, as `Table::to_bytes_in_place()` nests it
    fn all_in_place(&self, items: &[Nested], offset_type: OffsetType) -> bool {
        self.plan.in_place && Nested::all_record_in_place(items, Some(offset_type))
    }

    /// Counts a call of a fill of `fields` fields, and returns its index
    fn next_fill(&self, fields: usize) -> usize {
        let mut fills = self.fills.borrow_mut();
        fills.push(fields);
        fills.len() - 1
    }

    /// Fails as the plan says, before fill call `call` sets field `index`
    /// of its `fields`, or after the last, or returns whether the fill
    /// returns there, leaving its fields unset. A fill that returns after
    /// its last field leaves none unset, which is no failure, so the plan's
    /// failure doesn't count there.
    fn stops(&self, call: usize, index: usize, fields: usize) -> Result<bool, Error> {
        let failure = self.plan.failure.filter(|failure| {
            let unset = index < fields || !matches!(failure.how, Fails::Returns);
            !self.failed.get() && failure.fill == call && failure.before == index && unset
        });
        let Some(failure) = failure else {
            return Ok(false);
        };

        self.failed.set(true);
        match failure.how {
            Fails::Error => Err(Error::Injected),
            Fails::Panics => panic!("{INJECTED_PANIC}"),
            Fails::Returns => Ok(true),
        }
    }
}

/// Sets `$field` on `$target`, a builder or a table nested in place, of
/// `$offset_type` offsets, with the plan of `$context`, and evaluates to the
/// setter's result. It nests tables itself, so that their fills fail as
/// the plan says, and sets values given owned, and `Field::$shared()`, the
/// tests' setter, sets the other values, borrowed.
macro_rules! set_field {
    ($target:ident, $shared:ident, $offset_type:expr, $field:ident, $context:ident) => {{
        let owned = $context.plan.owned;
        macro_rules! owned {
            ($setter:ident, $values:expr) => {
                Ok($target.$setter($values.clone())?)
            };
        }

        let result: Result<(), Error> = match $field {
            Field::Table {
                nested,
                alignment: None,
            } if $context.in_place(nested, $offset_type) => {
                let fields = &nested.table.fields;
                $target.set_table_with(fields.len(), |table| {
                    fill(table, $offset_type, fields, $context)
                })
            }
            Field::Table { nested, alignment } => {
                let table = nest(nested, $context)?;
                match alignment {
                    Some(alignment) => Ok($target.set_table_aligned(table, *alignment)?),
                    None => Ok($target.set_table(table)?),
                }
            }
            Field::Vector(items, None) if $context.all_in_place(items, $offset_type) => {
                let fields = items.first().map_or(0, |item| item.table.fields.len());
                $target.set_vector_with(items.len(), fields, |index, item| {
                    fill(item, $offset_type, &items[index].table.fields, $context)
                })
            }
            Field::Vector(items, alignment) => {
                let items = items
                    .iter()
                    .map(|item| nest(item, $context))
                    .collect::<Result<Vec<_>, _>>()?;
                match alignment {
                    Some(alignment) => Ok($target.set_vector_aligned(items, *alignment)?),
                    None => Ok($target.set_vector(items)?),
                }
            }
            Field::I8Array(values) if owned => owned!(set_i8_array, values),
            Field::U8Array(values) if owned => owned!(set_u8_array, values),
            Field::I16Array(values) if owned => owned!(set_i16_array, values),
            Field::U16Array(values) if owned => owned!(set_u16_array, values),
            Field::I32Array(values) if owned => owned!(set_i32_array, values),
            Field::U32Array(values) if owned => owned!(set_u32_array, values),
            Field::I64Array(values) if owned => owned!(set_i64_array, values),
            Field::U64Array(values) if owned => owned!(set_u64_array, values),
            Field::F16Array(values) if owned => owned!(set_f16_array, values),
            Field::F32Array(values) if owned => owned!(set_f32_array, values),
            Field::F64Array(values) if owned => owned!(set_f64_array, values),
            Field::BoolArray(values) if owned => owned!(set_bool_array, values),
            Field::String(string) if owned => owned!(set_str, string),
            // Scalars, structs and vectors of strings, and values borrowed
            field => Ok(field.$shared($target, None)?),
        };

        result
    }};
}

/// Builds `table` as `plan` says, with a uint8 in place of the root's
/// fields of the indexes in `skipped`, and returns what the builder did
fn build(table: &Table, plan: Plan, skipped: &[usize]) -> Outcome {
    let context = Context::new(plan);
    let fields = table.fields.len().saturating_add_signed(plan.extra_fields);
    let offset_type = table.layout.offset_type;

    let mut builder = match table.builder_of(fields) {
        Ok(builder) => builder,
        Err(error) => {
            return Outcome {
                started: false,
                steps: vec![Err(Error::Build(error))],
                bytes: Err(error),
                nested: Err(error),
                failed: None,
                fired: false,
                replaced: Vec::new(),
                fills: Vec::new(),
            };
        }
    };

    // A field that the plan's failure fails is set again, without it. A
    // field that fails then, or fails without it, is replaced by a uint8,
    // so that the table can be complete, and its bytes show that the
    // failure left the builder as it was.
    let mut steps = Vec::with_capacity(table.fields.len());
    let mut failed = None;
    let mut replaced = Vec::new();
    for (index, field) in table.fields.iter().enumerate() {
        if skipped.contains(&index) {
            replaced.push(index);
            steps.push(builder.set_u8(0).map_err(Error::from));
            continue;
        }

        let mut set = || {
            let set = || set_on_builder(&mut builder, offset_type, field, &context);
            panic::catch_unwind(AssertUnwindSafe(set)).unwrap_or(Err(Error::Panicked))
        };

        let failed_before = context.failed.get();
        let mut step = set();
        if step.is_err() && !failed_before && context.failed.get() {
            failed = Some(step);
            step = set();
        }

        let replace = step.is_err();
        steps.push(step);
        if replace {
            replaced.push(index);
            steps.push(builder.set_u8(0).map_err(Error::from));
        }
    }

    let bytes = builder.to_bytes();
    let nested = nest_after_u8(&builder);
    Outcome {
        started: true,
        steps,
        bytes,
        nested,
        failed,
        fired: context.failed.get(),
        replaced,
        fills: context.fills.take(),
    }
}

/// The bytes of a parent of `uint32` offsets that holds a uint8 and then
/// the table, which it pads to the alignment that the table's fields need,
/// so that they show an alignment that a rejected field left counted
fn nest_after_u8(builder: &TableBuilder) -> Result<Vec<u8>, BuildError> {
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint32);
    let mut parent = TableBuilder::new(2, layout)?;
    parent.set_u8(0)?;
    parent.set_table(builder)?;

    parent.to_bytes()
}

fn set_on_builder<'a>(
    builder: &mut TableBuilder<'a>,
    offset_type: OffsetType,
    field: &'a Field,
    context: &Context,
) -> Result<(), Error> {
    set_field!(builder, set_on, offset_type, field, context)
}

fn set_in_place<'a>(
    table: &mut InPlaceTable<'_, 'a>,
    offset_type: OffsetType,
    field: &'a Field,
    context: &Context,
) -> Result<(), Error> {
    set_field!(table, set_in_place, offset_type, field, context)
}

/// Sets `fields` on a table nested in place in a table of `offset_type`
/// offsets, failing as the plan says
fn fill<'a>(
    table: &mut InPlaceTable<'_, 'a>,
    offset_type: OffsetType,
    fields: &'a [Field],
    context: &Context,
) -> Result<(), Error> {
    let call = context.next_fill(fields.len());
    for (index, field) in fields.iter().enumerate() {
        if context.stops(call, index, fields.len())? {
            return Ok(());
        }
        set_in_place(table, offset_type, field, context)?;
    }

    context.stops(call, fields.len(), fields.len()).map(|_| ())
}

/// Builds a nested table, as its builder or its bytes
fn nest<'a>(nested: &'a Nested, context: &Context) -> Result<NestedTable<'a>, Error> {
    let table = &nested.table;
    let mut builder = table.builder()?;
    for field in &table.fields {
        set_on_builder(&mut builder, table.layout.offset_type, field, context)?;
    }

    Ok(match nested.from {
        Source::Builder => builder.into(),
        Source::Bytes => builder.to_bytes()?.into(),
    })
}

/// The table with it and every table nested in it of `offset_type`
/// offsets, which reads as the table does, and their versions cut to the
/// largest that the offsets hold, so that the builder starts
fn of_offset_type(table: &Table, offset_type: OffsetType) -> Table {
    let nested = |nested: &Nested| Nested {
        from: nested.from,
        table: of_offset_type(&nested.table, offset_type),
    };
    let fields = table.fields.iter().map(|field| match field {
        Field::Table {
            nested: table,
            alignment,
        } => Field::Table {
            nested: nested(table),
            alignment: *alignment,
        },
        Field::Vector(items, alignment) => {
            Field::Vector(items.iter().map(nested).collect(), *alignment)
        }
        field => field.clone(),
    });

    let mut layout = table.layout;
    layout.offset_type = offset_type;
    Table {
        layout,
        version: table
            .version
            .map(|version| version.min(offset_type.max_value())),
        fields: fields.collect(),
        missing: table.missing,
    }
}

/// Keeps the panics that the tests inject from printing, and prints others
fn quiet_injected_panics() {
    static HOOK: Once = Once::new();

    HOOK.call_once(|| {
        let hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let payload = info.payload();
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied());
            if message != Some(INJECTED_PANIC) {
                hook(info);
            }
        }));
    });
}

/// Plans without a failure, which nest tables in place where they can, so
/// that a fill can fail, more often than not
fn plan() -> impl Strategy<Value = Plan> {
    (-1..=1_isize, prop::bool::weighted(0.95), any::<bool>()).prop_map(
        |(extra_fields, in_place, owned)| Plan {
            extra_fields,
            in_place,
            owned,
            failure: None,
        },
    )
}

/// Failures of a fill, more often than not
fn choice() -> impl Strategy<Value = Option<Choice>> {
    let how = select(vec![Fails::Error, Fails::Panics, Fails::Returns]);
    let choice = (any::<Index>(), any::<Index>(), how).prop_map(|(fill, before, how)| Choice {
        fill,
        before,
        how,
    });

    option::weighted(0.95, choice)
}

/// Plans without a failure that build tables in place
fn in_place_plan() -> impl Strategy<Value = Plan> {
    any::<bool>().prop_map(|owned| Plan {
        extra_fields: 0,
        in_place: true,
        owned,
        failure: None,
    })
}

/// A table of `uint8` or `uint16` offsets of a uint8 and a vector in place,
/// whose items, each a string and a vector in place of strings, make the
/// table too long more often than not
fn long_vectors() -> impl Strategy<Value = Table> {
    select(vec![OffsetType::Uint8, OffsetType::Uint16]).prop_flat_map(|offset_type| {
        let longest: usize = if offset_type == OffsetType::Uint8 {
            24
        } else {
            2_400
        };
        let string = move || (0..=longest).prop_map(|length| Field::String("x".repeat(length)));
        let entry = string().prop_map(move |name| in_place(offset_type, vec![name]));
        let item = (string(), vec(entry, 0..=3)).prop_map(move |(name, entries)| {
            in_place(offset_type, vec![name, Field::Vector(entries, None)])
        });

        vec(item, 1..=40).prop_map(move |items| Table {
            layout: in_place(offset_type, Vec::new()).table.layout,
            version: None,
            fields: vec![Field::U8(1), Field::Vector(items, None)],
            missing: None,
        })
    })
}

/// A table of `fields` to nest in place in a table of `offset_type` offsets
const fn in_place(offset_type: OffsetType, fields: Vec<Field>) -> Nested {
    Nested {
        from: Source::Builder,
        table: Table {
            layout: Layout::headerless(offset_type),
            version: None,
            fields,
            missing: None,
        },
    }
}

/// How a generated table nests tables
#[derive(Clone, Copy, Debug)]
enum Nesting {
    AsDescribed,
    /// With every table nested in it from a builder that can be nested in
    /// place, as [`Table::nested_in_place()`] makes them
    InPlace,
    /// With its fields split between two tables that can be nested in
    /// place, its only fields but for the field of a long array, so that
    /// fills set them, the first even in a table started with a field fewer
    Wrapped,
}

/// What holds a long array among the root's fields
#[derive(Clone, Copy, Debug)]
enum Holder {
    /// The root itself
    Root,
    /// A table nested in place, of the array alone
    Table,
    /// The only item of a vector nested in place, of the array alone
    Item,
}

/// Generated tables, nesting tables as described or so that a plan nests
/// them in place, mostly, in their own offset types or all in one, more
/// often than not, so that their fields often pass its limits, and often
/// with a long array among them
fn table() -> impl Strategy<Value = Table> {
    let nesting = prop_oneof![
        1 => Just(Nesting::AsDescribed),
        1 => Just(Nesting::InPlace),
        3 => Just(Nesting::Wrapped),
    ];
    let offset_type = option::weighted(0.75, strategy::offset_type());
    let holder = select(vec![Holder::Root, Holder::Table, Holder::Item]);
    let long_array = option::weighted(0.4, (any::<Index>(), -2..=1_i64, holder));

    (strategy::table(), nesting, offset_type, long_array).prop_map(
        |(table, nesting, offset_type, long_array)| {
            let table = match nesting {
                Nesting::AsDescribed => table,
                Nesting::InPlace => table.nested_in_place(),
                Nesting::Wrapped => wrapped(table.nested_in_place()),
            };
            let table = match offset_type {
                Some(offset_type) => of_offset_type(&table, offset_type),
                None => table,
            };

            match long_array {
                Some((at, beyond, holder)) => with_long_array(table, at, beyond, holder),
                None => table,
            }
        },
    )
}

/// The table with an array of uint64s inserted among its fields at `at`,
/// in a table of `uint8` or `uint16` offsets: of as many elements as fill
/// the offsets' range, and `beyond` more or fewer, in `holder`. The builder
/// rejects it more often than not, as a field of the root itself, or as a
/// table or a vector in place that fits on its own but not in the root, so
/// that an alignment of 8 that it left counted shows, in a parent, where
/// the table's other fields need less.
fn with_long_array(mut table: Table, at: Index, beyond: i64, holder: Holder) -> Table {
    let offset_type = table.layout.offset_type;
    let max_value = offset_type.max_value();
    if max_value > u32::from(u16::MAX) {
        return table;
    }

    let elements = usize::try_from(i64::from(max_value) / 8 + beyond).unwrap();
    let array = Field::U64Array(vec![u64::MAX; elements]);
    let field = match holder {
        Holder::Root => array,
        Holder::Table => Field::Table {
            nested: in_place(offset_type, vec![array]),
            alignment: None,
        },
        Holder::Item => Field::Vector(vec![in_place(offset_type, vec![array])], None),
    };
    table.fields.insert(at.index(table.fields.len() + 1), field);

    table
}

/// A table of the layout and version of `table`, whose fields are two
/// tables to nest in place, of its first half of fields and of the rest
fn wrapped(mut table: Table) -> Table {
    let offset_type = table.layout.offset_type;
    let rest = table.fields.split_off(table.fields.len() / 2);
    let nested = |fields| Field::Table {
        nested: in_place(offset_type, fields),
        alignment: None,
    };

    Table {
        fields: vec![nested(table.fields), nested(rest)],
        ..table
    }
}

/// Checks that a failure that `choose` picks from the fills of a build
/// without failures, and values given owned, change nothing that the
/// builder does with `table`, but the failed setter's result, which is the
/// failure's, and that the fields that the builder rejected change nothing
/// that it writes, on its own or nested, from what a builder that never set
/// them writes. Returns what the builder did with the failure.
fn check_failure_leaves_the_builder_as_it_was(
    table: &Table,
    plan: Plan,
    choose: impl FnOnce(&[usize]) -> Option<Failure>,
) -> Result<Outcome, TestCaseError> {
    quiet_injected_panics();
    let unfailing = Plan {
        owned: false,
        failure: None,
        ..plan
    };

    let expected = build(table, unfailing, &[]);
    let plan = Plan {
        failure: choose(&expected.fills),
        ..plan
    };
    let outcome = build(table, plan, &[]);
    let skipping = build(table, unfailing, &expected.replaced);

    prop_assert_eq!(&outcome.steps, &expected.steps);
    prop_assert_eq!(&expected.bytes, &skipping.bytes);
    prop_assert_eq!(&expected.nested, &skipping.nested);
    prop_assert_eq!(&outcome.bytes, &skipping.bytes);
    prop_assert_eq!(&outcome.nested, &skipping.nested);
    // A fill that failed fails its setter, with the failure's error. One
    // that returns early leaves the fields before the failure set, of the
    // fields that it was called with, which the build without failures
    // called it with too.
    prop_assert_eq!(outcome.failed.is_some(), outcome.fired);
    if let (Some(failed), Some(failure)) = (&outcome.failed, plan.failure) {
        let expected_error = match failure.how {
            Fails::Error => Error::Injected,
            Fails::Panics => Error::Panicked,
            Fails::Returns => Error::Build(BuildError::Incomplete {
                set: failure.before,
                fields: expected.fills[failure.fill],
            }),
        };
        prop_assert_eq!(failed, &Err(expected_error));
    }

    Ok(outcome)
}

/// The plan with the failure that `choice` picks from the fills of a build
/// of `table` without failures
fn with_failure(table: &Table, plan: Plan, choice: Option<Choice>) -> Plan {
    let fills = build(table, plan, &[]).fills;
    Plan {
        failure: choice.and_then(|choice| choice.failure(&fills)),
        ..plan
    }
}

proptest! {
    #![proptest_config(common::config())]

    /// A fill that fails, panics or returns early, and values given owned
    /// rather than borrowed, change nothing that the builder does, but the
    /// failed setter's result, which is the failure's, and a field that the
    /// builder rejects changes nothing that it writes
    #[test]
    fn test_a_failure_leaves_the_builder_as_it_was(
        table in table(),
        plan in plan(),
        choice in choice(),
    ) {
        check_failure_leaves_the_builder_as_it_was(&table, plan, |fills| {
            choice.and_then(|choice| choice.failure(fills))
        })?;
    }

    /// A table whose fields were all set, whatever failed on the way, reads
    /// back the values that it was built from. A table started with a field
    /// more is incomplete, and one started with a field fewer holds all but
    /// the last.
    #[test]
    fn test_a_table_built_after_failures_reads_back_its_values(
        table in table(),
        plan in plan(),
        choice in choice(),
    ) {
        quiet_injected_panics();
        let plan = with_failure(&table, plan, choice);
        let outcome = build(&table, plan, &[]);

        let fields = table.fields.len();
        // Whether the first `count` fields were each set by their first
        // step
        let first_set = |count: usize| {
            outcome.started && outcome.steps.iter().take(count).all(Result::is_ok)
        };
        let all_set = first_set(fields) && outcome.steps.len() == fields;
        match plan.extra_fields {
            0 if all_set => {
                let bytes = outcome.bytes.as_deref().unwrap();
                prop_assert_eq!(read_table(bytes, &table), Ok(table));
            }
            1 if all_set => {
                let incomplete = BuildError::Incomplete { set: fields, fields: fields + 1 };
                prop_assert_eq!(outcome.bytes, Err(incomplete));
            }
            -1 if fields > 0 && first_set(fields - 1) => {
                let mut table = table;
                table.fields.pop();
                let bytes = outcome.bytes.as_deref().unwrap();
                prop_assert_eq!(read_table(bytes, &table), Ok(table));
            }
            _ => {}
        }
    }

    /// A vector in place, and the vectors in place in its items, fail as
    /// from builders, with the length that all the items make, when they
    /// make the table too long
    #[test]
    fn test_a_vector_in_place_fails_as_from_builders(table in long_vectors()) {
        let in_place = Plan {
            extra_fields: 0,
            in_place: true,
            owned: false,
            failure: None,
        };
        let from_builders = Plan {
            in_place: false,
            ..in_place
        };

        let expected = build(&table, from_builders, &[]);
        let outcome = build(&table, in_place, &[]);
        prop_assert_eq!(&outcome.steps, &expected.steps);
        prop_assert_eq!(&outcome.bytes, &expected.bytes);
    }

    /// A fill that fails, panics or returns early while a vector in place
    /// runs its items, mostly after they made the table too long, changes
    /// nothing but the failed setter's result, which is the failure's
    #[test]
    fn test_a_failure_in_a_vector_too_long_leaves_the_builder_as_it_was(
        table in long_vectors(),
        plan in in_place_plan(),
        choice in choice(),
    ) {
        check_failure_leaves_the_builder_as_it_was(&table, plan, |fills| {
            choice.and_then(|choice| choice.failure(fills))
        })?;
    }
}

/// A fill that returns after its last field leaves no field unset, so it
/// doesn't fail its table, even when the table that holds it fails for
/// another reason: here, a string too long for the root's uint8 offsets.
/// The setter's error is the string's, rather than the incomplete table's
/// that a fill returning early makes. Proptest shrank a failure to this
/// case when the harness took that error for the planned failure's.
#[test]
fn test_a_fill_that_returns_after_its_last_field_is_no_failure() {
    let inner = in_place(OffsetType::Uint8, vec![Field::I8(-128)]);
    let outer = in_place(
        OffsetType::Uint8,
        vec![
            Field::Table {
                nested: inner,
                alignment: None,
            },
            Field::String("x".repeat(300)),
        ],
    );
    let table = Table {
        layout: outer.table.layout,
        version: None,
        fields: vec![Field::Table {
            nested: outer,
            alignment: None,
        }],
        missing: None,
    };

    // The fill of the inner table, the second called, returns after its
    // only field
    let failure = Failure {
        fill: 1,
        before: 1,
        how: Fails::Returns,
    };
    let plan = Plan {
        extra_fields: 0,
        in_place: true,
        owned: true,
        failure: Some(failure),
    };

    let outcome = check_failure_leaves_the_builder_as_it_was(&table, plan, |_| plan.failure);
    let outcome = outcome.unwrap();

    // The outer table's fill fails with its string, which would make it 305
    // bytes long: its header's 2 offsets, the inner table's offset and int8,
    // and the string's count and 300 characters
    let too_long = BuildError::TooLong {
        index: 1,
        length: 305,
        offset_type: OffsetType::Uint8,
    };
    assert_eq!(outcome.steps[0], Err(Error::Build(too_long)));
    assert_eq!(outcome.failed, None);
}

/// A float64 array of 40 elements: 320 bytes
fn long_column() -> Vec<f64> {
    (0..40).map(|index| f64::from(index) * 0.5).collect()
}

/// A vector nested in place whose fill panics, after its items' long arrays
/// were set, leaves the builder as it was, with the values set before it
#[test]
fn test_a_panic_after_long_items_leaves_the_builder_as_it_was() {
    quiet_injected_panics();
    let column = long_column();
    let name = "x".repeat(300);

    let build = |panics: bool| -> Result<Vec<u8>, BuildError> {
        let mut builder = TableBuilder::new(4, TableLayout::DEFAULT)?;
        builder.set_f64_array(column.as_slice())?;
        builder.set_str(name.clone())?;
        builder.set_u8(1)?;

        if panics {
            let panicked = panic::catch_unwind(AssertUnwindSafe(|| {
                builder.set_vector_with(3, 2, |index, item| {
                    item.set_f64_array(column.as_slice())?;
                    item.set_u64_array(vec![1; 40])?;
                    assert!(index < 2, "{INJECTED_PANIC}");
                    Ok::<_, BuildError>(())
                })
            }));
            assert!(panicked.is_err());
        }

        builder.set_vector_with(1, 1, |_, item| item.set_f64_array(column.as_slice()))?;
        builder.to_bytes()
    };

    assert_eq!(build(true), build(false));
}
