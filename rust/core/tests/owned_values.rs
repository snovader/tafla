//! A builder frees each kind of value that it was given to own, whether
//! it's dropped, after writing its table or not, or consumed by
//! `into_bytes()`, which frees the room for its records as a whole when it
//! owns nothing, and a setter that rejects a builder doesn't write it first.
//! A global allocator counts the bytes that the test's thread holds and
//! allocates.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use tafla::{Alignment, BuildError, NestedTable, OffsetType, TableBuilder, TableLayout};

#[global_allocator]
static ALLOCATOR: Counting = Counting;

thread_local! {
    /// The bytes that this thread's allocations hold
    static HELD: Cell<isize> = const { Cell::new(0) };
    /// The bytes that this thread has allocated, freed or not
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
}

/// The system's allocator, which counts the bytes that each thread holds
struct Counting;

#[allow(clippy::cast_possible_wrap)]
fn hold(bytes: usize, sign: isize) {
    // A thread's allocations may outlive its thread locals while it exits
    let _ = HELD.try_with(|held| held.set(held.get() + sign * bytes as isize));
    if sign > 0 {
        let _ = ALLOCATED.try_with(|allocated| allocated.set(allocated.get() + bytes));
    }
}

fn held() -> isize {
    HELD.with(Cell::get)
}

fn allocated() -> usize {
    ALLOCATED.with(Cell::get)
}

// SAFETY: each method passes its arguments on to the system's allocator,
// whose contract is the same
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        hold(layout.size(), 1);
        // SAFETY: as the caller of `alloc()` guarantees
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        hold(layout.size(), 1);
        // SAFETY: as the caller of `alloc_zeroed()` guarantees
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        hold(layout.size(), -1);
        hold(new_size, 1);
        // SAFETY: as the caller of `realloc()` guarantees
        unsafe { System.realloc(pointer, layout, new_size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        hold(layout.size(), -1);
        // SAFETY: as the caller of `dealloc()` guarantees
        unsafe { System.dealloc(pointer, layout) }
    }
}

type Set = fn(&mut TableBuilder<'static>) -> Result<(), BuildError>;

/// A field of each kind that a builder can own, alone in its builder, since
/// a builder that owns one value drops each of its records, rather than
/// forgetting them, in `into_bytes()`
const OWNED: [(&str, Set); 14] = [
    ("u8 array", |builder| builder.set_u8_array(vec![1, 2, 3])),
    ("f64 array", |builder| builder.set_f64_array(vec![4.0])),
    ("bool array", |builder| {
        builder.set_bool_array(vec![true, false])
    }),
    ("string", |builder| builder.set_str(String::from("owned"))),
    ("struct", |builder| builder.set_struct(vec![5, 6])),
    ("struct array", |builder| {
        builder.set_struct_array(vec![7; 8], 4, Alignment::Four)
    }),
    ("builder that owns nothing", |builder| {
        builder.set_table(TableBuilder::new(0, TableLayout::DEFAULT)?)
    }),
    ("builder that owns a string", |builder| {
        builder.set_table(owns_a_string(TableLayout::DEFAULT)?)
    }),
    ("table's bytes", |builder| builder.set_table(vec![8_u8; 4])),
    ("vector of borrowed bytes", |builder| {
        builder.set_vector([NestedTable::from(&[9_u8])])
    }),
    ("vector of builders that own a string", |builder| {
        builder.set_vector([owns_a_string(TableLayout::DEFAULT.sized())?])
    }),
    ("vector of strings", |builder| {
        builder.set_str_vector(vec!["a", "b"])
    }),
    ("string of a table in place", |builder| {
        builder.set_table_with(1, |table| table.set_str(String::from("in place")))
    }),
    ("string of a vector in place", |builder| {
        builder.set_vector_with(2, 1, |_, item| item.set_str(String::from("item")))
    }),
];

fn owns_a_string(layout: TableLayout) -> Result<TableBuilder<'static>, BuildError> {
    let mut builder = TableBuilder::new(1, layout)?;
    builder.set_str(String::from("nested"))?;

    Ok(builder)
}

