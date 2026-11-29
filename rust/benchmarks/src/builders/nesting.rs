//! Tables nested deep around a table that needs 8-byte alignment, so that
//! each of them is padded

use tafla::{BuildError, InPlaceTable, TableBuilder, TableLayout, TableReader};

use super::{BUILDERS, IN_PLACE, Shape, Variant, expect, nested_table};
use crate::codec::Error;
use crate::workloads::thousands;

/// The depths of the nesting
const DEPTHS: [usize; 4] = [1, 10, 100, 1_000];

/// The nesting that only a long run times
const LONG_DEPTH: usize = 1_000;

/// The arrays of bytes of the innermost table, after its array of float64s
const BYTE_ARRAYS: usize = 500;

/// Sets the innermost table's fields on `$table`, a builder or a table in
/// place, whose setters are alike
macro_rules! innermost_fields {
    ($table:ident, $input:expr) => {
        $table.set_f64_array($input.floats.as_slice())?;
        for _ in 0..BYTE_ARRAYS {
            $table.set_u8_array($input.bytes.as_slice())?;
        }
    };
}

/// Tables nested `depth + 1` deep around a table that's padded.
///
/// The root table has 1 field, the level table of level `depth`. The level
/// table of level `k` has 2 fields: 1 as a uint8, and the level table of
/// level `k - 1`, or for level 0 the innermost table. The innermost table
/// has 501 fields: an array of four float64s, and 500 arrays of 200 bytes.
/// Its float64s need 8-byte alignment from the table's start, and so does
/// every table around it, which a uint8 before it leaves unaligned, so each
/// level is padded.
pub struct Nesting {
    pub name: String,
    pub depth: usize,
    /// The innermost table's float64s: four 1.5s
    pub floats: Vec<f64>,
    /// Each of the innermost table's arrays of bytes: 200 7s
    pub bytes: Vec<u8>,
}

/// The nestings of depth 1, 10, 100 and 1,000
pub fn nestings() -> Vec<Nesting> {
    DEPTHS
        .iter()
        .map(|&depth| Nesting {
            name: format!("padded nesting of depth {}", thousands(depth)),
            depth,
            floats: vec![1.5; 4],
            bytes: vec![7; 200],
        })
        .collect()
}

impl Shape for Nesting {
    const VARIANTS: &'static [Variant<Self>] = &[
        Variant {
            name: BUILDERS,
            write: builders,
        },
        Variant {
            name: IN_PLACE,
            write: in_place,
        },
    ];

    fn name(&self) -> &str {
        &self.name
    }

    fn is_long(&self) -> bool {
        self.depth >= LONG_DEPTH
    }

    fn read(&self, bytes: &[u8]) -> Result<(), Error> {
        let root = TableReader::new(bytes, TableLayout::DEFAULT);
        let mut table = nested_table(&root, root.root_offset(0)?)?;
        for level in (0..=self.depth).rev() {
            let value = table.get_u8(table.root_offset(0)?)?;
            expect(&format!("The uint8 of level {level}"), value, 1)?;
            table = nested_table(&table, table.root_offset(1)?)?;
        }

        let floats = table.get_f64_array(table.root_offset(0)?)?;
        // By their bits, as the suites compare floats
        let bits: Vec<u64> = floats.iter().map(f64::to_bits).collect();
        let expected: Vec<u64> = self.floats.iter().map(|value| value.to_bits()).collect();
        expect("The innermost float64s' bits", bits.as_slice(), &expected)?;
        let position = floats.as_bytes().as_ptr().addr() - bytes.as_ptr().addr();
        expect("The float64s' position modulo 8", position % 8, 0)?;

        for index in 1..=BYTE_ARRAYS {
            let array = table.get_u8_array(table.root_offset(index)?)?;
            expect(&format!("Innermost array {index}"), array, &self.bytes)?;
        }

        Ok(())
    }
}

/// Each table from a builder of its own, which the builder of the table
/// around it takes with `set_table()`
#[inline(never)]
fn builders(input: &Nesting) -> Result<Vec<u8>, BuildError> {
    let mut inner = TableBuilder::new(1 + BYTE_ARRAYS, TableLayout::DEFAULT)?;
    innermost_fields!(inner, input);

    for _ in 0..=input.depth {
        let mut level = TableBuilder::new(2, TableLayout::DEFAULT)?;
        level.set_u8(1)?;
        level.set_table(inner)?;
        inner = level;
    }

    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_table(inner)?;

    root.to_bytes()
}

/// Every table recorded in place in the root's builder, each in its
/// parent's `set_table_with()`
#[inline(never)]
fn in_place(input: &Nesting) -> Result<Vec<u8>, BuildError> {
    let mut root = TableBuilder::new(1, TableLayout::DEFAULT)?;
    root.set_table_with(2, |table| level_in_place(table, input.depth, input))?;

    root.to_bytes()
}

/// Sets the fields of the level table of level `level`, and of the tables
/// within it
fn level_in_place<'a>(
    table: &mut InPlaceTable<'_, 'a>,
    level: usize,
    input: &'a Nesting,
) -> Result<(), BuildError> {
    table.set_u8(1)?;
    if level > 0 {
        return table.set_table_with(2, |inner| level_in_place(inner, level - 1, input));
    }

    table.set_table_with(1 + BYTE_ARRAYS, |inner| {
        innermost_fields!(inner, input);
        Ok(())
    })
}
