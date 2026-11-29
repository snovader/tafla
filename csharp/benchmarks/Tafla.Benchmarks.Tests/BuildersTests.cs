namespace Tafla.Benchmarks.Tests;

// The builders suite's rows are those of the other languages' suites of nested builders. Each way of
// writing a shape writes the same bytes, which read back as the shape, as RoundTripTests checks with
// the benchmarks' checks, which share the static Sink.
public class BuildersTests
{
    /// <summary>Every row of the other languages' suites, in their order</summary>
    private static readonly string[] Rows =
    [
        "chain of 10 builders",
        "chain of 10 tables in place",
        "chain of 200 builders",
        "chain of 200 tables in place",
        "chain of 2,000 builders",
        "chain of 2,000 tables in place",
        "deep tree (depth 12, fanout 2) of builders",
        "deep tree (depth 12, fanout 2) in place",
        "wide tree (depth 4, fanout 10) of builders",
        "wide tree (depth 4, fanout 10) in place",
        "vector of 100,000 builders of a uint32",
        "vector of 100,000 tables of a uint32 in place",
        "vector of 5,000 builders of a string",
        "vector of 5,000 tables of a string in place",
        "padded nesting of depth 1 from builders",
        "padded nesting of depth 1 in place",
        "padded nesting of depth 10 from builders",
        "padded nesting of depth 10 in place",
        "padded nesting of depth 100 from builders",
        "padded nesting of depth 100 in place",
        "padded nesting of depth 1,000 from builders",
        "padded nesting of depth 1,000 in place",
    ];

    /// <summary>The rows that run only with <c>--long</c></summary>
    private static readonly string[] LongRows =
    [
        "chain of 2,000 builders",
        "chain of 2,000 tables in place",
        "vector of 100,000 builders of a uint32",
        "vector of 100,000 tables of a uint32 in place",
        "padded nesting of depth 1,000 from builders",
        "padded nesting of depth 1,000 in place",
    ];

    [Fact]
    public void HasTheOtherLanguagesRows()
    {
        Assert.Equal(Rows, Builders.All(includeLong: true).Select(benchmark => benchmark.Name));
        Assert.Equal(Rows.Except(LongRows), Builders.All(includeLong: false).Select(benchmark => benchmark.Name));
    }

    [Fact]
    public void ChecksReadEveryLeafOfTheTree()
    {
        var bytes = new TreeInPlace(4, 10).Write();

        Assert.True(new TreeInPlace(4, 10).Reads(bytes));
        Assert.False(new TreeInPlace(4, 9).Reads(bytes));
        Assert.False(new TreeInPlace(3, 10).Reads(bytes));
    }
}
