//! Readers decode untrusted bytes: any bytes, and valid tables cut short or
//! overwritten, read as values or fail with a `DecodeError`, and never
//! panic. The examples document the errors.

mod common;

use std::{error::Error, iter};

use common::{
    at_byte_offset,
    description::{Field, Table},
    read::{ReadError, read_field, read_root_field, read_table},
    strategy,
};
use proptest::{char, collection::vec, prelude::*, sample::Index};
use tafla::{DecodeError, TableBuilder, TableLayout, TableReader};

proptest! {
    #![proptest_config(common::config())]

    /// A field that lies before the cut reads the value that the table was
    /// built with, and any other fails with `OutOfRange`
    #[test]
    fn test_truncated_tables_read_their_values_or_out_of_range(
        table in strategy::table(),
        cuts in vec(any::<Index>(), 1..=16),
    ) {
        let bytes = table.to_bytes().unwrap();
        prop_assume!(!bytes.is_empty());

        for cut in cuts {
            let length = cut.index(bytes.len());
            // A copy, so that no read can reach the bytes after the cut
            let truncated = bytes[..length].to_vec();

            for (index, field) in table.fields.iter().enumerate() {
                match read_root_field(&truncated, table.layout, index, field) {
                    Ok(read) => prop_assert_eq!(&read, field),
                    Err(ReadError::Decode(DecodeError::OutOfRange { .. })) => {}
                    Err(error) => {
                        prop_assert!(false, "Field {} cut at {}: {:?}", index, length, error);
                    }
                }
            }
        }
    }

    /// Overwritten bytes can hold other values, offsets, counts and item
    /// ends, which read as other values, as vectors of another number of
    /// items or as a size other than the table's length, or fail with a
    /// `DecodeError`. Finding a vector item from its ends finds what
    /// iterating finds, whatever they hold.
    #[test]
    fn test_overwritten_tables_read_values_or_decode_errors(
        table in strategy::table(),
        overwrites in vec((any::<Index>(), byte()), 1..=4),
    ) {
        let mut bytes = table.to_bytes().unwrap();
        prop_assume!(!bytes.is_empty());

        for (index, byte) in overwrites {
            *index.get_mut(&mut bytes) = byte;
        }

        let mut errors = vec![read_table(&bytes, &table).err()];
        for (index, field) in table.fields.iter().enumerate() {
            errors.push(read_root_field(&bytes, table.layout, index, field).err());
        }

        for error in errors.into_iter().flatten() {
            prop_assert!(!matches!(error, ReadError::Get { .. } | ReadError::Strings), "{:?}", error);
        }
    }

    /// Every getter, at the root offsets of a table of any layout, in the
    /// tables nested in it and in its vectors, and at any position and
    /// field offset, and structs of any size, returns a value or a
    /// `DecodeError`. Bytes read the same within larger bytes as on their
    /// own, at any address, and an `OutOfRange` error describes a read that
    /// would leave them. Finding a vector item from its ends finds what
    /// iterating finds.
    #[test]
    fn test_arbitrary_bytes_read_as_values_or_decode_errors(
        bytes in vec(byte(), 0..64),
        surrounding in (vec(byte(), 0..8), vec(byte(), 0..8)),
        byte_offset in 0..8_usize,
        table in strategy::table(),
        position in position(),
        index in index(),
        size in size(),
    ) {
        let (before, after) = surrounding;
        let backing = [before.as_slice(), &bytes, &after].concat();
        let within = &backing[before.len()..before.len() + bytes.len()];
        let copy = at_byte_offset(&bytes, byte_offset);

        let reads = Reads::of(copy.bytes(), &table, position, index, size);
        prop_assert_eq!(&Reads::of(within, &table, position, index, size), &reads);

        for error in reads.read_errors() {
            prop_assert!(!matches!(error, ReadError::Get { .. } | ReadError::Strings), "{:?}", error);
        }

        for error in reads.decode_errors() {
            if let DecodeError::OutOfRange { position, byte_length, available } = *error {
                let end = position as u128 + u128::from(byte_length);
                prop_assert!(end > available as u128 && available <= bytes.len(), "{:?}", error);
            }
        }
    }

    /// A struct's size can come from its type or from the caller. Both
    /// reads must return the same bytes or the same out-of-range error.
    #[test]
    fn fixed_structs_read_like_structs_of_the_same_size(
        bytes in vec(byte(), 0..64),
        position in position(),
    ) {
        let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
        prop_assert_eq!(
            reader.get_struct_bytes::<16>(position).map(<[u8; 16]>::as_slice),
            reader.get_struct(position, 16)
        );
        prop_assert_eq!(
            reader.get_struct_bytes::<0>(position).map(<[u8; 0]>::as_slice),
            reader.get_struct(position, 0)
        );
    }

    /// A string's bytes, at any address, read as the string that
    /// `str::from_utf8()` reads, or fail with its error: ASCII, other UTF-8,
    /// ASCII with a byte of anything else or a character anywhere in it,
    /// and text of characters of every length, as it is, with bytes
    /// overwritten, and cut anywhere
    #[test]
    fn test_strings_read_as_utf8_reads_them_at_any_address(
        utf8 in string_bytes(),
        byte_offset in 0..8_usize,
    ) {
        let mut bytes = u32::try_from(utf8.len()).unwrap().to_le_bytes().to_vec();
        bytes.extend(&utf8);
        let copy = at_byte_offset(&bytes, byte_offset);

        let read = TableReader::new(copy.bytes(), TableLayout::DEFAULT).get_str(0);
        match std::str::from_utf8(&utf8) {
            Ok(string) => prop_assert_eq!(read, Ok(string)),
            Err(source) => prop_assert_eq!(read, Err(DecodeError::InvalidUtf8 { position: 0, source })),
        }
    }
}

