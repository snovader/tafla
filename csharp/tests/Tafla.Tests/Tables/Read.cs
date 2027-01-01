using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Tafla.Tests.Tables;

/// <summary>
/// The error of bytes that read without a decode error, but otherwise than their description: a
/// sized table whose header holds another length, a vector of another number of items, or a field
/// described as absent whose offset isn't 0. Bytes other than a description's cause it.
/// </summary>
public sealed class MismatchException(string message) : Exception(message);

/// <summary>
/// The error of a reader that reads the same bytes two ways and disagrees with itself: a vector whose
/// items, read in order, are more or fewer than its count, or whose item <see cref="Vector.Get"/>
/// finds otherwise than reading the items in order does, or a vector of strings whose strings, read
/// each from its ends, in order or all at once, differ, or fail otherwise. No bytes cause it, so it's
/// a bug of the reader.
/// </summary>
public sealed class InconsistentReadException(string message) : Exception(message);

/// <summary>
/// Reads tables with <see cref="TableReader"/> as their descriptions set them out, and returns the
/// descriptions with the values read in place of theirs, so that they equal the descriptions when
/// the bytes hold the described values.
/// </summary>
/// <remarks>
/// A nested table is read in place when it has no header and its parent's offset type: a field from
/// its position in its parent's bytes, and a vector item from the bytes that
/// <see cref="Vector.ItemsInPlace"/> returns, which end where its parent's do. Any other is read as a
/// table of its own: a field from its position to the end of its parent, since its length isn't
/// written, and a vector item from the bytes that <see cref="Vector.Items"/> returns. The scalars of
/// structs are read at their offsets in the bytes that GetStruct and GetStructArray return. A field
/// described as absent is read as its offset, which must be 0, and a table that a reader of a later
/// revision reads counts the fields after its own that it finds missing.
/// </remarks>
public static class Read
{
    private static readonly OffsetType[] OffsetTypes = [OffsetType.UInt8, OffsetType.UInt16, OffsetType.UInt32];

    /// <summary>
    /// Reads a table from its own bytes, as the root or a vector item is read: its header, whose size
    /// must be the table's byte length when it's sized, and then its fields.
    /// </summary>
    /// <remarks>
    /// An item of an aligned vector that another follows ends after the padding that aligns the next
    /// one to <paramref name="alignment"/>, so its bytes are its size and that padding, which is that
    /// of the size, as the item starts at a multiple of the alignment.
    /// </remarks>
    public static Table Table(ReadOnlySpan<byte> bytes, Table table, int alignment = 1)
    {
        var reader = new TableReader(bytes, table.Layout.ToTableLayout());

        if (table.Layout.Sized)
        {
            long size = reader.GetSize();
            long padding = (alignment - size % alignment) % alignment;
            if (size + padding != bytes.Length)
            {
                throw new MismatchException($"The header holds the size {size} of {bytes.Length} bytes");
            }
        }

        var version = table.Layout.Versioned ? reader.GetVersion() : 0;

        var fields = new List<Field>();
        for (var index = 0; index < table.Fields.Count; index++)
        {
            fields.Add(RootField(reader, index, table.Fields[index]));
        }

        var missing = table.Missing is { } known ? CountMissing(reader, null, table, known) : (int?)null;
        return new Table(table.Layout, version, fields) { Missing = missing };
    }

    /// <summary>Reads root field <paramref name="index"/> of a table of a layout as the field, without reading the header.</summary>
    public static Field RootField(ReadOnlySpan<byte> bytes, Layout layout, int index, Field field) =>
        RootField(new TableReader(bytes, layout.ToTableLayout()), index, field);

    private static Field RootField(TableReader reader, int index, Field field)
    {
        var position = reader.RootOffset(index);
        return field is Absent ? ReadAbsent(position) : Field(reader, position, field);
    }

