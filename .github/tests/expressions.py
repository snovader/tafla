"""GitHub Actions' expressions, as a workflow's `if:` and `${{ }}` evaluate them.

The subset that tafla's workflows use: literals, contexts with property and
index access and the `*` filter, the operators `! < <= > >= == != && ||`, and
the functions contains, startsWith, endsWith, format, join, toJSON, fromJSON
and the status functions. GitHub compares strings case-insensitively, and
converts operands of different types to numbers, as this does. An expression
that this doesn't understand raises ExpressionError rather than evaluating to
a plausible value.
"""

from __future__ import annotations

import json
import math
import re
from collections.abc import Callable, Mapping
from typing import Any

STATUS_FUNCTIONS = ("success", "failure", "cancelled", "always")

_TOKEN = re.compile(
    r"""
    \s*(?:
      (?P<number>0x[0-9a-fA-F]+|-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)
    | (?P<string>'(?:[^']|'')*')
    | (?P<operator>==|!=|<=|>=|&&|\|\||[!<>()\[\].,*])
    | (?P<name>[A-Za-z_][A-Za-z0-9_-]*)
    )
    """,
    re.VERBOSE,
)

_STATUS_CALL = re.compile(r"\b(?:" + "|".join(STATUS_FUNCTIONS) + r")\s*\(")

_INTERPOLATION = re.compile(r"\$\{\{(.*?)\}\}", re.DOTALL)


class ExpressionError(Exception):
    """An expression that doesn't parse, or that this evaluator doesn't support."""


class Filtered(list):
    """The array that the `*` filter makes, whose properties map over its items."""


def evaluate(
    expression: str,
    contexts: Mapping[str, Any],
    status: Mapping[str, bool] | None = None,
) -> Any:
    """Evaluates an expression, without its `${{ }}`, in the given contexts.

    `status` gives the status functions' results, which default to those of a
    run in which everything before succeeded.
    """
    parser = _Parser(
        expression,
        contexts,
        status or {"success": True, "failure": False, "cancelled": False},
    )
    value = parser.expression()
    parser.expect_end()
    return value


def evaluate_condition(
    condition: Any,
    contexts: Mapping[str, Any],
    status: Mapping[str, bool] | None = None,
) -> bool:
    """Evaluates a job's or a step's `if:`, which may be written with `${{ }}` or
    without, and which GitHub prefixes with `success() &&` unless it calls a
    status function itself."""
    if condition is None:
        condition = "success()"
    if isinstance(condition, bool):
        condition = "true" if condition else "false"
    text = str(condition).strip()
    whole = _INTERPOLATION.fullmatch(text)
    if whole:
        text = whole.group(1).strip()
    if not _STATUS_CALL.search(text):
        text = f"success() && ({text})"
    return truthy(evaluate(text, contexts, status))


def interpolate(text: str, contexts: Mapping[str, Any]) -> str:
    """Replaces each `${{ }}` in a string with its value as a string."""
    return _INTERPOLATION.sub(
        lambda match: to_string(evaluate(match.group(1), contexts)), text
    )


def interpolate_value(value: Any, contexts: Mapping[str, Any]) -> Any:
    """Evaluates a value that is one `${{ }}` alone to its value, keeping its
    type, as GitHub does for a matrix's or an input's value, and interpolates
    any other string."""
    if isinstance(value, str):
        whole = _INTERPOLATION.fullmatch(value.strip())
        if whole:
            return evaluate(whole.group(1), contexts)
        return interpolate(value, contexts)
    return value


def truthy(value: Any) -> bool:
    if value is None or value is False:
        return False
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return not (value == 0 or math.isnan(value))
    if isinstance(value, str):
        return value != ""
    return True


def to_string(value: Any) -> str:
    if value is None:
        return ""
    if value is True:
        return "true"
    if value is False:
        return "false"
    if isinstance(value, float):
        if value.is_integer():
            return str(int(value))
        return repr(value)
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return value
    if isinstance(value, list):
        return "Array"
    return "Object"


def to_number(value: Any) -> float:
    if value is None:
        return 0.0
    if isinstance(value, bool):
        return 1.0 if value else 0.0
    if isinstance(value, (int, float)):
        return float(value)
    if isinstance(value, str):
        text = value.strip()
        if text == "":
            return 0.0
        try:
            return (
                float(int(text, 16)) if text.lower().startswith("0x") else float(text)
            )
        except ValueError:
            return math.nan
    return math.nan


