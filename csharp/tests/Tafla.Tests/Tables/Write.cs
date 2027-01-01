using System.Buffers;
using System.Runtime.CompilerServices;

namespace Tafla.Tests.Tables;

/// <summary>
/// Writes tables from their descriptions with <see cref="TableSizer"/> and <see cref="TableWriter"/>,
/// which write nested tables in place, so those must have no header, as <see cref="NestedHeaderless"/>
/// makes them. Each is written with its own offset type, which the writer starts it with when it
/// isn't its parent's.
/// </summary>
public static class Write
{
    /// <summary>Returns a sizer of the table's layout, version and number of fields, with every field added.</summary>
    public static TableSizer Sized(this Table table)
    {
        var sizer = new TableSizer(table.Fields.Count, table.Layout.ToTableLayout(table.Version));

        foreach (var field in table.Fields)
        {
            Add(ref sizer, field, table.Layout.OffsetType);
        }

        return sizer;
    }

    /// <summary>Sizes and writes the table into new bytes.</summary>
    public static byte[] Written(this Table table)
    {
        var writer = table.Sized().CreateWriter();
        SetFields(ref writer, table, index => index);

        return writer.Bytes;
    }

    /// <summary>
    /// Sizes and writes the table into new bytes as the code that tafla-gen generates writes a message:
    /// its own strings are encoded once, into the thread's <see cref="StringScratch"/>, which gives
    /// the sizer their lengths, and copied into the table, those of adjacent fields at once. Strings
    /// that may take more room than a scratch has are counted and encoded, as <see cref="Written"/>
    /// writes them.
    /// </summary>
    public static byte[] WrittenWithEncodedStrings(this Table table)
    {
        var offsetType = table.Layout.OffsetType;
        var room = table.Fields.OfType<StringField>().Sum(value => StringScratch.Room(value.Value, offsetType));
        if (room > StringScratch.MaxRoom)
        {
            return table.Written();
        }

        // Where each field's strings end in the scratch: for a string, where it does
        var strings = StringScratch.Rent(room);
        var ends = new int[table.Fields.Count];
        var end = 0;
        for (var index = 0; index < ends.Length; index++)
        {
            if (table.Fields[index] is StringField value)
            {
                end = strings.Encode(end, value.Value, offsetType);
            }

            ends[index] = end;
        }

        var sizer = new TableSizer(table.Fields.Count, table.Layout.ToTableLayout(table.Version));
        foreach (var (first, count) in StringRuns(table))
        {
            if (count == 0)
            {
                Add(ref sizer, table.Fields[first], offsetType);
                continue;
            }

            sizer.AddEncodedStrings(ends[first + count - 1] - StartOf(ends, first));
        }

        var writer = sizer.CreateWriter();
        foreach (var (first, count) in StringRuns(table))
        {
            if (count == 0)
            {
                Set(ref writer, first, table.Fields[first], offsetType, index => index);
                continue;
            }

            writer.SetEncodedStrings(first, count, strings.Encoded(StartOf(ends, first), ends[first + count - 1]));
        }

        strings.Return();
        return writer.Bytes;
    }

    /// <summary>
    /// Writes the table forward into the memory that <paramref name="bufferWriter"/> gives, without a
    /// sizer, as the code that tafla-gen generates writes a message for its <c>SerializeTo()</c>, and
    /// returns its length. The table is taken with <paramref name="room"/>, 64 KiB unless it's given,
    /// so it mustn't take more.
    /// </summary>
    public static int WrittenInBufferWriter(this Table table, IBufferWriter<byte> bufferWriter, int room = 64 * 1024)
    {
        var layout = table.Layout.ToTableLayout(table.Version);
        var target = BufferWriterTable.Get(bufferWriter, room);
        var writer = target.CreateWriter(table.Fields.Count, layout);
        SetFields(ref writer, table, index => index);

        return target.Finish(in writer, table.Fields.Count, layout);
    }

    /// <summary>
    /// The table's fields in order: each run of adjacent strings, from its first field's index, with
    /// their number, and every other field with its index and 0.
    /// </summary>
    private static IEnumerable<(int First, int Count)> StringRuns(Table table)
    {
        var index = 0;
        while (index < table.Fields.Count)
        {
            var first = index;
            while (index < table.Fields.Count && table.Fields[index] is StringField)
            {
                index++;
            }

            if (index > first)
            {
                yield return (first, index - first);
                continue;
            }

            yield return (index++, 0);
        }
    }

    /// <summary>Where the strings of field <paramref name="index"/> start in the scratch: where those before it end</summary>
    private static int StartOf(int[] ends, int index) => index == 0 ? 0 : ends[index - 1];