/// Strings of ASCII of every length up to 72, past the length from which the
/// standard library checks ASCII, with a byte that isn't ASCII at each
/// position in turn, at any address, read as `str::from_utf8()` reads them:
/// readers check short strings a word at a time, and the bytes that don't
/// fill a word by words that overlap the others, and check UTF-8 from 16
/// bytes in blocks of 16. Under Miri, which interprets each read about 100
/// times slower, each position takes one of the bytes in turn.
#[test]
fn test_strings_with_a_non_ascii_byte_anywhere_read_as_utf8_reads_them() {
    const BYTES: [u8; 3] = [0x80, 0xc3, 0xff];

    for length in 0..=72 {
        let ascii: Vec<u8> = (b'!'..=b'~').cycle().take(length).collect();
        assert_reads_as_utf8(&ascii);

        for position in 0..length {
            let bytes = if cfg!(miri) {
                &BYTES[position % BYTES.len()..][..1]
            } else {
                &BYTES[..]
            };

            for &byte in bytes {
                let mut bytes = ascii.clone();
                bytes[position] = byte;
                assert_reads_as_utf8(&bytes);
            }
        }
    }
}

/// Checks that a string field holding `utf8`, at any address, reads as
/// `str::from_utf8()` reads it: at every byte offset from a multiple of 8,
/// or under Miri, at one that's aligned and one that isn't
fn assert_reads_as_utf8(utf8: &[u8]) {
    let mut bytes = u32::try_from(utf8.len()).unwrap().to_le_bytes().to_vec();
    bytes.extend(utf8);

    let expected = std::str::from_utf8(utf8)
        .map(str::as_bytes)
        .map_err(|source| DecodeError::InvalidUtf8 {
            position: 0,
            source,
        });

    let byte_offsets: &[usize] = if cfg!(miri) {
        &[0, 3]
    } else {
        &[0, 1, 2, 3, 4, 5, 6, 7]
    };
    for &byte_offset in byte_offsets {
        let copy = at_byte_offset(&bytes, byte_offset);
        let read = TableReader::new(copy.bytes(), TableLayout::DEFAULT).get_str(0);
        // As bytes, which print where a reader returned a string that isn't
        // valid UTF-8 as one
        assert_eq!(
            read.map(str::as_bytes),
            expected,
            "{utf8:?} at {byte_offset}"
        );
    }
}

/// The bytes of strings: ASCII, any UTF-8, any bytes, ASCII with one byte
/// of anything replaced, so that a string is ASCII but for that byte, or
/// with a character of any length inserted, and text of characters of every
/// length, with up to 3 bytes overwritten, and cut short anywhere, where a
/// character can be incomplete
fn string_bytes() -> impl Strategy<Value = Vec<u8>> {
    // Up to past 2 chunks of 64 bytes, which readers skip when they're ASCII
    let ascii = || vec(0..0x80_u8, 0..160);
    let one_other = (ascii(), any::<Index>(), any::<u8>()).prop_map(|(mut ascii, at, byte)| {
        if !ascii.is_empty() {
            let at = at.index(ascii.len());
            ascii[at] = byte;
        }
        ascii
    });
    let one_character =
        (ascii(), any::<Index>(), any::<char>()).prop_map(|(mut ascii, at, character)| {
            let at = at.index(ascii.len() + 1);
            let mut utf8 = [0; 4];
            ascii.splice(at..at, character.encode_utf8(&mut utf8).bytes());
            ascii
        });
    let overwritten =
        (text(), vec((any::<Index>(), any::<u8>()), 1..=3)).prop_map(|(mut text, overwrites)| {
            if !text.is_empty() {
                for (at, byte) in overwrites {
                    *at.get_mut(&mut text) = byte;
                }
            }
            text
        });
    let cut = (text(), any::<Index>()).prop_map(|(mut text, at)| {
        text.truncate(at.index(text.len() + 1));
        text
    });

    prop_oneof![
        ascii(),
        any::<String>().prop_map(String::into_bytes),
        vec(any::<u8>(), 0..80),
        one_other,
        one_character,
        text(),
        overwritten,
        cut,
    ]
}

