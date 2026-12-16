//! `schemas/shapes.tafla`: its entries in the tables of messages and
//! structs, and what holds of its enums and of reading its items in place.
//! `typescript/core/test/generated/shapes.test.ts` checks the generated
//! TypeScript and JavaScript alike.

/// The generated code, and how its tables are read and described, which
/// `tests/shapes_cases.rs` shares
#[path = "../shapes/mod.rs"]
mod shared;

use proptest::prelude::*;
use shared::generated::{
    ColumnsFields, Document, DocumentFields, ItemFields, ItemList, ItemListFields, PairFields,
    Point, PointFields, Priority, Sample, State, Step, Task, TaskFields,
};
use shared::{
    describe_document, describe_item, describe_item_list, describe_point, describe_sample,
    describe_step, describe_task, read_document, read_item, read_item_list, read_point, read_task,
};
use tafla::{Alignment, DecodeError, TableLayout};

use crate::messages::{Message, Versions};
use crate::structs::{Struct, structure};
use crate::tables::{
    CASES, Header, ViewOrder, arrays, expected, float32s, float64s, integers, strings,
};

// The entries of the tables, with the headers of the messages from their
// attributes in the schema

pub const POINT: Message<OwnedPoint> = Message {
    name: "Point",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["x", "y", "id", "name"],
    strategy: || points().boxed(),
    serialize: |point| point.fields().serialize(),
    describe: |point| describe_point(&point.fields()),
    read: |bytes, _| Ok(read_point(&Point::new(bytes))),
};

pub const DOCUMENT: Message<OwnedDocument> = Message {
    name: "Document",
    header: Header::versioned(TableLayout::DEFAULT.sized(), 1),
    versions: Some(Versions {
        first: 1,
        version_of: Document::version_of,
    }),
    fields: &["x", "y", "name", "columns"],
    strategy: || documents().boxed(),
    serialize: |document| document.fields().serialize(),
    describe: |document| describe_document(&document.fields()),
    read: |bytes, _| Document::new(bytes).map(|document| read_document(&document)),
};

pub const ITEM_LIST: Message<Vec<ItemFields>> = Message {
    name: "ItemList",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["items"],
    strategy: || items().boxed(),
    serialize: |items| {
        ItemListFields {
            items: items.as_slice(),
        }
        .serialize()
    },
    describe: |items| {
        describe_item_list(&ItemListFields {
            items: items.as_slice(),
        })
    },
    read: |bytes, order| Ok(read_item_list(&ItemList::new(bytes), order)),
};

pub const TASK: Message<OwnedTask> = Message {
    name: "Task",
    header: Header::new(TableLayout::DEFAULT),
    versions: None,
    fields: &["priority", "history", "step", "name"],
    strategy: || tasks().boxed(),
    serialize: |task| task.fields().serialize(),
    describe: |task| describe_task(&task.fields()),
    read: |bytes, _| Ok(read_task(&Task::new(bytes))),
};

pub const SAMPLE: Struct<Sample> = structure!(Sample, 12, Alignment::Four, samples(), |sample| {
    describe_sample(&sample)
});

pub const STEP: Struct<Step> = structure!(Step, 7, Alignment::Four, steps(), describe_step);

// Arbitrary values of the fields

/// The values of a `Point`'s fields, which `PointFields` borrows
#[derive(Clone, Debug)]
pub struct OwnedPoint {
    x: f64,
    y: f64,
    id: i64,
    name: String,
}

impl OwnedPoint {
    fn fields(&self) -> PointFields<'_> {
        PointFields {
            x: self.x,
            y: self.y,
            id: self.id,
            name: &self.name,
        }
    }
}

/// The values of a `Document`'s fields and of its `Columns`
#[derive(Clone, Debug)]
pub struct OwnedDocument {
    x: f64,
    y: f64,
    name: String,
    base: i64,
    keys: Vec<u32>,
    a: Vec<f32>,
    b: Vec<f32>,
}

impl OwnedDocument {
    fn fields(&self) -> DocumentFields<'_> {
        DocumentFields {
            x: self.x,
            y: self.y,
            name: &self.name,
            columns: ColumnsFields {
                base: self.base,
                keys: &self.keys,
                a: &self.a,
                b: &self.b,
            },
        }
    }
}

fn points() -> impl Strategy<Value = OwnedPoint> {
    let ids = integers(i64::MIN, i64::MAX);

    (float64s(), float64s(), ids, strings()).prop_map(|(x, y, id, name)| OwnedPoint {
        x,
        y,
        id,
        name,
    })
}

fn documents() -> impl Strategy<Value = OwnedDocument> {
    let columns = (
        integers(i64::MIN, i64::MAX),
        arrays(integers(0, u32::MAX)),
        arrays(float32s()),
        arrays(float32s()),
    );

    (float64s(), float64s(), strings(), columns).prop_map(|(x, y, name, (base, keys, a, b))| {
        OwnedDocument {
            x,
            y,
            name,
            base,
            keys,
            a,
            b,
        }
    })
}

/// The items of an `ItemList`, empty too
fn items() -> impl Strategy<Value = Vec<ItemFields>> {
    let pairs = (float32s(), float32s()).prop_map(|(first, second)| PairFields { first, second });
    let items = (float32s(), pairs).prop_map(|(value, pair)| ItemFields { value, pair });

    arrays(items)
}