    /// <summary>
    /// Reads a field at a position of a table as the field describes it. A field described as absent
    /// has no position, and is read from its offset instead.
    /// </summary>
    public static Field Field(TableReader reader, int position, Field field) =>
        field switch
        {
            Scalar scalar => Scalars.ReadAs(reader, scalar, position),
            Bool => new Bool(reader.GetUInt8(position) != 0),
            ArrayField array => Scalars.ReadArray(reader, array.Type, position),
            BoolArray => new BoolArray(reader.GetBoolArray(position)),
            StringField => new StringField(reader.GetString(position)),
            StringVectorField => new StringVectorField(StringVector(reader.GetStringVector(position))),
            StructField value => new StructField(Struct(reader, position, value)),
            StructArray array => StructArray(reader, position, array),
            TableField table => new TableField(new Nested(table.Nested.From, NestedTable(reader, position, table.Nested.Table)), table.Alignment),
            VectorField vector => Vector(reader, position, vector),
            Absent => throw new ArgumentException("An absent field is read from its offset", nameof(field)),
            _ => throw new ArgumentException($"Unknown field {field}", nameof(field)),
        };

    private static Seq<Scalar> Struct(TableReader reader, int position, StructField value)
    {
        var types = value.Scalars.Select(scalar => scalar.Type).ToArray();
        return Scalars.ReadStruct(reader.GetStruct(position, Scalars.StructSize(types)), types);
    }

    private static StructArray StructArray(TableReader reader, int position, StructArray array)
    {
        int size = Scalars.StructSize(array.Types);
        var bytes = reader.GetStructArray(position, size);

        var items = new List<Seq<Scalar>>();
        for (var start = 0; start < bytes.Length; start += size)
        {
            items.Add(Scalars.ReadStruct(bytes.Slice(start, size), array.Types));
        }

        return new StructArray(array.Types, items);
    }

    /// <summary>Reads a table nested with SetTable</summary>
    private static Table NestedTable(TableReader reader, int position, Table table)
    {
        if (ReadsInPlace(reader, table))
        {
            return InPlace(reader, position, table);
        }

        // A position past the end leaves no bytes, which the first read fails for
        var bytes = reader.Bytes;
        return Table(bytes[Math.Clamp(position, 0, bytes.Length)..], table);
    }

    /// <summary>
    /// Where a vector's item lies in its reader's bytes, its start and length, or the error of reading
    /// it, since a list can't hold the item's span
    /// </summary>
    private readonly record struct Item(int Start, int Length, DecodeException? Error)
    {
        /// <summary>Where <paramref name="item"/>, a span of <paramref name="bytes"/>, lies in them</summary>
        public static Item Of(ReadOnlySpan<byte> bytes, ReadOnlySpan<byte> item)
        {
            var start = Unsafe.ByteOffset(ref MemoryMarshal.GetReference(bytes), ref MemoryMarshal.GetReference(item));
            return new Item((int)start, item.Length, null);
        }

        public static Item Failed(DecodeException error) => new(0, 0, error);

        /// <summary>The item's bytes, within <paramref name="bytes"/></summary>
        public ReadOnlySpan<byte> In(ReadOnlySpan<byte> bytes) => bytes.Slice(Start, Length);
    }

    /// <summary>Reads a vector's items, after checking that finding each from its ends alone finds what reading them in order finds</summary>
    private static VectorField Vector(TableReader reader, int position, VectorField items)
    {
        var bytes = reader.Bytes;
        var vector = reader.GetVector(position);
        var inOrder = Items(bytes, vector.Items());
        var inPlace = Items(bytes, vector.ItemsInPlace());

        if (inOrder.Count != vector.Count || inPlace.Count != vector.Count)
        {
            throw new InconsistentReadException($"A vector of {vector.Count} items reads {inOrder.Count} and {inPlace.Count} in order");
        }

        for (var index = 0; index < vector.Count; index++)
        {
            var item = Find(bytes, vector, index, inPlace: false);
            var itemInPlace = Find(bytes, vector, index, inPlace: true);
            if (!SameItem(item, inOrder[index]) || !SameItem(itemInPlace, inPlace[index]))
            {
                throw new InconsistentReadException($"Get finds item {index} otherwise than reading in order does");
            }
        }

        CheckTables(bytes, vector, reader.OffsetType, inOrder, inPlace);

        foreach (var error in inOrder.Concat(inPlace).Select(item => item.Error))
        {
            if (error is not null)
            {
                throw error;
            }
        }

        if (vector.Count != items.Items.Count)
        {
            throw new MismatchException($"A vector of {vector.Count} items, rather than {items.Items.Count}");
        }

        var read = new List<Nested>();
        for (var index = 0; index < items.Items.Count; index++)
        {
            var nested = items.Items[index];
            var table = ReadsInPlace(reader, nested.Table)
                // At its start, in a reader of its offset type, which is its parent's
                ? InPlace(new TableReader(inPlace[index].In(bytes), nested.Table.Layout.ToTableLayout()), 0, nested.Table)
                : Table(inOrder[index].In(bytes), nested.Table, index + 1 < items.Items.Count ? items.ItemAlignment : 1);

            read.Add(new Nested(nested.From, table));
        }

        return new VectorField(read, items.Alignment);
    }

