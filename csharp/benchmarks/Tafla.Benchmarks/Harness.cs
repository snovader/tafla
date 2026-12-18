using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Threading;

namespace Tafla.Benchmarks;

/// <summary>
/// One way to do a benchmark's work: a loop of its own, which does it <c>n</c> times and stores each
/// result in <see cref="Sink"/>, so that the JIT can't leave the work out, and a check of the result
/// that a call stored, which <see cref="Comparison.Check"/> runs before the variant is timed. Each
/// variant's loop is a method of its own, so that dynamic PGO profiles its calls apart from the
/// others'. <paramref name="IsCopy"/> marks the A/A copy of a benchmark's first variant. A variant whose
/// calls keep memory between them has <paramref name="Memory"/>, which the harness prepares before each
/// of its samples and releases after.
/// </summary>
internal sealed record Variant(string Name, Action<long> Loop, Func<bool> Check, bool IsCopy = false, KeptMemory? Memory = null);

/// <summary>
/// The memory that a variant's calls keep between them: <paramref name="Prepare"/> grows it, as a
/// call does, and <paramref name="Release"/> lets it go
/// </summary>
internal sealed record KeptMemory(Action Prepare, Action Release);

/// <summary>
/// A variant's rounds: its calls in each, its time per call in each, in nanoseconds, and its position
/// in each, from 0, in the rounds' order, and the bytes that a call allocates on the managed heap.
/// </summary>
internal sealed record Measurement(string Name, bool IsCopy, long Repetitions, double[] Samples, int[] Positions, double Bytes)
{
    /// <summary>The fastest round's time per call, in nanoseconds</summary>
    public double Fastest => Samples.Min();
}

/// <summary>How long each variant runs.</summary>
internal sealed record HarnessOptions(int Rounds, int WarmupRounds, TimeSpan SampleTime, int TieringPasses);

/// <summary>
/// Times variants of a benchmark, or of a batch of benchmarks, interleaved, as the other languages'
/// comparisons do: every round runs each variant once, in an order that rotates, so that each variant
/// takes each position, and follows each other variant, equally often, as benk's <c>rotation()</c>
/// orders them. Load from other processes then slows every variant alike, and only for some rounds,
/// and so does what a variant leaves to the next, such as the garbage of a long call that allocates.
/// Each variant's sample, in every round, starts after a full garbage collection, so that one
/// variant's garbage doesn't slow another, and the collections that a variant's allocations cause
/// within its sample count as its own. The memory that a variant keeps between calls is prepared
/// before each of its samples, outside the time, and let go after it. It keeps every round, which the
/// shared reporter of <c>typescript/benchmarks/report</c> compares, as benk compares its own.
/// </summary>
internal static class Harness
{
    /// <summary>The calls of each tiering pass, more than the 30 that promote a method at each tier</summary>
    private const int TieringCalls = 40;

    /// <summary>
    /// The pause after each tiering pass, longer than the 100 ms of quiet that tiered compilation waits
    /// for before it counts calls, and than its background compilation
    /// </summary>
    private static readonly TimeSpan TieringPause = TimeSpan.FromMilliseconds(250);

    /// <summary>
    /// Times the variants in whole rotations of at least <see cref="HarnessOptions.Rounds"/> rounds,
    /// after calibrating each and warming them up, and then counts what each one's calls allocate.
    /// </summary>
    public static Measurement[] Measure(IReadOnlyList<Variant> variants, HarnessOptions options)
    {
        Tier(variants, options.TieringPasses);
        var orders = Rotation(variants.Count);

        var repetitions = variants.Select(variant => Calibrate(variant, options.SampleTime)).ToArray();
        if (options.WarmupRounds > 0)
        {
            var (warm, _) = Rounds(variants, repetitions, orders, options.WarmupRounds);
            for (var index = 0; index < variants.Count; index++)
            {
                repetitions[index] = RepetitionsOf(warm[index].Min(), options.SampleTime);
            }
        }

        var count = (options.Rounds + orders.Length - 1) / orders.Length * orders.Length;
        var (samples, positions) = Rounds(variants, repetitions, orders, count);

        var measurements = new Measurement[variants.Count];
        for (var index = 0; index < variants.Count; index++)
        {
            var variant = variants[index];
            var bytes = Allocated(variant, repetitions[index]);
            measurements[index] = new Measurement(variant.Name, variant.IsCopy, repetitions[index], samples[index], positions[index], bytes);
        }

        return measurements;
    }

