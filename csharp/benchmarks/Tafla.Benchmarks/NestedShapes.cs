using System;
using System.Runtime.CompilerServices;

namespace Tafla.Benchmarks;

/// <summary>
/// One way of writing one of the builders suite's shapes of nested tables, which
/// <see cref="WriteNested{TWrite}"/> times: from a <see cref="TableBuilder"/> for each table, or in
/// place. Each writes the same bytes as the shape's other ways.
/// </summary>
internal interface INestedWrite
{
    /// <summary>Writes the shape's table into new bytes of its length.</summary>
    byte[] Write();

    /// <summary>Whether <paramref name="bytes"/> read back as the shape's table: its structure and every value.</summary>
    bool Reads(byte[] bytes);
}

/// <summary>
/// The shapes of tables nested in tables of the builders suite, the same in every language, as the
/// redesigns of the builder time them: chains, trees, vectors of many tables, and tables nested in
/// each other around a table whose float64 array pads each of them. Each is written from a builder
/// for each table, nested with <see cref="TableBuilder.SetTable(TableBuilder)"/> or
/// <see cref="TableBuilder.SetVector(ReadOnlySpan{NestedTable})"/>, and in place, with the overloads
/// that take a <see langword="static"/> lambda, and the state that it needs, so that neither
/// allocates more than the tables.
/// </summary>
internal static class NestedShapes
{
    /// <summary>The string of every table of a chain: 100 ASCII characters</summary>
    public static readonly string ChainString = new('c', 100);

    /// <summary>The string of every leaf of a tree: 20 ASCII characters</summary>
    public static readonly string LeafString = new('d', 20);

    /// <summary>The string of every item of the vector of tables of a string: 300 ASCII characters</summary>
    public static readonly string ItemString = new('e', 300);

    /// <summary>The float64 array of the padded nesting's innermost table, whose alignment pads every table around it</summary>
    public static readonly double[] PaddingColumn = [1.5, 1.5, 1.5, 1.5];

    /// <summary>The bytes of each uint8 array of the padded nesting's innermost table</summary>
    public static readonly byte[] PaddedArray = Filled(200, 7);

    /// <summary>The uint8 arrays of the padded nesting's innermost table</summary>
    public const int PaddedArrays = 500;

    /// <summary>The fields of a chain's table that holds <paramref name="tablesInside"/> tables</summary>
    public static int ChainFields(int tablesInside) => tablesInside == 0 ? 1 : 2;

    /// <summary>The fields of a tree's node of <paramref name="level"/>: a leaf's 3, or a node's 2</summary>
    public static int NodeFields(int level) => level == 0 ? 3 : 2;

    /// <summary>
    /// Whether <paramref name="bytes"/> hold a chain of <paramref name="length"/> tables of the string
    /// and the table before them, around a table of the string alone
    /// </summary>
    public static bool ReadsChain(byte[] bytes, int length)
    {
        var reader = new TableReader(bytes);
        var table = 0;
        for (var index = 0; index < length; index++)
        {
            if (reader.GetString(reader.FieldOffset(table, 0)) != ChainString)
            {
                return false;
            }

            table = reader.FieldOffset(table, 1);
        }

        return reader.GetString(reader.FieldOffset(table, 0)) == ChainString;
    }

    /// <summary>Whether <paramref name="bytes"/> hold a tree of <paramref name="depth"/> levels of <paramref name="fanout"/> nodes</summary>
    public static bool ReadsTree(byte[] bytes, int depth, int fanout) => Leaves(bytes, depth, fanout) == (long)Math.Pow(fanout, depth);

    /// <summary>Whether <paramref name="bytes"/> hold a vector of <paramref name="count"/> tables of their index</summary>
    public static bool ReadsUInt32s(byte[] bytes, int count)
    {
        var reader = new TableReader(bytes);
        var vector = reader.GetVector(reader.RootOffset(0));
        if (vector.Count != count)
        {
            return false;
        }

        var index = 0u;
        foreach (var item in vector.ItemsInPlace())
        {
            var table = new TableReader(item);
            if (table.GetUInt32(table.FieldOffset(0, 0)) != index++)
            {
                return false;
            }
        }

        return true;
    }

    /// <summary>Whether <paramref name="bytes"/> hold a vector of <paramref name="count"/> tables of 1 and the item's string</summary>
    public static bool ReadsStrings(byte[] bytes, int count)
    {
        var reader = new TableReader(bytes);
        var vector = reader.GetVector(reader.RootOffset(0));
        if (vector.Count != count)
        {
            return false;
        }

        foreach (var item in vector.ItemsInPlace())
        {
            var table = new TableReader(item);
            if (table.GetUInt32(table.FieldOffset(0, 0)) != 1 || table.GetString(table.FieldOffset(0, 1)) != ItemString)
            {
                return false;
            }
        }

        return true;
    }

