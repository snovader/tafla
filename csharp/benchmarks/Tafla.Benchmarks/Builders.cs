using System.Collections.Generic;
using System.Globalization;

namespace Tafla.Benchmarks;

/// <summary>
/// The builders suite's benchmarks: each of the <see cref="NestedShapes"/> written from a builder for
/// each table and in place, each way a row of its own, with its A/A copy. The rows are those of the
/// other languages' suites of nested builders. The long ones, the chain of 2,000 tables, the vectors
/// of 100,000 and the padded nesting of depth 1,000, run only when asked for.
/// </summary>
internal static class Builders
{
    /// <summary>The report's table of nested builders</summary>
    public const string Group = "builders";

    /// <summary>The lengths of the chains, in tables of the string and the table before them, of which the last is long</summary>
    public static readonly int[] ChainLengths = [10, 200, 2_000];

    /// <summary>The depths of the padded nestings, each of depth + 1 tables of a uint8 around the innermost, of which the last is long</summary>
    public static readonly int[] PaddedDepths = [1, 10, 100, 1_000];

    /// <summary>The items of the vector of tables of a uint32, which is long</summary>
    public const int UInt32Items = 100_000;

    /// <summary>The items of the vector of tables of a string</summary>
    public const int StringItems = 5_000;

    /// <summary>Every row, in the other languages' order, but for the long ones unless <paramref name="includeLong"/>.</summary>
    public static List<Benchmark> All(bool includeLong)
    {
        var all = new List<Benchmark>();
        foreach (var length in ChainLengths)
        {
            if (includeLong || length != ChainLengths[^1])
            {
                all.AddRange(Chains(length));
            }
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
            if (includeLong || depth != PaddedDepths[^1])
            {
                all.AddRange(PaddedNesting(depth));
            }
        }

        return all;
    }

    private static Benchmark[] Chains(int length)
    {
        var builders = new ChainOfBuilders(length);
        var expected = builders.Write();
        var tables = Count(length);

        return
        [
            Row($"chain of {tables} builders", builders, expected),
            Row($"chain of {tables} tables in place", new ChainInPlace(length), expected),
        ];
    }

    private static Benchmark[] Trees(string kind, int depth, int fanout)
    {
        var builders = new TreeOfBuilders(depth, fanout);
        var expected = builders.Write();
        var tree = $"{kind} tree (depth {depth}, fanout {fanout})";

        return [Row($"{tree} of builders", builders, expected), Row($"{tree} in place", new TreeInPlace(depth, fanout), expected)];
    }

    private static Benchmark[] UInt32Vectors(int count)
    {
        var builders = new UInt32Builders(count);
        var expected = builders.Write();
        var items = Count(count);

        return
        [
            Row($"vector of {items} builders of a uint32", builders, expected),
            Row($"vector of {items} tables of a uint32 in place", new UInt32sInPlace(count), expected),
        ];
    }

    private static Benchmark[] StringVectors(int count)
    {
        var builders = new StringBuilders(count);
        var expected = builders.Write();
        var items = Count(count);

        return
        [
            Row($"vector of {items} builders of a string", builders, expected),
            Row($"vector of {items} tables of a string in place", new StringsInPlace(count), expected),
        ];
    }

    private static Benchmark[] PaddedNesting(int depth)
    {
        var builders = new PaddedFromBuilders(depth);
        var expected = builders.Write();
        var nesting = $"padded nesting of depth {Count(depth)}";

        return [Row($"{nesting} from builders", builders, expected), Row($"{nesting} in place", new PaddedInPlace(depth), expected)];
    }

    /// <summary>A row of one way of writing a shape, and its A/A copy, which must write <paramref name="expected"/>.</summary>
    private static Benchmark Row<TWrite>(string name, TWrite write, byte[] expected)
        where TWrite : struct, INestedWrite => new(Group, name, Loops.WithCopy(new WriteNested<TWrite>(write, expected)));

    /// <summary>A count with its thousands separated, as the other languages name their rows</summary>
    private static string Count(int count) => count.ToString("N0", CultureInfo.InvariantCulture);
}
