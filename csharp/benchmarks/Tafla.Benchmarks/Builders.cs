using System.Collections.Generic;
using System.Globalization;

namespace Tafla.Benchmarks;

/// <summary>
/// The builders suite's benchmarks: each of the <see cref="NestedShapes"/>, and then of the
/// <see cref="TableShapes"/>, written from a builder for each table and in place, each way a row of
/// its own, with its A/A copy. The two rows of a shape are
/// a batch, timed together, so that the harness interleaves both ways and their copies in the same
/// rounds. The rows are those of the other languages' suites of nested builders. The long ones, of the
/// vector of 100,000 tables of a uint32, run only when asked for.
/// </summary>
internal static class Builders
{
    /// <summary>The report's table of nested builders</summary>
    public const string Group = "builders";

    /// <summary>The variant of a row that writes from a builder for each table, as the other languages name it</summary>
    public const string FromBuilders = "builders";

    /// <summary>The variant of a row that writes in place, as the other languages name it</summary>
    public const string InPlace = "in place";

    /// <summary>The lengths of the chains, in tables of the string and the table before them</summary>
    public static readonly int[] ChainLengths = [10, 200, 400];

    /// <summary>The depths of the padded nestings, each of depth + 1 tables of a uint8 around the innermost</summary>
    public static readonly int[] PaddedDepths = [1, 10, 100, 400];

    /// <summary>The items of the vector of tables of a uint32, which is long</summary>
    public const int UInt32Items = 100_000;

    /// <summary>The items of the vector of tables of a string</summary>
    public const int StringItems = 5_000;

    /// <summary>The arrays of each table of uint8 arrays</summary>
    public const int UInt8ArrayCount = 1_000;

    /// <summary>The lengths in bytes of the arrays of the tables of uint8 arrays</summary>
    public static readonly int[] UInt8ArrayLengths = [63, 255];

    /// <summary>The arrays of the table of int16 arrays, and of the table of float64 arrays</summary>
    public const int WideArrayCount = 100;

    /// <summary>The strings of each table of strings of <see cref="StringLengths"/></summary>
    public const int StringCount = 2_000;

    /// <summary>The lengths in bytes of the strings of the tables of strings</summary>
    public static readonly int[] StringLengths = [63, 64, 255, 256];

    /// <summary>The counts of the strings of the tables of short strings</summary>
    public static readonly int[] ShortStringCounts = [16, 100, 20_000];

    /// <summary>The items of the vector of tables of 32 bytes</summary>
    public const int SmallTableItems = 5_000;

    /// <summary>The items of the vector of tables of 512 bytes</summary>
    public const int LargeTableItems = 1_000;

    /// <summary>The uint32s of the table of uint32s</summary>
    public const int UInt32Count = 20_000;

    /// <summary>Every row, in the other languages' order, but for the long ones unless <paramref name="includeLong"/>.</summary>
    public static List<Benchmark> All(bool includeLong)
    {
        var all = new List<Benchmark>();
        foreach (var length in ChainLengths)
        {
            all.AddRange(Chains(length));
        }

        all.AddRange(Trees("deep", 12, 2));
        all.AddRange(Trees("wide", 4, 10));
        if (includeLong)
        {
            all.AddRange(UInt32Vectors(UInt32Items));
        }

        all.AddRange(StringVectors(StringItems));
        foreach (var depth in PaddedDepths)
        {
            all.AddRange(PaddedNesting(depth));
        }

        all.AddRange(TableShapeRows());

        return all;
    }

    private static Benchmark[] Chains(int length)
    {
        var builders = new ChainOfBuilders(length);
        var expected = builders.Write();
        var chain = $"chain of {Count(length)}";

        return
        [
            Row($"{chain} builders", FromBuilders, chain, builders, expected),
            Row($"{chain} tables in place", InPlace, chain, new ChainInPlace(length), expected),
        ];
    }

    private static Benchmark[] Trees(string kind, int depth, int fanout)
    {
        var builders = new TreeOfBuilders(depth, fanout);
        var expected = builders.Write();
        var tree = $"{kind} tree (depth {depth}, fanout {fanout})";

        return
        [
            Row($"{tree} of builders", FromBuilders, tree, builders, expected),
            Row($"{tree} in place", InPlace, tree, new TreeInPlace(depth, fanout), expected),
        ];
    }

    private static Benchmark[] UInt32Vectors(int count)
    {
        var builders = new UInt32Builders(count);
        var expected = builders.Write();
        var vector = $"vector of {Count(count)}";

        return
        [
            Row($"{vector} builders of a uint32", FromBuilders, vector, builders, expected),
            Row($"{vector} tables of a uint32 in place", InPlace, vector, new UInt32sInPlace(count), expected),
        ];
    }

