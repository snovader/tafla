using System.Collections.Generic;
using System.Linq;

namespace Tafla.Benchmarks;

/// <summary>
/// The benchmarks that are timed together: the harness interleaves the variants of them all in the
/// same rounds, and each benchmark keeps its own measurements.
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
    /// rounds, and returns each benchmark's measurements, in its order.
    /// </summary>
    public static Result[] Measure(IReadOnlyList<Benchmark> batch, HarnessOptions options)
    {
        var measurements = Harness.Measure([.. batch.SelectMany(benchmark => benchmark.Variants)], options);

        var results = new Result[batch.Count];
        var start = 0;
        for (var index = 0; index < batch.Count; index++)
        {
            var end = start + batch[index].Variants.Count;
            results[index] = new Result(batch[index], measurements[start..end]);
            start = end;
        }

        return results;
    }
}