    /// <summary>
    /// Writes the table's fields, each with its index and each item end with its item passed through
    /// <paramref name="indices"/>, which can change them.
    /// </summary>
    public static void SetFields(ref TableWriter writer, Table table, Func<int, int> indices)
    {
        for (var index = 0; index < table.Fields.Count; index++)
        {
            Set(ref writer, indices(index), table.Fields[index], table.Layout.OffsetType, indices);
        }
    }

    /// <summary>
    /// Returns the description with every table nested in it made one that a writer writes in place:
    /// from its builder, without a header, and with the root's offset type.
    /// </summary>
    public static Table NestedInPlace(this Table table) =>
        table with { Fields = new Seq<Field>(table.Fields.Select(field => InPlace(field, table.Layout.OffsetType))) };

    /// <summary>
    /// Returns the description with every table nested in it made one that a writer writes: without
    /// a header. Each keeps its offset type, its parent's or another, and whether it's nested from
    /// its builder or its bytes, which only decides how a field's table is aligned.
    /// </summary>
    public static Table NestedHeaderless(this Table table) =>
        table with { Fields = new Seq<Field>(table.Fields.Select(Headerless)) };

    /// <summary>
    /// Returns the alignment that SPEC.md gives a nested table: its own, or by default 4 for bytes,
    /// and for a builder the largest alignment of its arrays, arrays of structs and own nested tables,
    /// or 1 if it has none of them.
    /// </summary>
    public static int Alignment(TableField table)
    {
        if (table.Alignment is { } alignment)
        {
            return alignment;
        }

        if (table.Nested.From == Source.Bytes)
        {
            return TableBuilder.DefaultTableAlignment;
        }

        return table.Nested.Table.Fields.Select(FieldAlignment).DefaultIfEmpty(1).Max();
    }

    private static int FieldAlignment(Field field) =>
        field switch
        {
            TableField table => Alignment(table),
            VectorField vector => vector.ItemAlignment,
            ArrayField array => array.Type.Size(),
            StructArray array => Scalars.StructAlignment(array.Types),
            _ => 1,
        };

    private static Field InPlace(Field field, OffsetType offsetType) =>
        field switch
        {
            TableField table => new TableField(InPlace(table.Nested, offsetType), table.Alignment),
            VectorField vector => vector with { Items = new Seq<Nested>(vector.Items.Select(item => InPlace(item, offsetType))) },
            _ => field,
        };

    private static Field Headerless(Field field) =>
        field switch
        {
            TableField table => table with { Nested = Headerless(table.Nested) },
            VectorField vector => vector with { Items = new Seq<Nested>(vector.Items.Select(Headerless)) },
            _ => field,
        };

    private static Nested Headerless(Nested nested) =>
        nested with
        {
            Table = nested.Table.NestedHeaderless() with { Layout = Layout.Headerless(nested.Table.Layout.OffsetType), Version = 0 },
        };

    private static Nested InPlace(Nested nested, OffsetType offsetType)
    {
        var fields = nested.Table.Fields.Select(field => InPlace(field, offsetType));
        var table = new Table(Layout.Headerless(offsetType), 0, new Seq<Field>(fields)) { Missing = nested.Table.Missing };

        return new Nested(Source.Builder, table);
    }

    /// <summary>
    /// Adds the field of a table of <paramref name="offsetType"/> to the sizer with the method of its
    /// type, and then a nested table's fields.
    /// </summary>
    private static void Add(ref TableSizer sizer, Field field, OffsetType offsetType)
    {
        switch (field)
        {
            case Scalar scalar:
                AddScalar(ref sizer, scalar.Type);
                break;

            case Bool:
                sizer.AddUInt8();
                break;

            case ArrayField array:
                AddArray(ref sizer, array.Type, array.Bits.Count);
                break;

            case BoolArray array:
                sizer.AddBoolArray(array.Values.Count);
                break;

            case StringField value:
                sizer.AddString(value.Value);
                break;

            case StringVectorField value:
                sizer.AddStringVector([.. value.Values]);
                break;

            // An absent field takes no bytes but its offset
            case Absent:
                break;

            case StructField value:
                sizer.AddStruct(Scalars.StructSize(value.Scalars.Select(scalar => scalar.Type)));
                break;

            case StructArray array:
                sizer.AddStructArray(array.Items.Count, Scalars.StructSize(array.Types), Scalars.StructAlignment(array.Types));
                break;

            case TableField table:
                sizer.AddTable(Alignment(table));
                AddNested(ref sizer, table.Nested.Table, offsetType);
                break;

            case VectorField vector:
                sizer.AddVector(vector.Items.Count);
                foreach (var item in vector.Items)
                {
                    // An aligned vector's padding, before each item: the sizer has no other call for it
                    if (vector.Alignment is { } itemAlignment)
                    {
                        sizer.AddTable(itemAlignment);
                    }

                    AddNested(ref sizer, item.Table, offsetType);
                }

                break;

            default:
                throw new ArgumentException($"Unknown field {field}", nameof(field));
        }
    }

