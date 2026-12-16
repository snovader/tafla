//! The fields that hold vectors of strings, in themselves or in the tables
//! nested in them, which C#'s generated `Serialize()` and TypeScript's
//! `serialize()` encode into a scratch as they size the message, and copy
//! from there as they write it, each vector at once. A nested table's string
//! fields aren't among them: encoding a string into the scratch and copying
//! it took longer than counting it and encoding it into the table.

use crate::model::{FieldType, Kind, Schema};

/// Which of a schema's tables hold vectors of strings: one of their own, or a
/// nested table or vector of tables that holds one
pub struct NestedStrings {
    /// By each definition's index, and `false` for every struct and message
    tables: Vec<bool>,
}

impl NestedStrings {
    /// Finds the schema's tables that hold vectors of strings. A table holds
    /// them once a table that it holds does, which may be declared after it,
    /// or be the table itself, so they're found from the tables that hold
    /// one of their own, through the tables that hold those, each table
    /// once.
    pub fn new(schema: &Schema) -> Self {
        let definitions = &schema.definitions;
        let mut holders = vec![Vec::new(); definitions.len()];
        let mut found = Vec::new();
        for (index, definition) in definitions.iter().enumerate() {
            if !matches!(definition.kind, Kind::Table) {
                continue;
            }

            for field in &definition.fields {
                match field.field_type {
                    FieldType::StringVector => found.push(index),
                    FieldType::Table(held) | FieldType::Vector(held) => holders[held].push(index),
                    FieldType::String
                    | FieldType::Scalar(_)
                    | FieldType::Array(_)
                    | FieldType::Struct(_)
                    | FieldType::StructArray(_) => {}
                }
            }
        }

        let mut tables = vec![false; definitions.len()];
        while let Some(index) = found.pop() {
            if !tables[index] {
                tables[index] = true;
                found.extend(&holders[index]);
            }
        }

        Self { tables }
    }

    /// Whether the table at `index` holds vectors of strings
    #[cfg(feature = "csharp")]
    pub fn table(&self, index: usize) -> bool {
        self.tables[index]
    }

    /// Whether a field of `field_type` holds vectors of strings: it's one,
    /// or a table or vector of tables that holds one
    pub fn field(&self, field_type: FieldType) -> bool {
        holds(&self.tables, field_type)
    }
}

/// Whether a field of `field_type` holds vectors of strings, by which
/// `tables` do
fn holds(tables: &[bool], field_type: FieldType) -> bool {
    match field_type {
        FieldType::StringVector => true,
        FieldType::Table(index) | FieldType::Vector(index) => tables[index],
        FieldType::String
        | FieldType::Scalar(_)
        | FieldType::Array(_)
        | FieldType::Struct(_)
        | FieldType::StructArray(_) => false,
    }
}
