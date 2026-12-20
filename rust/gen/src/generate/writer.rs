//! Indented output, and line breaking for calls that's close enough to each
//! language's formatter that the formatter leaves generated code as it is.

pub struct CodeWriter {
    output: String,
    depth: usize,
    indent: &'static str,
}

impl CodeWriter {
    pub const fn new(indent: &'static str) -> Self {
        Self {
            output: String::new(),
            depth: 0,
            indent,
        }
    }

    pub fn line(&mut self, text: impl AsRef<str>) {
        let text = text.as_ref();
        if !text.is_empty() {
            self.write_indent();
            self.output.push_str(text);
        }
        self.output.push('\n');
    }

    fn write_indent(&mut self) {
        for _ in 0..self.depth {
            self.output.push_str(self.indent);
        }
    }

    /// An empty line, unless the last line is empty or opened a block
    pub fn blank(&mut self) {
        self.blanks(1);
    }

    /// Ends the output with `count` empty lines, unless it's empty or the last
    /// line opened a block
    pub fn blanks(&mut self, count: usize) {
        if self.output.is_empty() || self.output.ends_with("{\n") || self.output.ends_with(":\n") {
            return;
        }
        while self.output.ends_with("\n\n") {
            self.output.pop();
        }
        for _ in 0..count {
            self.output.push('\n');
        }
    }

    pub const fn indent(&mut self) {
        self.depth += 1;
    }

    pub const fn dedent(&mut self) {
        self.depth -= 1;
    }

    pub fn open(&mut self, text: impl AsRef<str>) {
        self.line(text);
        self.depth += 1;
    }

    pub fn close(&mut self, text: impl AsRef<str>) {
        self.depth -= 1;
        self.line(text);
    }

    pub fn lines(&mut self, lines: &[String]) {
        for line in lines {
            self.line(line);
        }
    }

    /// The width of the current depth's indentation
    pub const fn indentation(&self) -> usize {
        self.depth * self.indent.len()
    }

    /// Whether a line of `text` fits within the style's width at the current
    /// depth
    pub const fn fits(&self, style: &Style, text: &str) -> bool {
        self.depth * self.indent.len() + text.len() <= style.width
    }

    /// Writes `prefix` + `expression` + `suffix`, broken over lines when it
    /// doesn't fit
    pub fn statement(&mut self, style: &Style, prefix: &str, expression: &Expr, suffix: &str) {
        let width = style.width.saturating_sub(self.indentation());

        // Most statements fit. Write the flat form straight into the
        // output and reuse it to decide where to wrap the others.
        let start = self.output.len();
        self.write_indent();
        let content = self.output.len();
        self.output.push_str(prefix);
        let body = self.output.len();
        expression.write_flat(&mut self.output);

        let flat = &self.output[body..];
        if !style.fits(prefix, expression, flat, suffix, width) {
            let lines = style.wrap(prefix, expression, flat, suffix, width);
            self.output.truncate(start);
            self.lines(&lines);
            return;
        }

        self.output.push_str(suffix);
        if self.output.len() == content {
            // Like line(), leave an empty line unindented.
            self.output.truncate(start);
        }
        self.output.push('\n');
    }

    pub fn finish(mut self) -> String {
        while self.output.ends_with("\n\n") {
            self.output.pop();
        }
        self.output
    }
}

/// An expression that may need breaking over lines
#[derive(Clone, Debug)]
pub enum Expr {
    Text(String),
    Call(String, Vec<Expr>),
    /// An object literal of `key: value` entries, which oxfmt hugs
    Object(Vec<(String, String)>),
    /// A Rust closure of its parameters, such as `|item|`, and its body,
    /// which rustfmt puts in a block when it doesn't fit, and overflows from
    /// the end of a call's arguments
    Closure(String, Box<Self>),
}

pub fn text(text: impl Into<String>) -> Expr {
    Expr::Text(text.into())
}

pub fn call(callee: impl Into<String>, arguments: Vec<Expr>) -> Expr {
    Expr::Call(callee.into(), arguments)
}

pub fn closure(parameters: impl Into<String>, body: Expr) -> Expr {
    Expr::Closure(parameters.into(), Box::new(body))
}

