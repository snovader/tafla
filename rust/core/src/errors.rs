use std::{error::Error, fmt, str::Utf8Error};

use crate::{OffsetType, TableBuilder};

/// Returned when bytes can't be read as the table, array, string, struct,
/// vector or value that a read expects.
///
/// Every read checks its range against the supplied bytes before it returns,
/// so a truncated or corrupted buffer returns this rather than values from
/// outside them. Strings must also be valid UTF-8.
///
/// Checks can't tell a value that was corrupted within range from a real one,
/// such as an offset that points at another field. Formats that need that
/// guarantee can add a checksum.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// The read of `byte_length` bytes at `position` would leave the
    /// `available` bytes
    OutOfRange {
        position: usize,
        byte_length: u64,
        available: usize,
    },
    /// The string at `position` isn't valid UTF-8
    InvalidUtf8 { position: usize, source: Utf8Error },
    /// The vector item at `start` ends before it starts, at `end`. An item
    /// starts where the item before it ends, and the first after the ends.
    ItemEndsBeforeStart { start: usize, end: usize },
    /// The header carries format `version`, which the reader can't read,
    /// since it reads version `supported`. `TableReader` doesn't compare
    /// versions: a reader returns this when [`TableReader::version()`] isn't
    /// its own.
    ///
    /// [`TableReader::version()`]: crate::TableReader::version
    UnsupportedVersion { version: u32, supported: u32 },
    /// The header carries format `version`, which the reader can't read,
    /// since it reads the versions from `first` to `last`: a reader of a
    /// format whose later versions append fields, which reads the tables of
    /// its earlier versions too. `TableReader` doesn't compare versions:
    /// such a reader, as tafla-gen generates for a message with a `since`
    /// attribute, returns this when [`TableReader::version()`] isn't one of
    /// them.
    ///
    /// [`TableReader::version()`]: crate::TableReader::version
    VersionOutsideRange { version: u32, first: u32, last: u32 },
}

impl DecodeError {
    pub(crate) const fn out_of_range(position: usize, byte_length: u64, available: usize) -> Self {
        Self::OutOfRange {
            position,
            byte_length,
            available,
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange {
                position,
                byte_length,
                available,
            } => write!(
                f,
                "Read exceeds the supplied buffer: {byte_length} bytes at {position} of {available}"
            ),
            Self::InvalidUtf8 { position, .. } => {
                write!(f, "The string at {position} isn't valid UTF-8")
            }
            Self::ItemEndsBeforeStart { start, end } => {
                write!(
                    f,
                    "The vector item at {start} ends before it starts, at {end}"
                )
            }
            Self::UnsupportedVersion { version, supported } => write!(
                f,
                "Unsupported format version {version}; the reader reads version {supported}"
            ),
            Self::VersionOutsideRange {
                version,
                first,
                last,
            } => write!(
                f,
                "Unsupported format version {version}; the reader reads versions {first} to {last}"
            ),
        }
    }
}

impl Error for DecodeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::OutOfRange { .. }
            | Self::ItemEndsBeforeStart { .. }
            | Self::UnsupportedVersion { .. }
            | Self::VersionOutsideRange { .. } => None,
            Self::InvalidUtf8 { source, .. } => Some(source),
        }
    }
}

/// Returned when a `TableBuilder`, or a `TableSizer` and its `TableWriter`,
/// can't write a table, whatever the values' bytes. A failed setter leaves the
/// builder as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BuildError {
    /// The version doesn't fit in the layout's header slots
    VersionTooLarge {
        version: u32,
        offset_type: OffsetType,
    },
    /// The header of `fields` offsets alone is longer than the layout's
    /// offsets address
    HeaderTooLong {
        fields: usize,
        offset_type: OffsetType,
    },
    /// A field was set on a table that already holds its `fields` fields, or
    /// written to a `TableWriter` at an index past them
    TooManyFields { fields: usize },
    /// The length of a table at its field at `index` is `length` bytes,
    /// longer than its offset type, `offset_type`, addresses: the root's, or
    /// a nested table's with an offset type of its own. `TableBuilder` names
    /// the field that makes the table too long, with the length after it,
    /// and `TableSizer`, which checks a table's length once, the table's
    /// last field, with the length of all its fields.
    TooLong {
        index: usize,
        length: u64,
        offset_type: OffsetType,
    },
    /// The table was written, or nested, with `set` of its `fields` fields
    /// set
    Incomplete { set: usize, fields: usize },
    /// The field at `index` would record a table in place that nests more
    /// than [`TableBuilder::MAX_IN_PLACE_DEPTH`], 256, tables one within
    /// another, the builder's own included
    TooDeep { index: usize },
    /// The `length` bytes of an array of structs aren't a whole number of
    /// `size`-byte structs, or `size` is 0
    NotWholeStructs { length: usize, size: usize },
    /// The fields that a `TableWriter` wrote differ from those that its
    /// `TableSizer` added: they wrote `written` of the table's `length`
    /// bytes, in all or before the first write that the table doesn't hold
    NotAsSized { written: usize, length: usize },
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::VersionTooLarge {
                version,
                offset_type,
            } => write!(f, "Version {version} doesn't fit in a {offset_type} slot"),
            Self::HeaderTooLong {
                fields,
                offset_type,
            } => write!(
                f,
                "A header of {fields} fields doesn't fit in {offset_type} offsets"
            ),
            Self::TooManyFields { fields } => {
                write!(f, "Can't add field {} to a table of {fields}", fields + 1)
            }
            Self::TooLong {
                index,
                length,
                offset_type,
            } => write!(
                f,
                "The table's length at field {} is {length} bytes, too long for {offset_type} offsets",
                index + 1
            ),
            Self::Incomplete { set, fields } => {
                write!(f, "Only {set} of the table's {fields} fields were set")
            }
            Self::TooDeep { index } => write!(
                f,
                "Field {} records a table in place more than {} tables deep",
                index + 1,
                TableBuilder::MAX_IN_PLACE_DEPTH
            ),
            Self::NotWholeStructs { size: 0, .. } => write!(f, "A struct can't be 0 bytes"),
            Self::NotWholeStructs { length, size } => {
                write!(
                    f,
                    "{length} bytes aren't a whole number of {size}-byte structs"
                )
            }
            Self::NotAsSized { written, length } => {
                write!(
                    f,
                    "The fields wrote {written} of the table's {length} bytes"
                )
            }
        }
    }
}

impl Error for BuildError {}