    /// <summary>
    /// Whether <paramref name="bytes"/> hold a table of <paramref name="depth"/> + 1 tables of a uint8
    /// 1 nested in each other, around the innermost table of its float64 array and uint8 arrays, which
    /// starts at a multiple of 8 bytes
    /// </summary>
    public static bool ReadsPadded(byte[] bytes, int depth)
    {
        var reader = new TableReader(bytes);
        var table = reader.RootOffset(0);
        for (var level = depth; level >= 0; level--)
        {
            if (reader.GetUInt8(reader.FieldOffset(table, 0)) != 1)
            {
                return false;
            }

            table = reader.FieldOffset(table, 1);
        }

        if (table % sizeof(double) != 0 || !reader.GetFloat64Array(reader.FieldOffset(table, 0)).SequenceEqual(PaddingColumn))
        {
            return false;
        }

        for (var field = 1; field <= PaddedArrays; field++)
        {
            if (!reader.GetUInt8Array(reader.FieldOffset(table, field)).SequenceEqual(PaddedArray))
            {
                return false;
            }
        }

        return true;
    }

    /// <summary>The leaves of the node in <paramref name="table"/>, at its start, of <paramref name="level"/>, or -1 if a value is wrong</summary>
    private static long Leaves(ReadOnlySpan<byte> table, int level, int fanout)
    {
        var reader = new TableReader(table);
        if (level == 0)
        {
            var leaf =
                reader.GetUInt32(reader.FieldOffset(0, 0)) == 1
                && Bits.Same(reader.GetFloat64(reader.FieldOffset(0, 1)), 2.0)
                && reader.GetString(reader.FieldOffset(0, 2)) == LeafString;

            return leaf ? 1 : -1;
        }

        var vector = reader.GetVector(reader.FieldOffset(0, 1));
        if (reader.GetUInt32(reader.FieldOffset(0, 0)) != level || vector.Count != fanout)
        {
            return -1;
        }

        long leaves = 0;
        foreach (var item in vector.ItemsInPlace())
        {
            var below = Leaves(item, level - 1, fanout);
            if (below < 0)
            {
                return -1;
            }

            leaves += below;
        }

        return leaves;
    }

    private static byte[] Filled(int length, byte value)
    {
        var bytes = new byte[length];
        bytes.AsSpan().Fill(value);

        return bytes;
    }
}

/// <summary>
/// A chain of <paramref name="length"/> builders, each of the string and the builder before it,
/// around a builder of the string alone. Each builder's table, with every table in it, is copied
/// into the next.
/// </summary>
internal readonly struct ChainOfBuilders(int length) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var table = new TableBuilder(1);
        table.SetString(NestedShapes.ChainString);
        for (var index = 0; index < length; index++)
        {
            var parent = new TableBuilder(2);
            parent.SetString(NestedShapes.ChainString);
            parent.SetTable(table);
            table = parent;
        }

        return table.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsChain(bytes, length);
}

/// <summary>The chain of <see cref="ChainOfBuilders"/>, each table recorded in place in the one around it.</summary>
internal readonly struct ChainInPlace(int length) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var builder = new TableBuilder(2);
        builder.SetString(NestedShapes.ChainString);
        builder.SetTable(NestedShapes.ChainFields(length - 1), length - 1, static (table, inside) => SetTable(table, inside));

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsChain(bytes, length);

    /// <summary>Sets the fields of a table of the chain with <paramref name="inside"/> tables in it.</summary>
    private static void SetTable(TableBuilder.Item table, int inside)
    {
        table.SetString(NestedShapes.ChainString);
        if (inside > 0)
        {
            table.SetTable(NestedShapes.ChainFields(inside - 1), inside - 1, static (nested, below) => SetTable(nested, below));
        }
    }
}

/// <summary>
/// A tree of builders <paramref name="depth"/> levels deep: each node a builder of its level, as a
/// uint32, and a vector of <paramref name="fanout"/> nodes of the level below, from their builders,
/// around leaves of a uint32 1, a float64 2 and a string of 20 characters.
/// </summary>
internal readonly struct TreeOfBuilders(int depth, int fanout) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write() => Node(depth, fanout).ToArray();

    public bool Reads(byte[] bytes) => NestedShapes.ReadsTree(bytes, depth, fanout);

    private static TableBuilder Node(int level, int fanout)
    {
        if (level == 0)
        {
            var leaf = new TableBuilder(3);
            leaf.SetUInt32(1);
            leaf.SetFloat64(2.0);
            leaf.SetString(NestedShapes.LeafString);

            return leaf;
        }

        var nodes = new NestedTable[fanout];
        for (var index = 0; index < nodes.Length; index++)
        {
            nodes[index] = Node(level - 1, fanout);
        }

        var node = new TableBuilder(2);
        node.SetUInt32((uint)level);
        node.SetVector(nodes);

        return node;
    }
}