    /// <summary>
    /// Checks that the vector's headerless tables of each offset type, found from their ends and read
    /// in order, are the items in place for the offset type of the vector's table, and for any other
    /// the items that end where their ends say
    /// </summary>
    private static void CheckTables(ReadOnlySpan<byte> bytes, Vector vector, OffsetType parent, List<Item> inOrder, List<Item> inPlace)
    {
        foreach (var offsetType in OffsetTypes)
        {
            var expected = offsetType == parent ? inPlace : inOrder;
            var tables = Items(bytes, vector.Tables(offsetType));
            if (tables.Count != expected.Count)
            {
                throw new InconsistentReadException($"A vector of {expected.Count} items reads {tables.Count} tables of {offsetType} in order");
            }

            for (var index = 0; index < expected.Count; index++)
            {
                if (!SameItem(tables[index], expected[index]) || !SameItem(FindTable(bytes, vector, index, offsetType), expected[index]))
                {
                    throw new InconsistentReadException($"Table {index} of {offsetType} isn't the item {(offsetType == parent ? "in place" : "within its end")}");
                }
            }
        }
    }

    /// <summary>Finds the headerless table of an offset type at <paramref name="index"/> from its ends</summary>
    private static Item FindTable(ReadOnlySpan<byte> bytes, Vector vector, int index, OffsetType offsetType)
    {
        try
        {
            return Item.Of(bytes, vector.GetTable(index, offsetType));
        }
        catch (DecodeException error)
        {
            return Item.Failed(error);
        }
    }

    /// <summary>Reads the items in order, each item's bytes or error, as an enumerator of them moves on past an item that fails</summary>
    private static List<Item> Items(ReadOnlySpan<byte> bytes, VectorItems items)
    {
        var all = new List<Item>();
        var enumerator = items.GetEnumerator();
        while (true)
        {
            try
            {
                if (!enumerator.MoveNext())
                {
                    return all;
                }

                all.Add(Item.Of(bytes, enumerator.Current));
            }
            catch (DecodeException error)
            {
                all.Add(Item.Failed(error));
            }
        }
    }

    /// <summary>Finds item <paramref name="index"/> from its ends, as a table of its own or in place</summary>
    private static Item Find(ReadOnlySpan<byte> bytes, Vector vector, int index, bool inPlace)
    {
        try
        {
            return Item.Of(bytes, inPlace ? vector.GetInPlace(index) : vector.Get(index));
        }
        catch (DecodeException error)
        {
            return Item.Failed(error);
        }
    }

    /// <summary>Whether two items are the same bytes, from the same position, or the same error</summary>
    private static bool SameItem(Item a, Item b)
    {
        if (a.Error is not null || b.Error is not null)
        {
            return a.Error is { } x && b.Error is { } y && SameError(x, y);
        }

        return a.Length == b.Length && (a.Length == 0 || a.Start == b.Start);
    }

    /// <summary>A string of a vector of strings, or the error of reading it, since a lambda can't capture the vector</summary>
    private readonly record struct Text(string? Value, DecodeException? Error);

    /// <summary>
    /// Reads every string of a vector of strings, after checking that each string found from its ends
    /// alone, each read in order, and all of them read at once, are the same strings, or that they
    /// fail alike: reading every string fails with the error of the first string that fails
    /// </summary>
    private static Seq<string> StringVector(StringVector vector)
    {
        var found = new List<Text>();
        for (var index = 0; index < vector.Count; index++)
        {
            found.Add(FindString(vector, index));
        }

        var inOrder = Strings(vector.GetEnumerator());
        if (inOrder.Count != vector.Count)
        {
            throw new InconsistentReadException($"A vector of {vector.Count} strings reads {inOrder.Count} in order");
        }

        for (var index = 0; index < vector.Count; index++)
        {
            if (!SameText(found[index], inOrder[index]))
            {
                throw new InconsistentReadException($"The indexer reads string {index} otherwise than reading in order does");
            }
        }

        var all = AllStrings(vector);
        var error = found.Select(text => text.Error).FirstOrDefault(error => error is not null);
        var same = error is null
            ? all.Values is { } values && values.SequenceEqual(found.Select(text => text.Value))
            : all.Error is { } allError && SameError(allError, error);
        if (!same)
        {
            throw new InconsistentReadException("Reading every string reads otherwise than reading each does");
        }

        if (error is not null)
        {
            throw error;
        }

        return new Seq<string>(found.Select(text => text.Value!));
    }

