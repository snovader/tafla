//! The table of every message of the example schemas, and the properties
//! that hold of each of them, each written once.
//!
//! The generated code of a message has no trait in common with another's,
//! and Rust can't list a type's fields, so a [`Message`] holds what a test
//! needs of one: its name and header from the schema, arbitrary values of
//! its fields, and functions that write them with the generated code,
//! describe them as [`crate::tables::build()`] writes them by hand, and read
//! every field back with the generated getters. [`message_tests!`] makes a
//! module of tests of each message in the table, so that a test's name
//! carries its schema's and its message's, as
//! `messages::all_types::scalars::reads_back_its_fields_wherever_its_bytes_lie`,
//! and `cargo test scalars` runs them.

use std::cell::Cell;
use std::fmt::Debug;
use std::ops::RangeInclusive;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;
use tafla::{BuildError, DecodeError};

use crate::tables::{
    CASES, Fields, Header, Value, ViewOrder, arbitrary_bytes, build, integers, overwrites,
    placements, truncations,
};

/// A message of a schema, with its generated code behind functions of the
/// values of its fields, of a type `O` that owns what the generated fields
/// borrow
pub struct Message<O> {
    /// The message's name in the schema
    pub name: &'static str,
    /// The layout and version that the message's attributes set
    pub header: Header,
    /// How the message reads versions, when it has one
    pub versions: Option<Versions>,
    /// The names of the fields in the schema, in order, which a failure
    /// names
    pub fields: &'static [&'static str],
    pub strategy: fn() -> BoxedStrategy<O>,
    /// Writes the fields with the generated code
    pub serialize: fn(&O) -> Result<Vec<u8>, BuildError>,
    /// The values of the fields, which read back as they are
    pub describe: fn(&O) -> Vec<Value>,
    /// Reads every field with the generated getters, including those after
    /// one that fails, and the items of every view in a `ViewOrder`, after
    /// the generated constructor checks the version when the message has one
    pub read: fn(&[u8], ViewOrder) -> Result<Fields, DecodeError>,
}

/// The versions that a versioned message reads
#[derive(Clone, Copy)]
pub struct Versions {
    /// The first version that the generated reader reads, from the message's
    /// `since` attribute, or its own version when it reads no other
    pub first: u32,
    /// The generated `version_of()`
    pub version_of: fn(&[u8]) -> Result<u32, DecodeError>,
}

impl<O> Message<O> {
    /// The versions that the message reads, from the first to its own
    fn read_versions(&self) -> Option<RangeInclusive<u32>> {
        Some(self.versions?.first..=self.header.version?)
    }

    /// The largest version that the message's offset type holds
    fn max_version(&self) -> u32 {
        self.header.layout.offset_type().max_value()
    }

    /// `bytes` as they are, and with each end of the versions that the
    /// message reads in the header's slot, so that the getters of a
    /// versioned message read bytes of any version
    fn with_read_versions(&self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let versions = self.read_versions().into_iter().flat_map(|versions| {
            let (first, last) = versions.into_inner();
            [first, last]
        });

        let versioned =
            versions.map(|version| self.header.with_version(version).write_version(bytes));
        [bytes.to_vec()].into_iter().chain(versioned).collect()
    }

    /// Reads `bytes` with the items of every view by index and in order,
    /// which must read alike, whatever the bytes
    fn read_alike(&self, bytes: &[u8]) -> Result<Result<Fields, DecodeError>, TestCaseError> {
        let [from_last, iterated] = ViewOrder::ALL.map(|order| (self.read)(bytes, order));
        prop_assert_eq!(
            &from_last,
            &iterated,
            "{} reads its views alike by index and in order",
            self.name
        );

        Ok(iterated)
    }

    /// Checks that `read` holds the `written` value of every field
    fn check_read_back(
        &self,
        read: Result<Fields, DecodeError>,
        written: &[Value],
    ) -> Result<(), TestCaseError> {
        let fields = match read {
            Ok(fields) => fields,
            Err(error) => return Err(TestCaseError::fail(format!("{}: {error:?}", self.name))),
        };

        self.check_field_count(&fields, written)?;
        for ((name, field), value) in self.fields.iter().zip(&fields).zip(written) {
            prop_assert_eq!(field.as_ref(), Ok(value), "{}.{}", self.name, name);
        }

        Ok(())
    }