impl Expr {
    const fn is_closure(&self) -> bool {
        matches!(self, Self::Closure(..))
    }

    pub fn flat(&self) -> String {
        let mut output = String::new();
        self.write_flat(&mut output);
        output
    }

    fn write_flat(&self, output: &mut String) {
        match self {
            Self::Text(text) => output.push_str(text),
            Self::Call(callee, arguments) => {
                output.push_str(callee);
                output.push('(');
                for (index, argument) in arguments.iter().enumerate() {
                    if index != 0 {
                        output.push_str(", ");
                    }
                    argument.write_flat(output);
                }
                output.push(')');
            }
            Self::Object(entries) => {
                output.push_str("{ ");
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index != 0 {
                        output.push_str(", ");
                    }
                    write_object_entry(output, key, value);
                }
                output.push_str(" }");
            }
            Self::Closure(parameters, body) => {
                output.push_str(parameters);
                output.push(' ');
                body.write_flat(output);
            }
        }
    }
}

/// An entry of an object literal, in shorthand when its value is the variable
/// that its key names
fn write_object_entry(output: &mut String, key: &str, value: &str) {
    output.push_str(key);
    if key != value {
        output.push_str(": ");
        output.push_str(value);
    }
}

/// The arguments between the parentheses of an already flattened call
fn flat_arguments<'a>(callee: &str, flat: &'a str) -> &'a str {
    &flat[callee.len() + 1..flat.len() - 1]
}

/// How a language's formatter breaks calls that don't fit
pub struct Style {
    pub width: usize,
    pub indent: &'static str,
    /// Whether broken arguments end with a comma
    pub trailing_comma: bool,
    /// Whether arguments that fit on one line together get that line before
    /// they get one line each, as Black and Ruff do
    pub hug_arguments: bool,
    /// The widest that a call's arguments can be on one line, as rustfmt's
    /// `fn_call_width`
    pub max_arguments_width: Option<usize>,
}

impl Style {
    fn render(&self, prefix: &str, expression: &Expr, suffix: &str, width: usize) -> Vec<String> {
        let flat = expression.flat();
        if self.fits(prefix, expression, &flat, suffix, width) {
            return vec![format!("{prefix}{flat}{suffix}")];
        }
        self.wrap(prefix, expression, &flat, suffix, width)
    }

    fn fits(
        &self,
        prefix: &str,
        expression: &Expr,
        flat: &str,
        suffix: &str,
        width: usize,
    ) -> bool {
        if prefix.len() + flat.len() + suffix.len() > width {
            return false;
        }
        match (expression, self.max_arguments_width) {
            (Expr::Call(callee, _), Some(max)) => flat_arguments(callee, flat).len() <= max,
            _ => true,
        }
    }

    fn wrap(
        &self,
        prefix: &str,
        expression: &Expr,
        flat: &str,
        suffix: &str,
        width: usize,
    ) -> Vec<String> {
        let inner = width.saturating_sub(self.indent.len());
        match expression {
            Expr::Text(_) => vec![format!("{prefix}{flat}{suffix}")],
            Expr::Object(entries) => {
                let mut lines = vec![format!("{prefix}{{")];
                for (index, (key, value)) in entries.iter().enumerate() {
                    let mut line =
                        String::with_capacity(self.indent.len() + key.len() + value.len() + 3);
                    line.push_str(self.indent);
                    write_object_entry(&mut line, key, value);
                    if index + 1 < entries.len() || self.trailing_comma {
                        line.push(',');
                    }
                    lines.push(line);
                }
                lines.push(format!("}}{suffix}"));
                lines
            }
            Expr::Closure(parameters, body) => {
                self.block(format!("{prefix}{parameters} {{"), body, suffix, inner)
            }
            Expr::Call(callee, arguments) => {
                // Hug a lone object, as Prettier and oxfmt do
                if let [Expr::Object(_)] = arguments.as_slice() {
                    return self.render(
                        &format!("{prefix}{callee}("),
                        &arguments[0],
                        &format!("){suffix}"),
                        width,
                    );
                }
                if let Some(lines) = self.overflow_closure(prefix, callee, arguments, suffix, width)
                {
                    return lines;
                }

                let mut lines = vec![format!("{prefix}{callee}(")];
                let joined = flat_arguments(callee, flat);

                if self.hug_arguments && (arguments.len() == 1 || joined.len() <= inner) {
                    if arguments.len() == 1 {
                        lines.extend(self.indented(&arguments[0], "", inner));
                    } else {
                        lines.push(format!("{}{joined}", self.indent));
                    }
                } else {
                    for (index, argument) in arguments.iter().enumerate() {
                        let comma = if index + 1 < arguments.len() || self.trailing_comma {
                            ","
                        } else {
                            ""
                        };
                        lines.extend(self.indented(argument, comma, inner));
                    }
                }

                lines.push(format!("){suffix}"));
                lines
            }
        }
    }