    private static Text FindString(StringVector vector, int index)
    {
        try
        {
            return new Text(vector[index], null);
        }
        catch (DecodeException error)
        {
            return new Text(null, error);
        }
    }

    /// <summary>Reads the strings in order, each string or its error, as the enumerator moves on past a string that fails</summary>
    private static List<Text> Strings(StringVector.Enumerator enumerator)
    {
        var all = new List<Text>();
        while (true)
        {
            try
            {
                if (!enumerator.MoveNext())
                {
                    return all;
                }

                all.Add(new Text(enumerator.Current, null));
            }
            catch (DecodeException error)
            {
                all.Add(new Text(null, error));
            }
        }
    }

    private static (string[]? Values, DecodeException? Error) AllStrings(StringVector vector)
    {
        try
        {
            return (vector.ToArray(), null);
        }
        catch (DecodeException error)
        {
            return (null, error);
        }
    }

    private static bool SameText(Text a, Text b) =>
        a.Error is not null || b.Error is not null
            ? a.Error is { } x && b.Error is { } y && SameError(x, y)
            : a.Value == b.Value;

    private static bool SameError(DecodeException x, DecodeException y) =>
        (x.Kind, x.Position, x.ByteLength, x.Available, x.End) == (y.Kind, y.Position, y.ByteLength, y.Available, y.End);

    /// <summary>Whether a nested table is read in place: it has no header, and its parent's offset type</summary>
    private static bool ReadsInPlace(TableReader reader, Table table) =>
        table.Layout is { Sized: false, Versioned: false } && table.Layout.OffsetType == reader.OffsetType;

    /// <summary>Reads the fields of a table nested at a position, from offsets counted from its start, within its parent's bytes</summary>
    private static Table InPlace(TableReader reader, int position, Table table)
    {
        var fields = new List<Field>();
        for (var index = 0; index < table.Fields.Count; index++)
        {
            var field = table.Fields[index];
            var offset = reader.FieldOffset(position, index);

            // A nested table's offsets count from its own start
            fields.Add(field is Absent ? ReadAbsent(offset - position) : Field(reader, offset, field));
        }

        var missing = table.Missing is { } known ? CountMissing(reader, position, table, known) : (int?)null;
        return new Table(table.Layout, 0, fields) { Missing = missing };
    }

    /// <summary>Reads a field described as absent, whose offset must be 0</summary>
    private static Absent ReadAbsent(int offset) =>
        offset == 0 ? new Absent() : throw new MismatchException($"A field described as absent has the offset {offset}");

    /// <summary>
    /// Counts the fields after the table's own that it doesn't hold, of the <paramref name="known"/>
    /// fields that a reader of a later revision knows there: a field whose offset would end after the
    /// table's first value starts, which its first offset gives, or whose offset is 0, as the padding
    /// before an aligned first value reads. A table that holds one of them counts fewer. The table is
    /// the root, or one nested in place at <paramref name="nested"/>.
    /// </summary>
    private static int CountMissing(TableReader reader, int? nested, Table table, int known)
    {
        // The root's offsets follow its header, and a nested table's count from its own start, where it
        // has no header
        long headerSize = nested is null ? table.Layout.ToTableLayout().HeaderSize : 0;
        long offsetSize = reader.OffsetType.Size;
        var firstValue = OffsetOf(reader, nested, 0);

        var count = 0;
        for (var index = table.Fields.Count; index < table.Fields.Count + known; index++)
        {
            var holdsOffset = headerSize + (index + 1) * offsetSize <= firstValue;
            if (!holdsOffset || OffsetOf(reader, nested, index) == 0)
            {
                count++;
            }
        }

        return count;
    }

    /// <summary>The offset of field <paramref name="index"/>, of the root or of a table nested in place at <paramref name="nested"/></summary>
    private static int OffsetOf(TableReader reader, int? nested, int index) =>
        nested is { } position ? reader.FieldOffset(position, index) - position : reader.RootOffset(index);
}
