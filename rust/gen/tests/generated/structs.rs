//! The table of every struct of the example schemas, and the properties
//! that hold of each of them, each written once. [`struct_tests!`] makes a
//! module of tests of each struct, as [`crate::messages`] makes one of each
//! message, as `structs::all_types::packed::fails_to_read_from_fewer_bytes_than_its_size`.

use std::fmt::Debug;

use proptest::collection::vec;
use proptest::prelude::*;
use tafla::{Alignment, DecodeError};

use crate::tables::{CASES, MAX_LENGTH, Value, placements, stored, struct_bytes};

/// A struct of a schema, with its generated code behind functions
pub struct Struct<S> {
    /// The struct's name in the schema
    pub name: &'static str,
    /// The byte length of the struct's scalars, one after another
    pub size: usize,
    /// The size of the struct's largest scalar, which its arrays are aligned
    /// to
    pub alignment: Alignment,
    /// The generated `SIZE` and `ALIGNMENT`
    pub generated: (usize, Alignment),
    pub strategy: fn() -> BoxedStrategy<S>,
    /// The struct's scalars in order, those of a struct within it in its
    /// place, with an enum as the integer that stores it, and a float16 as
    /// the `f32` that it holds
    pub scalars: fn(S) -> Vec<Value>,
    pub to_bytes: fn(S) -> Vec<u8>,
    pub read: fn(&[u8]) -> Result<S, DecodeError>,
    /// The generated `from_bytes()`, of `size` bytes
    pub from_bytes: fn(&[u8]) -> S,
    pub array_to_bytes: fn(&[S]) -> Vec<u8>,
}

/// The [`Struct`] of a generated struct, from its size and alignment in the
/// schema, the strategy of its values and the function of its scalars
macro_rules! structure {
    ($struct:ident, $size:expr, $alignment:expr, $strategy:expr, $scalars:expr) => {
        $crate::structs::Struct {
            name: stringify!($struct),
            size: $size,
            alignment: $alignment,
            generated: ($struct::SIZE, $struct::ALIGNMENT),
            strategy: || $strategy.boxed(),
            scalars: $scalars,
            to_bytes: |value| value.to_bytes().to_vec(),
            read: $struct::read,
            from_bytes: |bytes| $struct::from_bytes(bytes.try_into().expect("a struct's bytes")),
            array_to_bytes: $struct::array_to_bytes,
        }
    };
}
pub(crate) use structure;

impl<S: Copy> Struct<S> {
    /// The scalars that a struct written from `value` reads back as
    fn stored(&self, value: S) -> Vec<Value> {
        stored((self.scalars)(value))
    }
}

fn config() -> ProptestConfig {
    ProptestConfig::with_cases(CASES)
}

// The properties of every struct

/// A struct is written in `size` bytes, its scalars' little-endian, one
/// after another without padding, and both `read()` and `from_bytes()` read
/// them back at any alignment in memory: a float16 as the float16 that it
/// rounds to, widened exactly
pub fn is_written_at_fixed_offsets_and_read_back_wherever_its_bytes_lie<S: Copy + Debug>(
    structure: &Struct<S>,
) {
    assert_eq!(
        structure.generated,
        (structure.size, structure.alignment),
        "{}'s size and alignment",
        structure.name
    );

    proptest!(config(), |(value in (structure.strategy)(), placement in placements())| {
        let bytes = (structure.to_bytes)(value);
        let by_hand = struct_bytes(&(structure.scalars)(value));
        prop_assert_eq!(&bytes, &by_hand, "{}", structure.name);
        prop_assert_eq!(bytes.len(), structure.size, "{}", structure.name);

        let placed = placement.place(&bytes);
        let read = (structure.read)(placed.bytes())?;
        prop_assert_eq!((structure.scalars)(read), structure.stored(value), "{}", structure.name);
        let read = (structure.from_bytes)(placed.bytes());
        prop_assert_eq!((structure.scalars)(read), structure.stored(value), "{}", structure.name);
    });
}

pub fn is_read_from_the_start_of_longer_bytes<S: Copy + Debug>(structure: &Struct<S>) {
    let cases = ((structure.strategy)(), vec(any::<u8>(), 1..=MAX_LENGTH));

    proptest!(config(), |((value, after) in cases)| {
        let bytes = [(structure.to_bytes)(value), after].concat();

        let read = (structure.read)(&bytes)?;
        prop_assert_eq!((structure.scalars)(read), structure.stored(value), "{}", structure.name);
    });
}

pub fn fails_to_read_from_fewer_bytes_than_its_size<S: Copy + Debug>(structure: &Struct<S>) {
    proptest!(config(), |(bytes in vec(any::<u8>(), 0..structure.size))| {
        let read = (structure.read)(&bytes).map(structure.scalars);

        let out_of_range = matches!(read, Err(DecodeError::OutOfRange { .. }));
        prop_assert!(out_of_range, "{}: {:?}", structure.name, read);
    });
}

/// The structs of an array are written one after another without padding,
/// as an array aligned to their largest scalar holds them
pub fn is_written_one_after_another_in_an_array<S: Copy + Debug>(structure: &Struct<S>) {
    proptest!(config(), |(values in vec((structure.strategy)(), 0..=MAX_LENGTH))| {
        let bytes: Vec<u8> = values
            .iter()
            .flat_map(|&value| struct_bytes(&(structure.scalars)(value)))
            .collect();

        prop_assert_eq!((structure.array_to_bytes)(&values), bytes, "{}", structure.name);
    });
}

/// A module of the properties of each struct, named after it in a module of
/// its schema, and `STRUCTS`, the schema and name of each struct
macro_rules! struct_tests {
    ($($schema:ident { $($module:ident => $structure:ident;)+ })+) => {
        /// The schema and name of each struct in the table
        pub const STRUCTS: &[(&str, &str)] = &[
            $($((stringify!($schema), $crate::$schema::$structure.name),)+)+
        ];

        $(
            mod $schema {
                $(
                    mod $module {
                        $crate::structs::struct_tests!(@struct $schema::$structure);
                    }
                )+
            }
        )+
    };
    (@struct $schema:ident::$structure:ident) => {
        use $crate::structs;

        #[test]
        fn is_written_at_fixed_offsets_and_read_back_wherever_its_bytes_lie() {
            structs::is_written_at_fixed_offsets_and_read_back_wherever_its_bytes_lie(
                &$crate::$schema::$structure,
            );
        }

        #[test]
        fn is_read_from_the_start_of_longer_bytes() {
            structs::is_read_from_the_start_of_longer_bytes(&$crate::$schema::$structure);
        }

        #[test]
        fn fails_to_read_from_fewer_bytes_than_its_size() {
            structs::fails_to_read_from_fewer_bytes_than_its_size(&$crate::$schema::$structure);
        }

        #[test]
        fn is_written_one_after_another_in_an_array() {
            structs::is_written_one_after_another_in_an_array(&$crate::$schema::$structure);
        }
    };
}
pub(crate) use struct_tests;

// The table of every struct

struct_tests! {
    all_types {
        segment => SEGMENT;
        point => POINT;
        packed => PACKED;
        documented => DOCUMENTED;
        mark => MARK;
        turn => TURN;
    }
    fixed_fields {
        vec2 => VEC2;
        quad => QUAD;
        block => BLOCK;
    }
    presence {
        extent => EXTENT;
    }
    shapes {
        sample => SAMPLE;
        step => STEP;
    }
}
