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
    /// Finds the schema's tables that hold vectors of strings. A table may
    /// hold a vector of itself, so a table holds them once any table that it
    /// holds does, which is found by repeating until nothing changes.
    pub fn new(schema: &Schema) -> Self {
        let mut tables = vec![false; schema.definitions.len()];
        let mut changed = true;
        while changed {
            changed = false;
            for (index, definition) in schema.definitions.iter().enumerate() {
                if tables[index] || !matches!(definition.kind, Kind::Table) {
                    continue;
                }

                let holds = definition
                    .fields
                    .iter()
                    .any(|field| holds(&tables, field.field_type));
                if holds {
                    tables[index] = true;
                    changed = true;
                }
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