/// Text of up to 480 bytes, of characters of 1 to 4 bytes in UTF-8, of which
/// most aren't ASCII
fn text() -> impl Strategy<Value = Vec<u8>> {
    let character = prop_oneof![
        2 => char::range(' ', '~'),
        1 => char::range('\u{80}', '\u{7ff}'),
        1 => char::range('\u{800}', '\u{ffff}'),
        1 => char::range('\u{1_0000}', '\u{10_ffff}'),
    ];

    vec(character, 0..120).prop_map(|characters| String::from_iter(characters).into_bytes())
}

/// Bytes, mostly small, so that offsets, counts and lengths often lie
/// within them, and some 0xff
fn byte() -> impl Strategy<Value = u8> {
    prop_oneof![4 => Just(0), 4 => 1..16_u8, 1 => Just(0xff), 1 => any::<u8>()]
}

/// Positions within small bytes, and up to the largest
fn position() -> impl Strategy<Value = usize> {
    prop_oneof![8 => 0..80_usize, 1 => Just(usize::MAX), 1 => any::<usize>()]
}

/// Indexes of fields that a small table holds, and up to the largest
fn index() -> impl Strategy<Value = usize> {
    prop_oneof![8 => 0..12_usize, 1 => Just(usize::MAX), 1 => any::<usize>()]
}

/// Sizes of structs, of 0 and more bytes, and up to the largest, whose
/// arrays' byte lengths overflow
fn size() -> impl Strategy<Value = usize> {
    prop_oneof![8 => 0..16_usize, 1 => Just(usize::MAX), 1 => any::<usize>()]
}

/// Everything that a test reads from arbitrary bytes, to compare between
/// copies of them
#[derive(Debug, PartialEq)]
struct Reads {
    table: Result<Table, ReadError>,
    fields: Vec<Result<Field, ReadError>>,
    size: Result<usize, DecodeError>,
    version: Result<u32, DecodeError>,
    field_offset: Result<usize, DecodeError>,
    struct_bytes: Result<Vec<u8>, DecodeError>,
    struct_array: Result<Vec<u8>, DecodeError>,
}

impl Reads {
    /// Reads `bytes` as `table`, and reads each of its root fields at its
    /// own root offset, at root offset `index` and at `position`, and a
    /// struct and an array of structs of `size` bytes at `position`
    fn of(bytes: &[u8], table: &Table, position: usize, index: usize, size: usize) -> Self {
        let layout = table.layout;
        let mut fields = Vec::with_capacity(3 * table.fields.len());
        for (root_index, field) in table.fields.iter().enumerate() {
            fields.push(read_root_field(bytes, layout, root_index, field));
            fields.push(read_root_field(bytes, layout, index, field));
            fields.push(read_field(bytes, layout, position, field));
        }

        let reader = TableReader::new(bytes, layout.unversioned());
        let versioned = TableReader::new(bytes, layout.unversioned().with_version(0));

        Self {
            table: read_table(bytes, table),
            fields,
            size: reader.size(),
            version: versioned.version(),
            field_offset: reader.field_offset(position, index),
            struct_bytes: reader.get_struct(position, size).map(<[u8]>::to_vec),
            struct_array: reader.get_struct_array(position, size).map(<[u8]>::to_vec),
        }
    }

    fn read_errors(&self) -> impl Iterator<Item = &ReadError> {
        let reads = iter::once(self.table.as_ref().err())
            .chain(self.fields.iter().map(|field| field.as_ref().err()));

        reads.flatten()
    }

