//! The tables of the conformance suite's rejections, which a builder
//! rejects, and their neighbours, which it builds: descriptions of tables
//! with the number of fields that their builders are made for, arrays of
//! structs as bytes, and values and vector items repeated rather than
//! written out. See `conformance/README.md` at the root of the repository.

use serde_json::{Value, json};
use tafla::{Alignment, BuildError, NestedTable, TableBuilder};

use super::{
    cases::{alignment_of, elements, field_of, layout_of, source_of, version_of},
    description::{Field, Layout, Source, Table},
};

/// A table that a rejection builds
#[derive(Debug)]
pub struct RejectionTable {
    pub layout: Layout,
    pub version: Option<u32>,
    /// The number of fields of its builder, which may be more or fewer than
    /// it sets
    pub count: usize,
    pub fields: Vec<RejectionField>,
}

#[derive(Debug)]
pub enum RejectionField {
    /// A field of a table description, with any value repeated in full
    Field(Field),
    /// An array of structs of `size` bytes, as their bytes
    Structs {
        bytes: Vec<u8>,
        size: usize,
        alignment: Alignment,
    },
    Table {
        item: RejectionItem,
        alignment: Option<Alignment>,
    },
    Vector(Vec<RejectionItem>),
    /// A vector of `count` copies of one item, which is nested from one
    /// builder or one table's bytes, so that a vector of large items takes
    /// no more memory than one
    Repeated {
        item: RejectionItem,
        count: usize,
    },
}

#[derive(Debug)]
pub struct RejectionItem {
    pub from: Source,
    pub table: RejectionTable,
}

/// Where building a table fails
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildStep {
    Constructor,
    /// Setting the field at the index
    Field(usize),
    Finish,
}

pub fn build_step_of(step: &Value) -> BuildStep {
    match step["at"].as_str() {
        Some("constructor") => BuildStep::Constructor,
        Some("field") => {
            let field = step["field"].as_u64().unwrap();
            BuildStep::Field(usize::try_from(field).unwrap())
        }
        Some("finish") => BuildStep::Finish,
        other => panic!("{other:?} isn't a step of building a table"),
    }
}

pub fn rejection_table_of(value: &Value) -> RejectionTable {
    let fields = elements(&value["fields"], rejection_field_of);
    let count = value["count"]
        .as_u64()
        .map_or(fields.len(), |count| usize::try_from(count).unwrap());

    RejectionTable {
        layout: layout_of(&value["layout"]),
        version: version_of(value),
        count,
        fields,
    }
}

fn rejection_field_of(field: &Value) -> RejectionField {
    let type_name = field["type"].as_str().unwrap();
    let value = &field["value"];

    match type_name {
        "struct[]" if field.get("size").is_some() => RejectionField::Structs {
            bytes: elements(&field["bytes"], |byte| {
                u8::try_from(byte.as_u64().unwrap()).unwrap()
            }),
            size: usize::try_from(field["size"].as_u64().unwrap()).unwrap(),
            alignment: alignment_of(field["alignment"].as_u64().unwrap()),
        },
        "table" => RejectionField::Table {
            item: rejection_item_of(field),
            alignment: field["alignment"].as_u64().map(alignment_of),
        },
        "vector" => match &field["items"] {
            Value::Array(items) => {
                RejectionField::Vector(items.iter().map(rejection_item_of).collect())
            }
            fill => RejectionField::Repeated {
                item: rejection_item_of(&fill["fill"]),
                count: fill_length(fill),
            },
        },
        "string[]" => {
            let strings = elements(value, |string| match string {
                Value::String(string) => string.clone(),
                fill => fill["fill"].as_str().unwrap().repeat(fill_length(fill)),
            });

            RejectionField::Field(Field::StringVector(strings))
        }
        _ if value.is_object() => {
            // The array of one element, repeated
            let one = field_of(&json!({ "type": type_name, "value": [value["fill"]] }));
            RejectionField::Field(repeat(one, fill_length(value)))
        }
        _ => RejectionField::Field(field_of(field)),
    }
}

fn rejection_item_of(item: &Value) -> RejectionItem {
    RejectionItem {
        from: source_of(item),
        table: rejection_table_of(&item["table"]),
    }
}

fn fill_length(fill: &Value) -> usize {
    usize::try_from(fill["length"].as_u64().unwrap()).unwrap()
}

/// Returns an array of one element repeated `count` times
fn repeat(array: Field, count: usize) -> Field {
    match array {
        Field::I8Array(one) => Field::I8Array(one.repeat(count)),
        Field::U8Array(one) => Field::U8Array(one.repeat(count)),
        Field::I16Array(one) => Field::I16Array(one.repeat(count)),
        Field::U16Array(one) => Field::U16Array(one.repeat(count)),
        Field::I32Array(one) => Field::I32Array(one.repeat(count)),
        Field::U32Array(one) => Field::U32Array(one.repeat(count)),
        Field::I64Array(one) => Field::I64Array(one.repeat(count)),
        Field::U64Array(one) => Field::U64Array(one.repeat(count)),
        Field::F16Array(one) => Field::F16Array(one.repeat(count)),
        Field::F32Array(one) => Field::F32Array(one.repeat(count)),
        Field::F64Array(one) => Field::F64Array(one.repeat(count)),
        Field::BoolArray(one) => Field::BoolArray(one.repeat(count)),
        other => panic!("{other:?} isn't an array to fill"),
    }
}

