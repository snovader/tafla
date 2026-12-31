import Schemas

// The table of id 1, name "a" and values [2] from LayoutsTests.swift.
// The app reads it without linking its serializer or TableBuilder.
let bytes: [UInt8] = [255, 4, 8, 11, 1, 0, 0, 0, 1, 97, 0, 1, 2, 0]

print(try Uint8OffsetsVersioned(bytes.span.bytes).name)
