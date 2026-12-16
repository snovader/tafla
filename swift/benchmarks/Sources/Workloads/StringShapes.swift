/// The strings that the strings suite writes and reads: for each shape, 16
/// distinct strings of the same length and mix of UTF-8 widths, from ASCII
/// to characters of 4 bytes, and 16 empty strings, which time what a call
/// takes without any. They're the TypeScript suite's shapes, of
/// `strings/shapes.ts`, with its generator, seeds, alphabets and lengths in
/// characters, so that they hold the same strings.
public struct StringShape: Sendable {
    /// The length and mix of each string, such as `16 chars of ASCII`
    public let name: String
    public let strings: [String]
}

/// The strings of each table
public let stringCount = 16

/// Every shape, in the TypeScript suite's order
public let stringShapes: [StringShape] = [
    StringShape(name: "empty", strings: Array(repeating: "", count: stringCount)),
    shape("8 chars of ASCII", length: 8, seed: 1),
    shape("8 chars, one of 2 bytes", length: 8, seed: 2, special: { $0 == 3 }, pick: twoBytes),
    shape("8 chars of 3 bytes", length: 8, seed: 3, special: { _ in true }, pick: threeBytes),
    shape("16 chars, two of 2 bytes", length: 16, seed: 4, special: { $0 == 2 || $0 == 11 }, pick: twoBytes),
    shape("15 chars, one of 4 bytes", length: 15, seed: 5, special: { $0 == 7 }, pick: fourBytes),
    shape("16 chars of ASCII", length: 16, seed: 17),
    shape("31 chars, last of 2 bytes", length: 31, seed: 18, special: { $0 == 30 }, pick: twoBytes),
    shape("32 chars of ASCII", length: 32, seed: 19),
    shape("32 chars of 3 bytes", length: 32, seed: 6, special: { _ in true }, pick: threeBytes),
    shape("33 chars of ASCII", length: 33, seed: 11),
    shape("33 chars, last of 2 bytes", length: 33, seed: 12, special: { $0 == 32 }, pick: twoBytes),
    shape("64 chars of ASCII", length: 64, seed: 7),
    shape("256 chars of ASCII", length: 256, seed: 8),
    shape("256 chars of 3 bytes", length: 256, seed: 9, special: { _ in true }, pick: threeBytes),
    shape("1,024 chars of ASCII", length: 1024, seed: 10),
]

/// Draws a character of a shape's mix
typealias Pick = (inout Xorshift) -> Unicode.Scalar

/// 16 distinct strings of `length` characters, of which those at the indexes
/// that `special` selects come from `pick`, and the others from ASCII, as
/// the TypeScript suite's `shape()` makes them
private func shape(
    _ name: String,
    length: Int,
    seed: Int,
    special: (Int) -> Bool = { _ in false },
    pick: Pick = twoBytes
) -> StringShape {
    var random = Xorshift(seed: seed)

    var strings: [String] = []
    strings.reserveCapacity(stringCount)
    for _ in 0..<stringCount {
        var scalars = String.UnicodeScalarView()
        for index in 0..<length {
            scalars.append(special(index) ? pick(&random) : ascii(&random))
        }
        strings.append(String(scalars))
    }

    precondition(Set(strings).count == stringCount, "The strings of \(name) aren't distinct")
    return StringShape(name: name, strings: strings)
}

/// The characters of ASCII that the TypeScript suites pick from
private let asciiCharacters = Array("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".unicodeScalars)

/// The Latin-1 letters that the TypeScript suites pick from, of two bytes in
/// UTF-8
private let twoByteCharacters = Array("àáâãäåæçèéêëìíîïñòóôõöøùúûüý".unicodeScalars)

/// A character of ASCII, as `Math.floor(random() * ASCII.length)` picks it
func ascii(_ random: inout Xorshift) -> Unicode.Scalar {
    asciiCharacters[index(&random, below: asciiCharacters.count)]
}

/// A Latin-1 letter, of 2 bytes in UTF-8
func twoBytes(_ random: inout Xorshift) -> Unicode.Scalar {
    twoByteCharacters[index(&random, below: twoByteCharacters.count)]
}

/// One of the first 0x5000 CJK ideographs, from U+4E00, of 3 bytes in UTF-8
func threeBytes(_ random: inout Xorshift) -> Unicode.Scalar {
    Unicode.Scalar(UInt32(0x4e00 + index(&random, below: 0x5000)))!
}

/// One of the first 0x50 emoji, from U+1F600, of 4 bytes in UTF-8
func fourBytes(_ random: inout Xorshift) -> Unicode.Scalar {
    Unicode.Scalar(UInt32(0x1_f600 + index(&random, below: 0x50)))!
}

/// `Math.floor(random() * count)`, an index below `count`
private func index(_ random: inout Xorshift, below count: Int) -> Int {
    Int((random.next() * Double(count)).rounded(.down))
}