type Finish = fn(TableBuilder<'static>);

/// Each way to be done with a builder, which then frees it: dropping it,
/// after writing its table or not, or consuming it, with the table that it
/// writes
const FINISHES: [(&str, Finish); 3] = [
    ("dropped", |builder| drop(builder)),
    ("written and dropped", |builder| {
        drop(builder.to_bytes().unwrap());
    }),
    ("consumed", |builder| drop(builder.into_bytes().unwrap())),
];

/// The bytes that `build` leaves this thread holding once `finish` is done
/// with the builder that it returns
fn left_held(
    build: impl FnOnce() -> Result<TableBuilder<'static>, BuildError>,
    finish: Finish,
) -> isize {
    let before = held();
    finish(build().unwrap());
    held() - before
}

#[test]
fn test_a_builder_frees_each_kind_of_value_that_it_owns() {
    for (kind, set) in OWNED {
        for (finished, finish) in FINISHES {
            let owned = || {
                let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
                set(&mut builder)?;
                Ok(builder)
            };

            assert_eq!(left_held(owned, finish), 0, "{kind}, {finished}");
        }
    }
}

#[test]
fn test_a_builder_frees_its_records_when_it_owns_nothing() {
    let borrowed = || {
        let mut builder = TableBuilder::new(5, TableLayout::DEFAULT)?;
        builder.set_u8(1)?;
        builder.set_str("borrowed")?;
        builder.set_u8_array(&[2, 3][..])?;
        builder.set_table(&[4_u8; 4])?;
        builder.set_str_vector(&["a", "b"][..])?;
        Ok(builder)
    };

    for (finished, finish) in FINISHES {
        assert_eq!(left_held(borrowed, finish), 0, "{finished}");
    }
}

#[test]
fn test_a_builder_consumed_while_incomplete_frees_what_it_owns() {
    for (owns, set) in [
        ("nothing", Set::from(|builder| builder.set_str("borrowed"))),
        OWNED[3],
    ] {
        let before = held();
        let mut builder = TableBuilder::new(2, TableLayout::DEFAULT).unwrap();
        set(&mut builder).unwrap();

        let error = BuildError::Incomplete { set: 1, fields: 2 };
        assert_eq!(builder.into_bytes(), Err(error), "{owns}");
        assert_eq!(held() - before, 0, "{owns}");
    }
}

#[test]
fn test_a_builder_frees_what_a_failed_table_in_place_owned() {
    let failed_in_place = || {
        let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
        let error = builder.set_table_with(2, |table| {
            table.set_str(String::from("dropped"))?;
            table.set_u8_array(vec![1; 300])?;
            Err(BuildError::Incomplete { set: 2, fields: 3 })
        });
        assert!(error.is_err());
        builder.set_u8(1)?;
        Ok(builder)
    };

    for (finished, finish) in FINISHES {
        assert_eq!(left_held(failed_in_place, finish), 0, "{finished}");
    }
}

/// A builder nested as deep as tables nest, around a table of a 64 KiB array,
/// which a table at level 1 nests as its bytes, since it would make tables
/// nest one deeper than they do
fn too_deep_to_nest(array: &[u8]) -> TableBuilder<'_> {
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    builder.set_u8_array(array).unwrap();
    for _ in 1..TableBuilder::MAX_IN_PLACE_DEPTH {
        let mut parent = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
        parent.set_table(builder).unwrap();
        builder = parent;
    }

    builder
}

#[test]
fn test_a_table_rejects_a_builder_too_deep_to_nest_before_writing_it() {
    const ITEMS: usize = 256;
    let array = vec![1_u8; 1 << 16];
    let deep = too_deep_to_nest(&array);

    let mut full = TableBuilder::new(1, TableLayout::DEFAULT).unwrap();
    full.set_u8(1).unwrap();
    let too_many = BuildError::TooManyFields { fields: 1 };
    let layout = TableLayout::DEFAULT.with_offset_type(OffsetType::Uint16);
    let mut narrow = TableBuilder::new(1, layout).unwrap();
    let too_long = |error| {
        matches!(
            error,
            Err(BuildError::TooLong {
                index: 0,
                offset_type: OffsetType::Uint16,
                ..
            })
        )
    };

    // The vector allocates its list of items, and nothing more
    let before = allocated();
    assert_eq!(full.set_table(&deep), Err(too_many));
    assert!(too_long(narrow.set_table(&deep)));
    assert_eq!(allocated() - before, 0);
    let before = allocated();
    assert_eq!(
        full.set_vector(std::iter::repeat_n(&deep, ITEMS)),
        Err(too_many)
    );
    assert!(too_long(
        narrow.set_vector(std::iter::repeat_n(&deep, ITEMS))
    ));
    let items = ITEMS * size_of::<NestedTable<'_>>();
    assert_eq!(allocated() - before, 2 * items);
}