def equals(left: Any, right: Any) -> bool:
    if (
        _is_primitive(left)
        and _is_primitive(right)
        and type(left) is not type(right)
        and not (_is_number(left) and _is_number(right))
    ):
        return to_number(left) == to_number(right)
    if isinstance(left, str) and isinstance(right, str):
        return left.casefold() == right.casefold()
    if isinstance(left, (list, dict)) or isinstance(right, (list, dict)):
        return left is right
    if _is_number(left) and _is_number(right):
        return float(left) == float(right)
    return left == right


def _is_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _is_primitive(value: Any) -> bool:
    return value is None or isinstance(value, (bool, int, float, str))


def _compare(left: Any, right: Any, operator: Callable[[Any, Any], bool]) -> bool:
    if isinstance(left, str) and isinstance(right, str):
        return operator(left.casefold(), right.casefold())
    left_number, right_number = to_number(left), to_number(right)
    if math.isnan(left_number) or math.isnan(right_number):
        return False
    return operator(left_number, right_number)


def _contains(search: Any, item: Any) -> bool:
    if isinstance(search, list):
        return any(equals(element, item) for element in search)
    return to_string(item).casefold() in to_string(search).casefold()


def _format(template: Any, *arguments: Any) -> str:
    def replace(match: re.Match[str]) -> str:
        if match.group(0) == "{{":
            return "{"
        if match.group(0) == "}}":
            return "}"
        index = int(match.group(1))
        if index >= len(arguments):
            raise ExpressionError(f"format() has no argument {index}")
        return to_string(arguments[index])

    return re.sub(r"\{\{|\}\}|\{(\d+)\}", replace, to_string(template))


def _join(values: Any, separator: Any = ",") -> str:
    if isinstance(values, list):
        return to_string(separator).join(to_string(value) for value in values)
    return to_string(values)


def _from_json(text: Any) -> Any:
    try:
        return json.loads(to_string(text))
    except json.JSONDecodeError as error:
        raise ExpressionError(f"fromJSON() of {text!r}: {error}") from error


_FUNCTIONS: dict[str, Callable[..., Any]] = {
    "contains": _contains,
    "startswith": lambda text, prefix: (
        to_string(text).casefold().startswith(to_string(prefix).casefold())
    ),
    "endswith": lambda text, suffix: (
        to_string(text).casefold().endswith(to_string(suffix).casefold())
    ),
    "format": _format,
    "join": _join,
    "tojson": lambda value: json.dumps(value, indent=2),
    "fromjson": _from_json,
}


