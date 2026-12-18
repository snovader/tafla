//! The cases that targets write names in, which the checker checks too, so
//! that names distinct in a schema stay distinct in each target

/// A `snake_case` name in `camelCase`, as TypeScript, JavaScript and Java
/// write fields. It drops the underscores, so names that differ only in an
/// underscore before a digit are the same: `a_1` and `a1` are both `a1`.
pub fn camel_case(snake: &str) -> String {
    joined_case(snake, false)
}

/// A `snake_case` name in `PascalCase`, as Go exports names and C# names
/// members. It drops the underscores, as [`camel_case()`] does.
pub fn pascal_case(snake: &str) -> String {
    joined_case(snake, true)
}

fn joined_case(snake: &str, mut capitalize: bool) -> String {
    let mut result = String::with_capacity(snake.len());

    for word in snake.split('_') {
        let mut characters = word.chars();
        if let Some(first) = characters.next() {
            result.push(if capitalize {
                first.to_ascii_uppercase()
            } else {
                first.to_ascii_lowercase()
            });
            result.push_str(characters.as_str());
            capitalize = true;
        }
    }

    result
}