    private static Benchmark[] StringVectors(int count)
    {
        var builders = new StringBuilders(count);
        var expected = builders.Write();
        var vector = $"vector of {Count(count)}";

        return
        [
            Row($"{vector} builders of a string", FromBuilders, vector, builders, expected),
            Row($"{vector} tables of a string in place", InPlace, vector, new StringsInPlace(count), expected),
        ];
    }

    private static Benchmark[] PaddedNesting(int depth)
    {
        var builders = new PaddedFromBuilders(depth);
        var expected = builders.Write();
        var nesting = $"padded nesting of depth {Count(depth)}";

        return
        [
            Row($"{nesting} from builders", FromBuilders, nesting, builders, expected),
            Row($"{nesting} in place", InPlace, nesting, new PaddedInPlace(depth), expected),
        ];
    }

    /// <summary>The rows of the <see cref="TableShapes"/>, in the other languages' order.</summary>
    private static List<Benchmark> TableShapeRows()
    {
        var rows = new List<Benchmark>();
        foreach (var length in UInt8ArrayLengths)
        {
            var arrays = new UInt8Arrays(UInt8ArrayCount, TableShapes.BytesOf(length));
            rows.AddRange(Table($"table of {Count(UInt8ArrayCount)} uint8 arrays of {length} B", arrays));
        }

        var elements = Count(TableShapes.ArrayElements);
        rows.AddRange(Table($"table of {WideArrayCount} int16 arrays of {elements}", new Int16Arrays(WideArrayCount)));
        rows.AddRange(Table($"table of {WideArrayCount} float64 arrays of {elements}", new Float64Arrays(WideArrayCount)));
        foreach (var length in StringLengths)
        {
            var strings = new Strings(StringCount, TableShapes.StringOf(length));
            rows.AddRange(Table($"table of {Count(StringCount)} strings of {length} B", strings));
        }

        var document = $"padded document of {Count(TableShapes.DocumentRows)} rows";
        rows.AddRange(Shape(document, new PaddedDocumentFromBuilder(), new PaddedDocumentInPlace()));

        foreach (var count in ShortStringCounts)
        {
            rows.AddRange(Table($"table of {Count(count)} strings of 8 B", new Strings(count, TableShapes.ShortString)));
        }

        rows.AddRange(Vector($"vector of {Count(SmallTableItems)} tables of 32 B", SmallTableItems, new SmallTables()));
        rows.AddRange(Vector($"vector of {Count(LargeTableItems)} tables of 512 B", LargeTableItems, new LargeTables()));
        rows.AddRange(Table($"table of {Count(UInt32Count)} uint32s", new UInt32s(UInt32Count)));

        var rejected = $"rejected vector of {Count(TableShapes.RejectedItems)} tables of 1,000 B";
        rows.AddRange(Shape(rejected, new RejectedVectorFromBuilders(), new RejectedVectorInPlace()));

        return rows;
    }

    private static Benchmark[] Table<TContents>(string shape, TContents contents)
        where TContents : struct, ITableContents =>
        Shape(shape, new TableFromBuilder<TContents>(contents), new TableInPlace<TContents>(contents));

    private static Benchmark[] Vector<TContents>(string shape, int count, TContents contents)
        where TContents : struct, IItemContents =>
        Shape(shape, new VectorFromBuilders<TContents>(count, contents), new VectorInPlace<TContents>(count, contents));

    /// <summary>
    /// The rows of a shape of the <see cref="TableShapes"/>, from builders and in place, each of which
    /// must write the bytes of the builders, or none, for the vector that's rejected
    /// </summary>
    private static Benchmark[] Shape<TBuilders, TInPlace>(string shape, TBuilders builders, TInPlace inPlace)
        where TBuilders : struct, INestedWrite
        where TInPlace : struct, INestedWrite
    {
        var expected = builders.Write();

        return
        [
            Row($"{shape} from builders", FromBuilders, shape, builders, expected),
            Row($"{shape} in place", InPlace, shape, inPlace, expected),
        ];
    }

    /// <summary>
    /// A row of one way of writing a shape, <paramref name="way"/>, and its A/A copy, which must write
    /// <paramref name="expected"/>, timed in the batch of the shape's rows, <paramref name="shape"/>.
    /// </summary>
    private static Benchmark Row<TWrite>(string name, string way, string shape, TWrite write, byte[] expected)
        where TWrite : struct, INestedWrite =>
        new(Group, name, Loops.WithCopy(new WriteNested<TWrite>(way, write, expected)), shape);

    /// <summary>A count with its thousands separated, as the other languages name their rows</summary>
    private static string Count(int count) => count.ToString("N0", CultureInfo.InvariantCulture);
}
