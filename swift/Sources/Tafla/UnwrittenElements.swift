/// The elements of an array that `Array(_:)` allocates and leaves unwritten,
/// for the code that made the array to write in place.
///
/// `Array(unsafeUninitializedCapacity:initializingWith:)` allocates in a
/// function of the standard library that isn't inlinable and works for any
/// element type, so at every call it asks the runtime whether the element
/// is a class and looks up the metadata of its storage's class.
/// `Array(_:)` of a collection allocates in inlinable code, specialized for
/// the element, which knows that class, and then asks the collection to
/// initialize the elements, which this doesn't. An array of 1,328 bytes,
/// made and freed, took 40 ns rather than 69 in Swift 6.4 on arm64 macOS,
/// and 28 rather than 42 on arm64 Linux.
///
/// The elements' bytes are those that the allocator left until they're
/// written. An element of a `BitwiseCopyable` type, which this requires,
/// can be overwritten without deinitializing it.
@frozen
@usableFromInline
struct UnwrittenElements<Element: BitwiseCopyable>: Collection {
    @usableFromInline
    let count: Int

    @inlinable
    init(count: Int) {
        self.count = count
    }

    @inlinable
    var startIndex: Int { 0 }

    @inlinable
    var endIndex: Int { count }

    @inlinable
    func index(after index: Int) -> Int {
        index + 1
    }

    /// No element can be read from the collection: `Array(_:)` takes them
    /// with `_copyContents(initializing:)`
    @inlinable
    subscript(position: Int) -> Element {
        preconditionFailure("The elements are written in the array, not read from this")
    }

    /// Leaves the array's storage as allocated, and reports every element
    /// initialized
    @inlinable
    func _copyContents(
        initializing buffer: UnsafeMutableBufferPointer<Element>
    ) -> (IndexingIterator<Self>, Int) {
        (IndexingIterator(_elements: self, _position: count), count)
    }
}

extension Array where Element: BitwiseCopyable {
    /// An array of `count` elements whose bytes are those that the allocator
    /// left, for the caller to write every element of before it reads any or
    /// returns the array, as ``UnwrittenElements`` describes.
    @inlinable
    init(unwrittenCount count: Int) {
        self.init(UnwrittenElements(count: count))
    }
}