fn samples() -> impl Strategy<Value = Sample> {
    (integers(0, u32::MAX), float32s(), float32s()).prop_map(|(key, a, b)| Sample { key, a, b })
}

/// The values of a `Task`'s fields, whose array and string `TaskFields`
/// borrows
#[derive(Clone, Debug)]
pub struct OwnedTask {
    priority: Priority,
    history: Vec<u16>,
    step: Step,
    name: String,
}

impl OwnedTask {
    fn fields(&self) -> TaskFields<'_> {
        TaskFields {
            priority: self.priority,
            history: &self.history,
            step: self.step,
            name: &self.name,
        }
    }
}

/// Priorities of any `int8`, most of which `Priority` doesn't name, and
/// half of the time one that it names
fn priorities() -> impl Strategy<Value = Priority> {
    let named = vec![Priority::LOW, Priority::NORMAL, Priority::HIGH];

    prop_oneof![
        integers(i8::MIN, i8::MAX).prop_map(Priority),
        prop::sample::select(named),
    ]
}

/// States of any `uint16`, as [`priorities()`] draws priorities
fn states() -> impl Strategy<Value = State> {
    let named = vec![State::WAITING, State::RUNNING, State::DONE, State::FAILED];

    prop_oneof![
        integers(0, u16::MAX).prop_map(State),
        prop::sample::select(named),
    ]
}

fn steps() -> impl Strategy<Value = Step> {
    (states(), priorities(), integers(0, u32::MAX)).prop_map(|(state, priority, seconds)| Step {
        state,
        priority,
        seconds,
    })
}

fn tasks() -> impl Strategy<Value = OwnedTask> {
    let history = arrays(states().prop_map(|state| state.0));

    (priorities(), history, steps(), strings()).prop_map(|(priority, history, step, name)| {
        OwnedTask {
            priority,
            history,
            step,
            name,
        }
    })
}

// The enums

/// The constants are the integers that the schema gives the values
#[test]
fn enums_name_the_integers_that_the_schema_declares() {
    assert_eq!(
        [Priority::LOW, Priority::NORMAL, Priority::HIGH],
        [Priority(-1), Priority(0), Priority(1)]
    );
    assert_eq!(
        [State::WAITING, State::RUNNING, State::DONE, State::FAILED],
        [State(0), State(1), State(2), State(1000)]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    fn a_step_reads_any_bytes_of_its_enums_as_their_values(bytes in any::<[u8; Step::SIZE]>()) {
        let step = Step::from_bytes(&bytes);

        prop_assert_eq!(step.state, State(u16::from_le_bytes([bytes[0], bytes[1]])));
        prop_assert_eq!(step.priority, Priority(i8::from_le_bytes([bytes[2]])));
        prop_assert_eq!(step.to_bytes(), bytes);
    }
}

// Reading in place

#[test]
fn an_item_is_read_in_place_past_its_end_within_the_bytes_of_its_item_list()
-> Result<(), Box<dyn std::error::Error>> {
    let pair = PairFields {
        first: 2.5,
        second: 3.5,
    };
    let items = [ItemFields { value: 1.5, pair }];
    let fields = ItemListFields { items: &items };
    let mut bytes = fields.serialize()?;
    // The vector at 4 holds its count and the item's end, 36, and then the
    // item at 12: its two offsets, its value at 20 and its Pair at 24. An end
    // of 16 leaves the item only its offsets, which point past it.
    assert_eq!(bytes[8..12], 36_u32.to_le_bytes());
    bytes[8..12].copy_from_slice(&16_u32.to_le_bytes());
    let item_list = ItemList::new(&bytes);

    for order in ViewOrder::ALL {
        let read = read_item_list(&item_list, order);
        assert_eq!(read, expected(describe_item_list(&fields)), "{order:?}");
    }
    let item = item_list.items()?.get(0).ok_or("no item")??;
    assert_eq!(read_item(&item), expected(describe_item(&items[0])));

    Ok(())
}

#[test]
fn the_getter_of_a_vector_returns_its_view_and_a_corrupt_item_fails_when_it_is_read()
-> Result<(), Box<dyn std::error::Error>> {
    let item = |value| ItemFields {
        value,
        pair: PairFields {
            first: 2.5,
            second: 3.5,
        },
    };
    let items = [item(1.5), item(4.5)];
    let mut bytes = ItemListFields { items: &items }.serialize()?;
    // The vector at 4 holds its count and the items' ends, at 8 and 12. A
    // second end before the first has the second item end before it starts.
    let first_end = u32::from_le_bytes(bytes[8..12].try_into()?);
    bytes[12..16].copy_from_slice(&(first_end - 1).to_le_bytes());

    let view = ItemList::new(&bytes).items()?;
    assert_eq!(view.len(), 2);
    let first = view.get(0).ok_or("no item")??;
    assert_eq!(read_item(&first), expected(describe_item(&items[0])));
    let second = view.get(1).ok_or("no item")?;
    assert!(
        matches!(second, Err(DecodeError::ItemEndsBeforeStart { .. })),
        "{second:?}"
    );

    let mut iterated = view.iter();
    assert!(iterated.next().is_some_and(|item| item.is_ok()));
    assert!(matches!(
        iterated.next(),
        Some(Err(DecodeError::ItemEndsBeforeStart { .. }))
    ));
    Ok(())
}
