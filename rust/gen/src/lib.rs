#![doc = include_str!("../README.md")]

mod check;
pub mod cli;
mod diagnostic;
mod generate;
mod lexer;
mod model;
mod naming;
mod parser;
#[cfg(target_family = "wasm")]
mod wasm;

pub use diagnostic::{Diagnostic, Span};
pub use generate::{GeneratedFile, InvalidJavaPackage, JavaPackage, Options, Target};
pub use model::Schema;

/// Parses and checks a schema.
///
/// # Errors
///
/// Returns the first syntax error, or every error the checks find.
pub fn parse(source: &str) -> Result<Schema, Vec<Diagnostic>> {
    let declarations = parser::parse(source).map_err(|error| vec![error])?;
    check::check(&declarations)
}

/// Generates the code for a schema, whose file name names the output files
///
/// # Errors
///
/// Returns the schema's errors, as [`parse`] does.
pub fn compile(
    file_name: &str,
    source: &str,
    target: Target,
    options: &Options,
) -> Result<Vec<GeneratedFile>, Vec<Diagnostic>> {
    let schema = parse(source)?;

    Ok(generate::generate(&schema, file_name, target, options))
}

/// Generates the Rust code for a schema without packing its small vector
/// items into words: the code that [`compile()`] generated before it packed
/// them, which writes the same bytes.
///
/// For the benchmark of tafla's own suite that times the two side by side,
/// and the tests that compare their bytes. It's outside the compatibility
/// promise of the rest of the API, and the command doesn't offer it.
///
/// # Errors
///
/// Returns the schema's errors, as [`parse`] does.
#[doc(hidden)]
pub fn compile_unpacked_rust(
    file_name: &str,
    source: &str,
    options: &Options,
) -> Result<Vec<GeneratedFile>, Vec<Diagnostic>> {
    let schema = parse(source)?;

    Ok(generate::generate_unpacked_rust(
        &schema, file_name, options,
    ))
}