/// <summary>The tree of <see cref="TreeOfBuilders"/>, each vector of nodes recorded in place in its node.</summary>
internal readonly struct TreeInPlace(int depth, int fanout) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var below = new Level(depth - 1, fanout);

        var builder = new TableBuilder(2);
        builder.SetUInt32((uint)depth);
        builder.SetVector(fanout, NestedShapes.NodeFields(below.Depth), below, static (node, _, level) => SetNode(node, level));

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsTree(bytes, depth, fanout);

    private static void SetNode(TableBuilder.Item node, Level level)
    {
        if (level.Depth == 0)
        {
            node.SetUInt32(1);
            node.SetFloat64(2.0);
            node.SetString(NestedShapes.LeafString);

            return;
        }

        var below = level with { Depth = level.Depth - 1 };
        node.SetUInt32((uint)level.Depth);
        node.SetVector(level.Fanout, NestedShapes.NodeFields(below.Depth), below, static (child, _, next) => SetNode(child, next));
    }

    /// <summary>A level of the tree, and the nodes that each node above the leaves holds</summary>
    private readonly record struct Level(int Depth, int Fanout);
}

/// <summary>A vector of <paramref name="count"/> builders, each of a uint32, the item's index.</summary>
internal readonly struct UInt32Builders(int count) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var items = new NestedTable[count];
        for (var index = 0; index < items.Length; index++)
        {
            var item = new TableBuilder(1);
            item.SetUInt32((uint)index);
            items[index] = item;
        }

        var builder = new TableBuilder(1);
        builder.SetVector(items);

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsUInt32s(bytes, count);
}

/// <summary>The vector of <see cref="UInt32Builders"/>, its items recorded in place.</summary>
internal readonly struct UInt32sInPlace(int count) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var builder = new TableBuilder(1);
        builder.SetVector(count, 1, static (item, index) => item.SetUInt32((uint)index));

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsUInt32s(bytes, count);
}

/// <summary>A vector of <paramref name="count"/> builders, each of a uint32 1 and a string of 300 characters.</summary>
internal readonly struct StringBuilders(int count) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var items = new NestedTable[count];
        for (var index = 0; index < items.Length; index++)
        {
            var item = new TableBuilder(2);
            item.SetUInt32(1);
            item.SetString(NestedShapes.ItemString);
            items[index] = item;
        }

        var builder = new TableBuilder(1);
        builder.SetVector(items);

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsStrings(bytes, count);
}

/// <summary>The vector of <see cref="StringBuilders"/>, its items recorded in place.</summary>
internal readonly struct StringsInPlace(int count) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var builder = new TableBuilder(1);
        builder.SetVector(count, 2, static (item, _) => SetItem(item));

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsStrings(bytes, count);

    private static void SetItem(TableBuilder.Item item)
    {
        item.SetUInt32(1);
        item.SetString(NestedShapes.ItemString);
    }
}

/// <summary>
/// A table of <paramref name="depth"/> + 1 tables nested in each other, each of a uint8 1 and the
/// next, around a table of a float64 array of four 1.5 and 500 uint8 arrays of 200 bytes of 7, each
/// from a builder. The float64 array aligns the innermost table, and so every table around it, to 8
/// bytes, so each is padded where it's nested.
/// </summary>
internal readonly struct PaddedFromBuilders(int depth) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var table = new TableBuilder(1 + NestedShapes.PaddedArrays);
        table.SetFloat64Array(NestedShapes.PaddingColumn);
        for (var index = 0; index < NestedShapes.PaddedArrays; index++)
        {
            table.SetUInt8Array(NestedShapes.PaddedArray);
        }

        for (var level = 0; level <= depth; level++)
        {
            var parent = new TableBuilder(2);
            parent.SetUInt8(1);
            parent.SetTable(table);
            table = parent;
        }

        var builder = new TableBuilder(1);
        builder.SetTable(table);

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsPadded(bytes, depth);
}

/// <summary>
/// The tables of <see cref="PaddedFromBuilders"/>, each recorded in place in the one around it, which
/// moves the tables in it by its padding once it's recorded.
/// </summary>
internal readonly struct PaddedInPlace(int depth) : INestedWrite
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public byte[] Write()
    {
        var builder = new TableBuilder(1);
        builder.SetTable(2, depth, static (table, level) => SetLevel(table, level));

        return builder.ToArray();
    }

    public bool Reads(byte[] bytes) => NestedShapes.ReadsPadded(bytes, depth);

    /// <summary>Sets the fields of the table of <paramref name="level"/>, with the tables in it.</summary>
    private static void SetLevel(TableBuilder.Item table, int level)
    {
        table.SetUInt8(1);
        if (level > 0)
        {
            table.SetTable(2, level - 1, static (nested, below) => SetLevel(nested, below));
        }
        else
        {
            table.SetTable(1 + NestedShapes.PaddedArrays, static innermost => SetInnermost(innermost));
        }
    }

    private static void SetInnermost(TableBuilder.Item table)
    {
        table.SetFloat64Array(NestedShapes.PaddingColumn);
        for (var index = 0; index < NestedShapes.PaddedArrays; index++)
        {
            table.SetUInt8Array(NestedShapes.PaddedArray);
        }
    }
}