    fn decode_errors(&self) -> Vec<&DecodeError> {
        let read_errors = self.read_errors().filter_map(|error| match error {
            ReadError::Decode(error) => Some(error),
            _ => None,
        });

        let errors = [
            self.size.as_ref().err(),
            self.version.as_ref().err(),
            self.field_offset.as_ref().err(),
            self.struct_bytes.as_ref().err(),
            self.struct_array.as_ref().err(),
        ];

        read_errors.chain(errors.into_iter().flatten()).collect()
    }
}

// The conformance suite's invalid cases and reads give the kinds and numbers
// of decode errors, which every runtime reports. These examples are Rust's
// own: its messages and sources, and positions, indexes and sizes as large
// as a usize.

#[test]
fn a_scalar_can_end_at_the_last_byte_but_cannot_wrap() {
    let mut bytes = [0; 9];
    bytes[8] = 128;
    let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
    assert_eq!(reader.get_f64(1).unwrap().to_bits(), (-0.0_f64).to_bits());

    for position in [2, usize::MAX - 7, usize::MAX] {
        assert_eq!(
            reader.get_u64(position),
            Err(DecodeError::OutOfRange {
                position,
                byte_length: 8,
                available: bytes.len(),
            })
        );
    }
}

#[test]
fn test_describe_out_of_range() {
    let reader = TableReader::new(&[0; 8], TableLayout::DEFAULT);

    let error = reader.get_i64(usize::MAX).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "Read exceeds the supplied buffer: 8 bytes at {} of 8",
            usize::MAX
        )
    );
    assert!(error.source().is_none());

    assert!(reader.root_offset(usize::MAX).is_err());
    assert!(reader.field_offset(usize::MAX, usize::MAX).is_err());
}

#[test]
fn test_describe_vector_item_that_ends_before_it_starts() {
    // A count of 2 puts the first item after the ends, at 12, but it ends
    // at 11
    let bytes = [2, 0, 0, 0, 11, 0, 0, 0, 12, 0, 0, 0];
    let vector = TableReader::new(&bytes, TableLayout::DEFAULT)
        .get_vector(0)
        .unwrap();

    let error = vector.get(0).unwrap().unwrap_err();
    assert_eq!(
        error.to_string(),
        "The vector item at 12 ends before it starts, at 11"
    );
    assert!(error.source().is_none());

    // An index past the count finds no item
    assert_eq!(vector.get_in_place(2), None);
    assert_eq!(vector.get(2), None);
}

/// Structs as large as a usize make byte lengths past u64 on 64-bit hosts,
/// which saturate
#[test]
fn test_saturate_byte_length_of_structs_as_large_as_a_usize() {
    let bytes = [255, 255, 255, 255, 0, 0, 0, 0];
    let reader = TableReader::new(&bytes, TableLayout::DEFAULT);

    assert_eq!(
        reader.get_struct_array(0, usize::MAX),
        Err(DecodeError::OutOfRange {
            position: 4,
            byte_length: 0xffff_ffff_u64.saturating_mul(usize::MAX as u64),
            available: 8
        })
    );
}

#[test]
fn test_describe_invalid_utf8_with_its_source() {
    let bytes = [1, 0, 0, 0, 0x80];

    let error = TableReader::new(&bytes, TableLayout::DEFAULT)
        .get_str(0)
        .unwrap_err();
    assert_eq!(error.to_string(), "The string at 0 isn't valid UTF-8");
    assert!(error.source().is_some());
}

#[test]
fn test_describe_unsupported_version() {
    let layout = TableLayout::DEFAULT.sized().with_version(2);
    let mut builder = TableBuilder::new(1, layout).unwrap();
    builder.set_u8(42).unwrap();
    let bytes = builder.to_bytes().unwrap();

    let version = TableReader::new(&bytes, layout).version().unwrap();
    let error = DecodeError::UnsupportedVersion {
        version,
        supported: 1,
    };

    assert_eq!(
        error.to_string(),
        "Unsupported format version 2; the reader reads version 1"
    );
    assert!(error.source().is_none());
}

#[test]
fn test_describe_version_outside_range() {
    let layout = TableLayout::DEFAULT.sized().with_version(4);
    let mut builder = TableBuilder::new(1, layout).unwrap();
    builder.set_u8(42).unwrap();
    let bytes = builder.to_bytes().unwrap();

    let version = TableReader::new(&bytes, layout).version().unwrap();
    let error = DecodeError::VersionOutsideRange {
        version,
        first: 1,
        last: 3,
    };

    assert_eq!(
        error.to_string(),
        "Unsupported format version 4; the reader reads versions 1 to 3"
    );
    assert!(error.source().is_none());
}