    /// <summary>
    /// The orders of <paramref name="count"/> variants, one a round, as a balanced Latin square,
    /// Williams' design, as benk's <c>rotation()</c> gives them: over its rounds, every variant takes
    /// every position equally often, and runs straight after every other variant equally often. The
    /// first order is 0, 1, count − 1, 2, count − 2, …, and each next one adds 1 to every variant's
    /// number, modulo count. With an odd count, the orders run in reverse as well.
    /// </summary>
    internal static int[][] Rotation(int count)
    {
        var first = new int[count];
        for (var position = 1; position < count; position++)
        {
            var step = (position + 1) / 2;
            first[position] = position % 2 == 1 ? step : count - step;
        }

        var orders = new List<int[]>();
        for (var shift = 0; shift < count; shift++)
        {
            orders.Add([.. first.Select(variant => (variant + shift) % count)]);
        }

        if (count % 2 == 1)
        {
            orders.AddRange([.. orders.Select(order => order.Reverse().ToArray())]);
        }

        return [.. orders];
    }

    /// <summary>
    /// Calls every variant's loop in passes, with a pause after each, so that tiered compilation
    /// promotes the loops and what they call through tier 0, its instrumented tier and tier 1 before
    /// any are timed, as it promotes an application's hot methods
    /// </summary>
    private static void Tier(IReadOnlyList<Variant> variants, int passes)
    {
        for (var pass = 0; pass < passes; pass++)
        {
            foreach (var variant in variants)
            {
                variant.Memory?.Prepare();
                for (var call = 0; call < TieringCalls; call++)
                {
                    variant.Loop(1);
                }

                variant.Memory?.Release();
            }

            Thread.Sleep(TieringPause);
        }
    }

    /// <summary>
    /// Runs <paramref name="count"/> rounds of the variants, each once a round, in the orders of a
    /// rotation, one after another, and returns each one's time per call in every round, in
    /// nanoseconds, and its position in every round
    /// </summary>
    private static (double[][] Samples, int[][] Positions) Rounds(
        IReadOnlyList<Variant> variants,
        long[] repetitions,
        int[][] orders,
        int count
    )
    {
        var samples = variants.Select(_ => new double[count]).ToArray();
        var positions = variants.Select(_ => new int[count]).ToArray();

        for (var round = 0; round < count; round++)
        {
            var order = orders[round % orders.Length];
            for (var position = 0; position < order.Length; position++)
            {
                var index = order[position];
                samples[index][round] = PerCall(variants[index], repetitions[index]);
                positions[index][round] = position;
            }
        }

        return (samples, positions);
    }

    /// <summary>Returns the time per call of <paramref name="n"/> calls, in nanoseconds, after a full collection</summary>
    private static double PerCall(Variant variant, long n)
    {
        variant.Memory?.Prepare();
        Collect();

        var start = Stopwatch.GetTimestamp();
        variant.Loop(n);
        var elapsed = Stopwatch.GetElapsedTime(start);

        variant.Memory?.Release();
        return elapsed.TotalNanoseconds / n;
    }

    /// <summary>Counts the repetitions that take about <paramref name="sampleTime"/>, from calls that take at least a tenth of it</summary>
    private static long Calibrate(Variant variant, TimeSpan sampleTime)
    {
        for (long n = 1; ; n *= 2)
        {
            variant.Memory?.Prepare();
            var start = Stopwatch.GetTimestamp();
            variant.Loop(n);
            var elapsed = Stopwatch.GetElapsedTime(start);
            variant.Memory?.Release();

            if (elapsed >= sampleTime / 10)
            {
                return RepetitionsOf(elapsed.TotalNanoseconds / n, sampleTime);
            }
        }
    }

    /// <summary>Returns the calls of <paramref name="perCall"/> nanoseconds that take about <paramref name="sampleTime"/></summary>
    private static long RepetitionsOf(double perCall, TimeSpan sampleTime) =>
        Math.Max(1, (long)(sampleTime.TotalNanoseconds / Math.Max(perCall, 1)));

    /// <summary>Returns the bytes that a call allocates, the fewest of three samples of <paramref name="n"/> calls</summary>
    private static double Allocated(Variant variant, long n)
    {
        var fewest = double.MaxValue;
        for (var sample = 0; sample < 3; sample++)
        {
            variant.Memory?.Prepare();
            Collect();

            var before = GC.GetAllocatedBytesForCurrentThread();
            variant.Loop(n);
            var after = GC.GetAllocatedBytesForCurrentThread();
            variant.Memory?.Release();

            fewest = Math.Min(fewest, (double)(after - before) / n);
        }

        return fewest;
    }

    private static void Collect()
    {
        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();
    }
}
