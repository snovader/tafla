from typing import Literal

# A table's offset type: the unsigned integer type of its header slots, field
# offsets, counts, lengths and item ends, named as SPEC.md and schemas name it
type OffsetType = Literal["uint8", "uint16", "uint32"]

# The offset size: the width in bytes of an offset type, 1, 2 or 4
type OffsetSize = Literal[1, 2, 4]

type ElementSize = Literal[1, 2, 4, 8]

# The array module's type codes of the elements that tables store, and the
# struct and memoryview format of float16s, "e", which the array module has
# only from Python 3.15
type IntTypeCode = Literal["b", "B", "h", "H", "i", "I", "q", "Q"]
type FloatTypeCode = Literal["e", "f", "d"]
type TypeCode = IntTypeCode | FloatTypeCode