    /// Checks the fields read from a truncated table, or the error of the
    /// reader's constructor: each field reads as the value that it was
    /// `written` with, since the bytes it reads haven't changed, or fails
    /// with `DecodeError::OutOfRange`
    fn check_truncated(
        &self,
        read: Result<Fields, DecodeError>,
        written: &[Value],
    ) -> Result<(), TestCaseError> {
        let fields = match read {
            Ok(fields) => fields,
            Err(error) => return self.check_out_of_range("its version", &error),
        };

        self.check_field_count(&fields, written)?;
        for ((name, field), value) in self.fields.iter().zip(&fields).zip(written) {
            match field {
                Ok(field) => prop_assert_eq!(field, value, "{}.{}", self.name, name),
                Err(error) => self.check_out_of_range(name, error)?,
            }
        }

        Ok(())
    }

    fn check_field_count(&self, read: &Fields, written: &[Value]) -> Result<(), TestCaseError> {
        let counts = (read.len(), written.len());
        prop_assert_eq!(
            counts,
            (self.fields.len(), self.fields.len()),
            "{}: the fields read and described",
            self.name
        );

        Ok(())
    }

    fn check_out_of_range(&self, field: &str, error: &DecodeError) -> Result<(), TestCaseError> {
        prop_assert!(
            matches!(error, DecodeError::OutOfRange { .. }),
            "{}.{}: {:?}",
            self.name,
            field,
            error
        );

        Ok(())
    }
}

fn config() -> ProptestConfig {
    ProptestConfig::with_cases(CASES)
}

// The properties of every message

/// The generated code writes the bytes that `TableBuilder` writes from the
/// description of the fields, or fails with its error, as for a table too
/// long for its offset type
pub fn is_written_as_table_builder_writes_it_or_fails_as_it_fails<O: Debug>(message: &Message<O>) {
    proptest!(config(), |(owned in (message.strategy)())| {
        let by_hand = build(message.header, &(message.describe)(&owned));

        prop_assert_eq!((message.serialize)(&owned), by_hand, "{}", message.name);
    });
}

/// Every getter reads the value that its field was written with, and every
/// view its items, by index and in order, at any alignment of the bytes in
/// memory
///
/// # Panics
///
/// Panics if a field doesn't read back, or if no table was written.
pub fn reads_back_its_fields_wherever_its_bytes_lie<O: Debug>(message: &Message<O>) {
    let written = Cell::new(0_u32);

    proptest!(config(), |(owned in (message.strategy)(), placement in placements())| {
        // A table too long for its offset type isn't written, which the
        // property of how it's written checks
        let Ok(bytes) = (message.serialize)(&owned) else {
            return Ok(());
        };
        written.set(written.get() + 1);
        let placed = placement.place(&bytes);
        let values = (message.describe)(&owned);

        let read = message.read_alike(placed.bytes())?;
        message.check_read_back(read, &values)?;
    });

    assert!(written.get() > 0, "No {} was written", message.name);
}

/// A truncated table reads each field as it was written or fails with
/// `OutOfRange`. Overwritten bytes, cut short too, read as any values or
/// decode errors, as long as no getter panics: alike by index and in order,
/// wherever the bytes lie, and with a version that the message reads
/// restored, so that the getters of a versioned message read them.
pub fn reads_corrupted_bytes_as_values_or_decode_errors<O: Debug>(message: &Message<O>) {
    let cases = (
        (message.strategy)(),
        vec(overwrites(), 1..=3),
        any::<Index>(),
        placements(),
    );

    proptest!(config(), |((owned, overwrites, cut, placement) in cases)| {
        let Ok(bytes) = (message.serialize)(&owned) else {
            return Ok(());
        };
        let written = (message.describe)(&owned);

        for truncated in truncations(&bytes) {
            let read = message.read_alike(truncated)?;
            message.check_truncated(read, &written)?;
        }

        let overwritten = overwrites
            .iter()
            .fold(bytes, |bytes, overwrite| overwrite.apply(&bytes));
        let cut = &overwritten[..cut.index(overwritten.len() + 1)];
        for corrupted in [&overwritten[..], cut] {
            for bytes in message.with_read_versions(corrupted) {
                let read = message.read_alike(&bytes)?;
                let elsewhere = message.read_alike(placement.place(&bytes).bytes())?;
                prop_assert_eq!(read, elsewhere, "{} wherever its bytes lie", message.name);
            }
        }
    });
}

