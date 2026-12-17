using System.Collections.Generic;
using System.Linq;

namespace Tafla.Benchmarks;

/// <summary>
/// The benchmarks that are timed together: the harness interleaves the variants of them all in the
/// same rounds, and reports them as one group.
/// </summary>
internal static class Batch
{
    /// <summary>
    /// Splits <paramref name="benchmarks"/> into the batches that are timed together: each run of
    /// adjacent benchmarks of the same <see cref="Benchmark.Batch"/>, and each benchmark of none alone.
    /// </summary>
    public static List<List<Benchmark>> Split(IEnumerable<Benchmark> benchmarks)
    {
        var batches = new List<List<Benchmark>>();
        foreach (var benchmark in benchmarks)
        {
            if (benchmark.Batch != null && batches.Count > 0 && batches[^1][0].Batch == benchmark.Batch)
            {
                batches[^1].Add(benchmark);
            }
            else
            {
                batches.Add([benchmark]);
            }
        }

        return batches;
    }

    /// <summary>
    /// Times the variants of every benchmark of <paramref name="batch"/>, interleaved in the same
    /// rounds, and returns them as one group: a benchmark's own, or for a batch of several, the batch's,
    /// whose rows' variants have names of their own, such as <see cref="Builders.InPlace"/>, so that
    /// each row's compares with the first's. Only the first row's A/A copy counts as the group's, and
    /// the others' are variants of their own.
    /// </summary>
    public static Result Measure(IReadOnlyList<Benchmark> batch, HarnessOptions options)
    {
        var measurements = Harness.Measure([.. batch.SelectMany(benchmark => benchmark.Variants)], options);
        if (batch.Count == 1)
        {
            return new Result(batch[0].Name, measurements);
        }

        var firstRow = batch[0].Variants.Count;
        for (var index = firstRow; index < measurements.Length; index++)
        {
            measurements[index] = measurements[index] with { IsCopy = false };
        }

        return new Result(batch[0].Batch!, measurements);
    }
}