class _Parser:
    """A recursive descent parser that evaluates as it parses, and evaluates
    both operands of `&&` and `||`, as no expression here has side effects."""

    def __init__(
        self, text: str, contexts: Mapping[str, Any], status: Mapping[str, bool]
    ) -> None:
        self.text = text
        self.contexts = contexts
        self.status = status
        self.tokens = self._tokenize(text)
        self.position = 0
        self.skipping = 0

    def _tokenize(self, text: str) -> list[tuple[str, str]]:
        tokens = []
        index = 0
        while index < len(text):
            if text[index:].strip() == "":
                break
            match = _TOKEN.match(text, index)
            if not match or match.end() == index:
                raise ExpressionError(f"can't parse {text!r} at {text[index:]!r}")
            kind = match.lastgroup
            assert kind is not None
            tokens.append((kind, match.group(kind)))
            index = match.end()
        return tokens

    def peek(self) -> tuple[str, str] | None:
        return self.tokens[self.position] if self.position < len(self.tokens) else None

    def take(self, value: str | None = None) -> tuple[str, str]:
        token = self.peek()
        if token is None or (value is not None and token[1] != value):
            raise ExpressionError(f"expected {value or 'a token'} in {self.text!r}")
        self.position += 1
        return token

    def accept(self, value: str) -> bool:
        token = self.peek()
        if token is not None and token[0] == "operator" and token[1] == value:
            self.position += 1
            return True
        return False

    def expect_end(self) -> None:
        if self.peek() is not None:
            raise ExpressionError(f"unexpected {self.peek()[1]!r} in {self.text!r}")

    def expression(self) -> Any:
        left = self.conjunction()
        while self.accept("||"):
            right = (
                self.skipped(self.conjunction) if truthy(left) else self.conjunction()
            )
            left = left if truthy(left) else right
        return left

    def conjunction(self) -> Any:
        left = self.equality()
        while self.accept("&&"):
            right = self.equality() if truthy(left) else self.skipped(self.equality)
            left = right if truthy(left) else left
        return left

    def skipped(self, parse: Callable[[], Any]) -> None:
        """Parses an operand that `&&` or `||` doesn't evaluate, as GitHub
        doesn't, so that its errors, such as fromJSON() of a missing output,
        don't count."""
        self.skipping += 1
        try:
            parse()
        finally:
            self.skipping -= 1

    def equality(self) -> Any:
        left = self.comparison()
        while True:
            if self.accept("=="):
                left = equals(left, self.comparison())
            elif self.accept("!="):
                left = not equals(left, self.comparison())
            else:
                return left

    def comparison(self) -> Any:
        left = self.unary()
        operators: dict[str, Callable[[Any, Any], bool]] = {
            "<": lambda a, b: a < b,
            "<=": lambda a, b: a <= b,
            ">": lambda a, b: a > b,
            ">=": lambda a, b: a >= b,
        }
        while True:
            token = self.peek()
            if token and token[0] == "operator" and token[1] in operators:
                self.position += 1
                left = _compare(left, self.unary(), operators[token[1]])
            else:
                return left

    def unary(self) -> Any:
        if self.accept("!"):
            return not truthy(self.unary())
        return self.postfix(self.primary())

    def primary(self) -> Any:
        kind, value = self.take()
        if kind == "number":
            return (
                float(int(value, 16))
                if value.lower().startswith("0x")
                else float(value)
            )
        if kind == "string":
            return value[1:-1].replace("''", "'")
        if kind == "operator" and value == "(":
            inner = self.expression()
            self.take(")")
            return inner
        if kind != "name":
            raise ExpressionError(f"unexpected {value!r} in {self.text!r}")
        if value in ("true", "false"):
            return value == "true"
        if value == "null":
            return None
        if self.accept("("):
            return self.call(value)
        if value not in self.contexts:
            if self.skipping:
                return None
            raise ExpressionError(f"unknown context {value!r} in {self.text!r}")
        return self.contexts[value]

    def call(self, name: str) -> Any:
        arguments = []
        if not self.accept(")"):
            arguments.append(self.expression())
            while self.accept(","):
                arguments.append(self.expression())
            self.take(")")
        key = name.lower()
        if key in STATUS_FUNCTIONS:
            if arguments:
                raise ExpressionError(f"{name}() takes no arguments")
            return True if key == "always" else bool(self.status[key])
        if key not in _FUNCTIONS:
            raise ExpressionError(f"unsupported function {name}() in {self.text!r}")
        if self.skipping:
            try:
                return _FUNCTIONS[key](*arguments)
            except (ExpressionError, TypeError, ValueError):
                return None
        return _FUNCTIONS[key](*arguments)

    def postfix(self, value: Any) -> Any:
        while True:
            if self.accept("."):
                kind, name = self.take()
                if kind == "operator" and name == "*":
                    value = _filter(value)
                elif kind == "name":
                    value = _property(value, name)
                else:
                    raise ExpressionError(
                        f"unexpected {name!r} after . in {self.text!r}"
                    )
            elif self.accept("["):
                if self.accept("*"):
                    index: Any = "*"
                    value = _filter(value)
                else:
                    index = self.expression()
                    value = _index(value, index)
                self.take("]")
            else:
                return value


def _filter(value: Any) -> Filtered:
    if isinstance(value, Filtered):
        return Filtered(item for element in value for item in _filter(element))
    if isinstance(value, dict):
        return Filtered(value.values())
    if isinstance(value, list):
        return Filtered(value)
    return Filtered()


def _property(value: Any, name: str) -> Any:
    if isinstance(value, Filtered):
        return Filtered(
            item
            for item in (
                _property(element, name)
                for element in value
                if isinstance(element, dict)
            )
            if item is not None
        )
    if isinstance(value, dict):
        for key, item in value.items():
            if str(key).casefold() == name.casefold():
                return item
    return None


def _index(value: Any, index: Any) -> Any:
    if isinstance(value, list) and _is_number(index):
        position = int(index)
        return value[position] if 0 <= position < len(value) else None
    return _property(value, to_string(index))