/// Arbitrary bytes read as any values or decode errors, as long as no getter
/// panics, alike by index and in order: as they are, and with a version that
/// the message reads, so that the getters of a versioned message read them
pub fn reads_arbitrary_bytes_as_values_or_decode_errors<O>(message: &Message<O>) {
    proptest!(config(), |(bytes in arbitrary_bytes())| {
        for bytes in message.with_read_versions(&bytes) {
            // Any values or decode errors, read alike
            let _ = message.read_alike(&bytes)?;
        }
    });
}

// The properties of every versioned message

/// `version_of()` reads the version of a table of any version, so that an
/// application can choose the reader of it
///
/// # Panics
///
/// Panics if the message has no version, or `version_of()` reads another.
pub fn reads_the_version_of_a_table_of_any_version<O: Debug>(message: &Message<O>) {
    let versions = message.versions.expect("a versioned message");
    let cases = ((message.strategy)(), integers(0, u32::MAX));

    proptest!(config(), |((owned, version) in cases)| {
        let version = version & message.max_version();
        let header = message.header.with_version(version);
        let Ok(bytes) = build(header, &(message.describe)(&owned)) else {
            return Ok(());
        };

        prop_assert_eq!((versions.version_of)(&bytes), Ok(version), "{}", message.name);
    });
}

/// `version_of()` fails with `OutOfRange` for bytes that end before the
/// header's slot of the version does
///
/// # Panics
///
/// Panics if the message has no version, or `version_of()` reads one.
pub fn fails_to_read_the_version_of_bytes_shorter_than_its_header<O>(message: &Message<O>) {
    let versions = message.versions.expect("a versioned message");
    let header_size = message.header.layout.with_version(0).header_size();

    proptest!(config(), |(bytes in vec(any::<u8>(), 0..header_size))| {
        let read = (versions.version_of)(&bytes);

        let out_of_range = matches!(read, Err(DecodeError::OutOfRange { .. }));
        prop_assert!(out_of_range, "{}: {:?}", message.name, read);
    });
}

/// A table of a version that the message reads is read, and one of any other
/// version is rejected: with `UnsupportedVersion`, which carries the version
/// and the one that the reader reads, or with `VersionOutsideRange`, which
/// carries the first and last, when the message reads its earlier versions
/// too. Half of the versions lie at or next to the ends of those it reads.
///
/// # Panics
///
/// Panics if the message has no version.
pub fn reads_the_versions_that_it_reads_and_rejects_every_other<O: Debug>(message: &Message<O>) {
    let read = message.read_versions().expect("a versioned message");
    let max = message.max_version();
    let ends = [
        read.start().checked_sub(1),
        Some(*read.start()),
        Some(*read.end()),
        read.end().checked_add(1).filter(|&after| after <= max),
    ];
    let versions = prop_oneof![
        integers(0, u32::MAX).prop_map(move |version| version & max),
        prop::sample::select(ends.into_iter().flatten().collect::<Vec<_>>()),
    ];

    proptest!(config(), |((owned, version) in ((message.strategy)(), versions))| {
        let header = message.header.with_version(version);
        let Ok(bytes) = build(header, &(message.describe)(&owned)) else {
            return Ok(());
        };

        let read_version = (message.read)(&bytes, ViewOrder::Iterated).map(|_| version);
        let expected = if read.contains(&version) {
            Ok(version)
        } else {
            Err(rejection(&read, version))
        };
        prop_assert_eq!(read_version, expected, "{}", message.name);
    });
}

/// The error of a table of `version`, which a message that reads `read`
/// doesn't read
fn rejection(read: &RangeInclusive<u32>, version: u32) -> DecodeError {
    let (first, last) = (*read.start(), *read.end());

    if first == last {
        DecodeError::UnsupportedVersion {
            version,
            supported: last,
        }
    } else {
        DecodeError::VersionOutsideRange {
            version,
            first,
            last,
        }
    }
}