    /// <summary>
    /// Adds a nested table's fields. A table of another offset type than <paramref name="parent"/>,
    /// its parent's, has a sizer of its own, which checks its length against its own offset type, and
    /// the parent's sizer adds that length.
    /// </summary>
    private static void AddNested(ref TableSizer sizer, Table table, OffsetType parent)
    {
        var offsetType = table.Layout.OffsetType;
        if (offsetType != parent)
        {
            var nested = new TableSizer(table.Fields.Count, new TableLayout { OffsetType = offsetType });
            foreach (var field in table.Fields)
            {
                Add(ref nested, field, offsetType);
            }

            sizer.AddTableBytes(1, nested.GetByteLength());
            return;
        }

        var started = sizer.StartTable(table.Fields.Count);
        foreach (var field in table.Fields)
        {
            Add(ref sizer, field, offsetType);
        }

        sizer.EndTable(started);
    }

    /// <summary>
    /// Writes field <paramref name="index"/> of a table of <paramref name="offsetType"/> with the
    /// setter of its type, and then a nested table's fields.
    /// </summary>
    private static void Set(ref TableWriter writer, int index, Field field, OffsetType offsetType, Func<int, int> indices)
    {
        switch (field)
        {
            case Scalar scalar:
                SetScalar(ref writer, index, scalar);
                break;

            case Bool value:
                writer.SetUInt8(index, value.Value ? (byte)1 : (byte)0);
                break;

            case ArrayField array:
                SetArray(ref writer, index, array);
                break;

            case BoolArray array:
                writer.SetBoolArray(index, [.. array.Values]);
                break;

            case StringField value:
                writer.SetString(index, value.Value);
                break;

            case StringVectorField value:
                writer.SetStringVector(index, [.. value.Values]);
                break;

            case Absent:
                writer.SetAbsent(index);
                break;

            case StructField value:
                writer.SetStruct(index, Scalars.StructBytes(value.Scalars));
                break;

            case StructArray array:
                var bytes = array.Items.SelectMany(item => Scalars.StructBytes(item)).ToArray();
                writer.SetStructArray(index, bytes, Scalars.StructSize(array.Types), Scalars.StructAlignment(array.Types));
                break;

            case TableField table:
                writer.SetTable(index, Alignment(table));
                SetNested(ref writer, table.Nested.Table, offsetType, indices);
                break;

            case VectorField { Alignment: { } itemAlignment } vector:
                var aligned = writer.SetVectorAligned(index, vector.Items.Count, itemAlignment);
                for (var item = 0; item < vector.Items.Count; item++)
                {
                    SetNested(ref writer, vector.Items[item].Table, offsetType, indices);
                    writer.SetItemEndAligned(aligned, indices(item), vector.Items.Count, itemAlignment);
                }

                break;

            case VectorField vector:
                var position = writer.SetVector(index, vector.Items.Count);
                for (var item = 0; item < vector.Items.Count; item++)
                {
                    SetNested(ref writer, vector.Items[item].Table, offsetType, indices);
                    writer.SetItemEnd(position, indices(item));
                }

                break;

            default:
                throw new ArgumentException($"Unknown field {field}", nameof(field));
        }
    }

    /// <summary>
    /// Writes a nested table's fields, started with its offset type when that isn't
    /// <paramref name="parent"/>, its parent's.
    /// </summary>
    private static void SetNested(ref TableWriter writer, Table table, OffsetType parent, Func<int, int> indices)
    {
        var offsetType = table.Layout.OffsetType;
        var started = offsetType == parent ? writer.StartTable(table.Fields.Count) : writer.StartTable(table.Fields.Count, offsetType);
        SetFields(ref writer, table, indices);
        writer.EndTable(started);
    }