impl RejectionTable {
    /// Builds the table up to `step`, panicking if a step before it fails,
    /// and returns what that step returns: the bytes, when it's the last.
    /// A table of fewer fields than a field step's index sets them all.
    /// With `finish`, a step that succeeds is followed by the rest, and the
    /// bytes are returned.
    pub fn build_to(&self, step: BuildStep, finish: bool) -> Result<Option<Vec<u8>>, BuildError> {
        let builder = self.builder();
        if step == BuildStep::Constructor && !(finish && builder.is_ok()) {
            return builder.map(|_| None);
        }

        // The items that vectors repeat, which outlive the builder that
        // borrows them
        let repeated = self.repeated_items();
        let mut builder = builder.expect("A builder of the table");
        let before = match step {
            BuildStep::Field(index) => index.min(self.fields.len()),
            _ => self.fields.len(),
        };
        for index in 0..before {
            self.fields[index]
                .set(&mut builder, repeated[index].as_ref())
                .unwrap_or_else(|error| panic!("Field {index}: {error:?}"));
        }

        if let BuildStep::Field(_) = step {
            if before < self.fields.len() {
                self.fields[before].set(&mut builder, repeated[before].as_ref())?;
            }
            if !finish {
                return Ok(None);
            }

            for index in before + 1..self.fields.len() {
                self.fields[index].set(&mut builder, repeated[index].as_ref())?;
            }
        }

        builder.to_bytes().map(Some)
    }

    /// Writes the table, which must be complete, for a parent to nest
    fn build(&self) -> Result<TableBuilder<'_>, BuildError> {
        let mut builder = self.builder()?;
        for field in &self.fields {
            assert!(
                !matches!(field, RejectionField::Repeated { .. }),
                "Only a root field repeats an item"
            );
            field.set(&mut builder, None)?;
        }

        Ok(builder)
    }

    fn builder<'a>(&self) -> Result<TableBuilder<'a>, BuildError> {
        let table = Table {
            layout: self.layout,
            version: self.version,
            fields: Vec::new(),
            missing: None,
        };

        table.builder_of(self.count)
    }

    /// The item that each field repeats, built once
    fn repeated_items(&self) -> Vec<Option<Built<'_>>> {
        self.fields
            .iter()
            .map(RejectionField::repeated_item)
            .collect()
    }
}

/// A nested table, as its builder or its bytes
enum Built<'a> {
    Builder(TableBuilder<'a>),
    Bytes(Vec<u8>),
}

impl Built<'_> {
    fn nested(&self) -> NestedTable<'_> {
        match self {
            Self::Builder(builder) => builder.into(),
            Self::Bytes(bytes) => bytes.into(),
        }
    }
}

impl RejectionItem {
    fn built(&self) -> Result<Built<'_>, BuildError> {
        let builder = self.table.build()?;

        Ok(match self.from {
            Source::Builder => Built::Builder(builder),
            Source::Bytes => Built::Bytes(builder.to_bytes()?),
        })
    }

    fn nested(&self) -> Result<NestedTable<'_>, BuildError> {
        let builder = self.table.build()?;

        Ok(match self.from {
            Source::Builder => builder.into(),
            Source::Bytes => builder.to_bytes()?.into(),
        })
    }
}

impl RejectionField {
    /// The item that a vector of copies of an item repeats, built once
    fn repeated_item(&self) -> Option<Built<'_>> {
        match self {
            Self::Repeated { item, .. } => Some(item.built().expect("The repeated item")),
            _ => None,
        }
    }

    /// Sets the field, nesting `repeated` for a vector of copies of an item
    fn set<'a>(
        &'a self,
        builder: &mut TableBuilder<'a>,
        repeated: Option<&'a Built<'a>>,
    ) -> Result<(), BuildError> {
        match self {
            Self::Field(field) => field.set(builder),
            Self::Structs {
                bytes,
                size,
                alignment,
            } => builder.set_struct_array(bytes.as_slice(), *size, *alignment),
            Self::Table { item, alignment } => {
                let table = item.nested()?;
                match alignment {
                    Some(alignment) => builder.set_table_aligned(table, *alignment),
                    None => builder.set_table(table),
                }
            }
            Self::Vector(items) => {
                let items = items
                    .iter()
                    .map(RejectionItem::nested)
                    .collect::<Result<Vec<_>, _>>()?;
                builder.set_vector(items)
            }
            Self::Repeated { count, .. } => {
                let item = repeated.expect("The repeated item");
                builder.set_vector(std::iter::repeat_with(|| item.nested()).take(*count))
            }
        }
    }
}