/// A module of the properties of each message, named after it in a module
/// of its schema, and `MESSAGES`, the schema and name of each message. A
/// message that has a version is marked `versioned`, and gets the properties
/// of versions too; which messages are marked is checked when the tests are
/// compiled.
macro_rules! message_tests {
    ($($schema:ident { $($module:ident => $message:ident $(, $versioned:ident)?;)+ })+) => {
        /// The schema and name of each message in the table
        pub const MESSAGES: &[(&str, &str)] = &[
            $($((stringify!($schema), $crate::$schema::$message.name),)+)+
        ];

        $(
            mod $schema {
                $(
                    mod $module {
                        $crate::messages::message_tests!(@message $schema::$message);
                        $crate::messages::message_tests!(@versions $schema::$message $(, $versioned)?);
                    }
                )+
            }
        )+
    };
    (@message $schema:ident::$message:ident) => {
        use $crate::messages;

        #[test]
        fn is_written_as_table_builder_writes_it_or_fails_as_it_fails() {
            messages::is_written_as_table_builder_writes_it_or_fails_as_it_fails(
                &$crate::$schema::$message,
            );
        }

        #[test]
        fn reads_back_its_fields_wherever_its_bytes_lie() {
            messages::reads_back_its_fields_wherever_its_bytes_lie(&$crate::$schema::$message);
        }

        #[test]
        fn reads_corrupted_bytes_as_values_or_decode_errors() {
            messages::reads_corrupted_bytes_as_values_or_decode_errors(
                &$crate::$schema::$message,
            );
        }

        #[test]
        fn reads_arbitrary_bytes_as_values_or_decode_errors() {
            messages::reads_arbitrary_bytes_as_values_or_decode_errors(
                &$crate::$schema::$message,
            );
        }
    };
    (@versions $schema:ident::$message:ident) => {
        const _: () = assert!(
            $crate::$schema::$message.header.version.is_none()
                && $crate::$schema::$message.versions.is_none(),
            "A message with a version is marked `versioned`"
        );
    };
    (@versions $schema:ident::$message:ident, versioned) => {
        const _: () = assert!(
            $crate::$schema::$message.header.version.is_some()
                && $crate::$schema::$message.versions.is_some(),
            "A message marked `versioned` has a version"
        );

        #[test]
        fn reads_the_version_of_a_table_of_any_version() {
            messages::reads_the_version_of_a_table_of_any_version(&$crate::$schema::$message);
        }

        #[test]
        fn fails_to_read_the_version_of_bytes_shorter_than_its_header() {
            messages::fails_to_read_the_version_of_bytes_shorter_than_its_header(
                &$crate::$schema::$message,
            );
        }

        #[test]
        fn reads_the_versions_that_it_reads_and_rejects_every_other() {
            messages::reads_the_versions_that_it_reads_and_rejects_every_other(
                &$crate::$schema::$message,
            );
        }
    };
}
pub(crate) use message_tests;

// The table of every message

message_tests! {
    all_types {
        scalars => SCALARS;
        arrays => ARRAYS;
        nested => NESTED;
        reserved => RESERVED;
        string_vectors => STRING_VECTORS;
        narrow_string_vectors => NARROW_STRING_VECTORS;
        structs => STRUCTS;
        enums => ENUMS;
    }
    fixed_fields {
        tiny => TINY;
        tagged => TAGGED, versioned;
        header => HEADER;
        pixel => PIXEL, versioned;
        strip => STRIP;
        r#box => BOX, versioned;
        track => TRACK;
        label => LABEL;
        span => SPAN;
    }
    layouts {
        uint8_offsets => UINT8_OFFSETS;
        uint8_offsets_sized => UINT8_OFFSETS_SIZED;
        uint8_offsets_versioned => UINT8_OFFSETS_VERSIONED, versioned;
        uint8_offsets_sized_versioned => UINT8_OFFSETS_SIZED_VERSIONED, versioned;
        uint16_offsets => UINT16_OFFSETS;
        uint16_offsets_sized => UINT16_OFFSETS_SIZED;
        uint16_offsets_versioned => UINT16_OFFSETS_VERSIONED, versioned;
        uint16_offsets_sized_versioned => UINT16_OFFSETS_SIZED_VERSIONED, versioned;
        uint32_offsets => UINT32_OFFSETS;
        uint32_offsets_sized => UINT32_OFFSETS_SIZED;
        uint32_offsets_versioned => UINT32_OFFSETS_VERSIONED, versioned;
        uint32_offsets_sized_versioned => UINT32_OFFSETS_SIZED_VERSIONED, versioned;
    }
    presence {
        record => RECORD, versioned;
        record_v1 => RECORD_V1, versioned;
        sample => SAMPLE;
        sample_v1 => SAMPLE_V1;
        graded => GRADED;
        measured => MEASURED, versioned;
        measured_v1 => MEASURED_V1, versioned;
        wide => WIDE, versioned;
        wide_v1 => WIDE_V1, versioned;
        interval => INTERVAL, versioned;
        interval_v1 => INTERVAL_V1, versioned;
    }
    shapes {
        point => POINT;
        document => DOCUMENT, versioned;
        item_list => ITEM_LIST;
        task => TASK;
    }
}