    private static void AddScalar(ref TableSizer sizer, ScalarType type)
    {
        switch (type)
        {
            case ScalarType.Int8:
                sizer.AddInt8();
                break;
            case ScalarType.UInt8:
                sizer.AddUInt8();
                break;
            case ScalarType.Int16:
                sizer.AddInt16();
                break;
            case ScalarType.UInt16:
                sizer.AddUInt16();
                break;
            case ScalarType.Int32:
                sizer.AddInt32();
                break;
            case ScalarType.UInt32:
                sizer.AddUInt32();
                break;
            case ScalarType.Int64:
                sizer.AddInt64();
                break;
            case ScalarType.UInt64:
                sizer.AddUInt64();
                break;
            case ScalarType.Float16:
                sizer.AddFloat16();
                break;
            case ScalarType.Float32:
                sizer.AddFloat32();
                break;
            default:
                sizer.AddFloat64();
                break;
        }
    }

    private static void AddArray(ref TableSizer sizer, ScalarType type, int count)
    {
        switch (type)
        {
            case ScalarType.Int8:
                sizer.AddInt8Array(count);
                break;
            case ScalarType.UInt8:
                sizer.AddUInt8Array(count);
                break;
            case ScalarType.Int16:
                sizer.AddInt16Array(count);
                break;
            case ScalarType.UInt16:
                sizer.AddUInt16Array(count);
                break;
            case ScalarType.Int32:
                sizer.AddInt32Array(count);
                break;
            case ScalarType.UInt32:
                sizer.AddUInt32Array(count);
                break;
            case ScalarType.Int64:
                sizer.AddInt64Array(count);
                break;
            case ScalarType.UInt64:
                sizer.AddUInt64Array(count);
                break;
            case ScalarType.Float16:
                sizer.AddFloat16Array(count);
                break;
            case ScalarType.Float32:
                sizer.AddFloat32Array(count);
                break;
            default:
                sizer.AddFloat64Array(count);
                break;
        }
    }

    private static void SetScalar(ref TableWriter writer, int index, Scalar scalar)
    {
        var bits = scalar.Bits;
        switch (scalar.Type)
        {
            case ScalarType.Int8:
                writer.SetInt8(index, (sbyte)bits);
                break;
            case ScalarType.UInt8:
                writer.SetUInt8(index, (byte)bits);
                break;
            case ScalarType.Int16:
                writer.SetInt16(index, (short)bits);
                break;
            case ScalarType.UInt16:
                writer.SetUInt16(index, (ushort)bits);
                break;
            case ScalarType.Int32:
                writer.SetInt32(index, (int)bits);
                break;
            case ScalarType.UInt32:
                writer.SetUInt32(index, (uint)bits);
                break;
            case ScalarType.Int64:
                writer.SetInt64(index, (long)bits);
                break;
            case ScalarType.UInt64:
                writer.SetUInt64(index, bits);
                break;
            case ScalarType.Float16:
                writer.SetFloat16(index, BitConverter.UInt16BitsToHalf((ushort)bits));
                break;
            case ScalarType.Float32:
                // From its bits in memory, as Scalars makes floats
                var single = (uint)bits;
                writer.SetFloat32(index, Unsafe.As<uint, float>(ref single));
                break;
            default:
                writer.SetFloat64(index, Unsafe.As<ulong, double>(ref bits));
                break;
        }
    }

    private static void SetArray(ref TableWriter writer, int index, ArrayField array)
    {
        var bits = array.Bits;
        switch (array.Type)
        {
            case ScalarType.Int8:
                writer.SetInt8Array(index, Values(bits, value => (sbyte)value));
                break;
            case ScalarType.UInt8:
                writer.SetUInt8Array(index, Values(bits, value => (byte)value));
                break;
            case ScalarType.Int16:
                writer.SetInt16Array(index, Values(bits, value => (short)value));
                break;
            case ScalarType.UInt16:
                writer.SetUInt16Array(index, Values(bits, value => (ushort)value));
                break;
            case ScalarType.Int32:
                writer.SetInt32Array(index, Values(bits, value => (int)value));
                break;
            case ScalarType.UInt32:
                writer.SetUInt32Array(index, Values(bits, value => (uint)value));
                break;
            case ScalarType.Int64:
                writer.SetInt64Array(index, Values(bits, value => (long)value));
                break;
            case ScalarType.UInt64:
                writer.SetUInt64Array(index, Values(bits, value => value));
                break;
            case ScalarType.Float16:
                writer.SetFloat16Array(index, Scalars.Float16s(bits));
                break;
            case ScalarType.Float32:
                writer.SetFloat32Array(index, Scalars.Float32s(bits));
                break;
            default:
                writer.SetFloat64Array(index, Scalars.Float64s(bits));
                break;
        }
    }

    private static T[] Values<T>(Seq<ulong> bits, Func<ulong, T> value) => [.. bits.Select(value)];
}