    /// A call whose last argument is its only closure, with the other
    /// arguments on the call's line and the closure's body in a block, as
    /// rustfmt writes it when that line and its arguments fit
    fn overflow_closure(
        &self,
        prefix: &str,
        callee: &str,
        arguments: &[Expr],
        suffix: &str,
        width: usize,
    ) -> Option<Vec<String>> {
        // rustfmt overflows the last argument only if it's the call's one closure
        let (Expr::Closure(parameters, body), leading) = arguments.split_last()? else {
            return None;
        };
        if leading.iter().any(Expr::is_closure) {
            return None;
        }

        let mut first = String::new();
        for argument in leading {
            argument.write_flat(&mut first);
            first.push_str(", ");
        }
        first.push_str(parameters);
        first.push_str(" {");

        // rustfmt counts the call's ")" and the suffix after the block as if
        // they ended the first line.
        let line = prefix.len() + callee.len() + 1 + first.len() + 1 + suffix.len();
        let max_arguments = self.max_arguments_width.unwrap_or(usize::MAX);
        if line > width || first.len() > max_arguments {
            return None;
        }

        let inner = width.saturating_sub(self.indent.len());
        let opening = format!("{prefix}{callee}({first}");
        Some(self.block(opening, body, &format!("){suffix}"), inner))
    }

    /// `opening`, which opens a block, then `body` in the block's `inner`
    /// columns, then `suffix` after the block
    fn block(&self, opening: String, body: &Expr, suffix: &str, inner: usize) -> Vec<String> {
        let mut lines = vec![opening];
        lines.extend(self.indented(body, "", inner));
        lines.push(format!("}}{suffix}"));
        lines
    }

    fn indented(&self, expression: &Expr, suffix: &str, width: usize) -> Vec<String> {
        self.render("", expression, suffix, width)
            .into_iter()
            .map(|line| format!("{}{line}", self.indent))
            .collect()
    }
}

/// A `/** ... */` comment, as `JSDoc` and Javadoc write them, on one line when
/// it's one line of text
pub fn doc_comment(docs: &[String]) -> Vec<String> {
    match docs {
        [] => Vec::new(),
        [line] => vec![format!("/** {} */", comment_text(line))],
        lines => {
            let mut comment = vec!["/**".to_owned()];
            comment.extend(
                lines
                    .iter()
                    .map(|line| format!(" * {}", comment_text(line)).trim_end().to_owned()),
            );
            comment.push(" */".to_owned());
            comment
        }
    }
}

/// A line of a schema's documentation with its text outside Markdown's code
/// spans escaped, and its code spans as they are. A code span starts at
/// every other backtick, and ends at the next or at the end of the line, as
/// Java's `{@code ...}` does.
pub fn escape_outside_code_spans(line: &str, escape: impl Fn(&str) -> String) -> String {
    let mut escaped = String::with_capacity(line.len());
    for (index, part) in line.split('`').enumerate() {
        if index > 0 {
            escaped.push('`');
        }
        if index % 2 == 0 {
            escaped.push_str(&escape(part));
        } else {
            escaped.push_str(part);
        }
    }
    escaped
}

/// Text for a `/* ... */` comment, with `*/` written as an HTML entity, which
/// `JSDoc` and Javadoc render as the characters, so that it doesn't end the
/// comment
pub fn comment_text(text: &str) -> String {
    text.replace("*/", "*&#47;")
}
