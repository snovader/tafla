//! The documents read from bytes at an odd address, where tafla's arrays
//! aren't aligned in memory, so that `ArrayView::to_cow()` copies them rather
//! than borrowing them.
//!
//! A table aligns its arrays to their element size from the table's start,
//! and `ArrayView` reads them in place where the bytes' address keeps them
//! aligned in memory, as an allocation does. Bytes at an odd address, such as
//! a table within a larger message or a file read from an offset, leave
//! every column of the document unaligned, and each is copied. The shared
//! workloads read only aligned bytes, so only tafla's runtime and tafla-gen's
//! code, which read through `ArrayView`, time this, in Rust's suite alone.

use std::borrow::Cow;

use crate::codec::{Error, Workload};
use crate::workloads::{Document, DocumentShape, Shape};

/// Bytes copied to start one byte past an address aligned to 8 bytes
pub struct OddAddress {
    buffer: Vec<u8>,
    start: usize,
}

impl OddAddress {
    pub fn new(bytes: &[u8]) -> Self {
        let mut buffer = vec![0; bytes.len() + 8];
        let start = buffer.as_ptr().align_offset(8) + 1;
        buffer.truncate(start + bytes.len());
        buffer[start..].copy_from_slice(bytes);

        Self { buffer, start }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buffer[self.start..]
    }
}

/// Writes `input` with `codec`, and checks that it reads it back from bytes
/// at an odd address, copying every column
///
/// # Errors
///
/// The codec's error, or an error that names the codec when it reads back
/// other values or borrows a column.
pub fn write<C: Workload<DocumentShape>>(
    codec: C,
    input: &Document<'_>,
) -> Result<OddAddress, Error> {
    let name = C::NAME;
    let bytes = OddAddress::new(codec.serialize(input)?.as_ref());
    let output = codec.deserialize(bytes.bytes())?;

    if !DocumentShape::same(&output, input) {
        return Err(format!("{name} didn't read back the document at an odd address").into());
    }

    let copied = matches!(
        (&output.keys, &output.a, &output.b),
        (Cow::Owned(_), Cow::Owned(_), Cow::Owned(_))
    );
    if !copied {
        return Err(format!("{name} borrowed a column at an odd address").into());
    }

    Ok(bytes)
}
