//! Which tables' sizing and writing functions the generated code forces
//! inline into their parent's, in C++ and Swift. Inlined, a nested table's
//! fields are written with the root's sizer and writer, whose layout is then
//! a constant, rather than through a function that loads it from memory and
//! switches on its offset type at each field. C++ forces both functions of
//! the tables of [`inlined_tables()`], and Swift their writing functions, and
//! the sizing functions of those that are [`sized_per_item()`] too.

use crate::model::{Definition, FieldType, Schema, strongly_connected_components};

/// Whether each table's functions can be forced inline into their parent's,
/// of which a target forces both or, as Swift, only some tables' sizing:
/// those of a table that doesn't hold itself, whose code,
/// with that of the tables that it inlines in turn, writes at most
/// `max_fields` fields. Forcing every table's inline would copy a table's
/// code into each field that holds it, so that tables that hold others in
/// pairs, a few levels deep, compiled for minutes. The code of a function
/// that's forced inline is then at most that long, wherever it's inlined,
/// and the code of the others is that of their own fields, with that of the
/// tables they inline, so that the code of a schema grows linearly with its
/// definitions. Each target sets `max_fields` by the length of the code that
/// writes a field.
pub fn inlined_tables(schema: &Schema, max_fields: usize) -> Vec<bool> {
    let recursive = recursive_tables(schema);

    // The fields that each table's functions write, counted after those of
    // the tables nested in it, which, but for tables that hold themselves,
    // nest without cycles. A stack, rather than recursion, visits them,
    // since vectors may nest tables arbitrarily deep.
    let mut fields: Vec<Option<usize>> = vec![None; schema.definitions.len()];
    for root in 0..schema.definitions.len() {
        let mut stack = vec![(root, false)];
        while let Some((index, counted_nested)) = stack.pop() {
            if fields[index].is_some() || recursive[index] {
                continue;
            }
            if !counted_nested {
                stack.push((index, true));
                let nested = schema.definition(index).held_tables();
                stack.extend(nested.map(|table| (table, false)));
                continue;
            }

            let written = schema
                .definition(index)
                .fields
                .iter()
                .map(|field| match field.field_type {
                    FieldType::Table(table) | FieldType::Vector(table) => match fields[table] {
                        Some(inlined) if inlined <= max_fields => inlined.saturating_add(1),
                        _ => 1,
                    },
                    _ => 1,
                })
                .fold(0, usize::saturating_add);
            fields[index] = Some(written);
        }
    }

    fields
        .iter()
        .map(|written| written.is_some_and(|written| written <= max_fields))
        .collect()
}

/// Whether each definition is held by a vector, or nested in a table that
/// is, through tables and vectors, so that its parent sizes and writes it for
/// each item. A table that is also nested once, outside any vector, is sized
/// per item all the same.
#[cfg(feature = "swift")]
pub fn sized_per_item(schema: &Schema) -> Vec<bool> {
    let mut reached = vec![false; schema.definitions.len()];
    let mut stack: Vec<usize> = (0..schema.definitions.len())
        .filter(|&index| schema.is_item(index))
        .collect();

    while let Some(index) = stack.pop() {
        if reached[index] {
            continue;
        }
        reached[index] = true;

        stack.extend(schema.definition(index).held_tables());
    }

    reached
}

/// Whether each definition is a table that can hold itself, through vectors
/// and nested tables, which a vector of its own type, or of a table that
/// nests it, makes it, and whose functions would then inline without end
fn recursive_tables(schema: &Schema) -> Vec<bool> {
    let components = strongly_connected_components(&schema.definitions, Definition::held_tables);

    // Counted once, so that a schema of many definitions takes linear time
    let mut sizes = vec![0_usize; schema.definitions.len()];
    for &component in &components {
        sizes[component] += 1;
    }

    (0..schema.definitions.len())
        .map(|index| {
            sizes[components[index]] > 1
                || schema
                    .definition(index)
                    .held_tables()
                    .any(|held| held == index)
        })
        .collect()
}
