//! The names that a TypeScript or JavaScript module declares for a schema's
//! definitions and enums

use std::fmt;

use super::typed_array;
use crate::model::{Definition, Enum, Scalar};

/// A name that a module declares and exports: a definition's or an enum's, or
/// one that the generated code derives from it, such as `PointFields`. It's
/// displayed as the module's own code refers to it.
///
/// A name that would hide a built-in that the module refers to, such as
/// `Uint8Array`, the view of an array of `Uint8`s, takes a `_` after in the
/// module, which no name of a schema holds, and is exported without it. So
/// the generated code writes a built-in by its plain name, and refers to what
/// a schema declares through this type alone, but for prose, which names it as
/// the schema does.
#[derive(Clone, Copy)]
pub struct ModuleName<'a> {
    /// The name of the definition or the enum in the schema
    declared: &'a str,
    /// What the generated code adds to it
    suffix: &'static str,
    hides_built_in: bool,
}

impl<'a> ModuleName<'a> {
    /// The class of a message, a table or a struct
    pub fn class(definition: &'a Definition) -> Self {
        Self::new(&definition.name, "")
    }

    /// The type of the fields that write a definition
    pub fn fields(definition: &'a Definition) -> Self {
        Self::new(&definition.name, "Fields")
    }

    /// The class that views an array of a struct or a vector of a table
    pub fn view(definition: &'a Definition) -> Self {
        let suffix = if definition.is_struct() {
            "Array"
        } else {
            "Vector"
        };
        Self::new(&definition.name, suffix)
    }

    /// The object of an enum's values, and the type of them
    pub fn enumeration(enumeration: &'a Enum) -> Self {
        Self::new(&enumeration.name, "")
    }

    fn new(declared: &'a str, suffix: &'static str) -> Self {
        let hides_built_in =
            built_ins().any(|built_in| built_in.strip_suffix(suffix) == Some(declared));

        Self {
            declared,
            suffix,
            hides_built_in,
        }
    }

    /// The statement that exports the name as the schema has it, if the
    /// module declares it by another
    pub fn alias(self) -> Option<String> {
        self.hides_built_in
            .then(|| format!("export {{ {self} as {}{} }};", self.declared, self.suffix))
    }
}

impl fmt::Display for ModuleName<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.declared)?;
        formatter.write_str(self.suffix)?;
        if self.hides_built_in {
            formatter.write_str("_")?;
        }
        Ok(())
    }
}

/// The built-ins that a module refers to and that a schema can name, or have
/// the generated code name, something after. They aren't the names that
/// `reserved.rs` lists, which declarations can't take in any target: it lists
/// neither `DataView` nor `Float16Array`, so that schemas can declare them,
/// and only declarations are checked against it, not the names derived from
/// them. `tests/diagnostics.rs` checks that each name that the generated code
/// refers to is in one of the two. Enums name `Object`, which a schema may
/// well declare, through `globalThis` instead.
fn built_ins() -> impl Iterator<Item = &'static str> {
    Scalar::ALL.into_iter().map(typed_array).chain(["DataView"])
}
