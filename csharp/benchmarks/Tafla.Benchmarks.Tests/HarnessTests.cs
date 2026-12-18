namespace Tafla.Benchmarks.Tests;

// The harness runs each variant once a round, in an order that rotates, so that over whole rotations
// each variant takes each position, and follows each other variant, equally often.
public class HarnessTests
{
    private static readonly HarnessOptions Options = new(Rounds: 5, WarmupRounds: 0, SampleTime: TimeSpan.FromMilliseconds(0.01), TieringPasses: 0);

    public static TheoryData<int> Counts() => [1, 2, 3, 4, 5, 6, 7, 8];

    [Theory]
    [MemberData(nameof(Counts))]
    public void RotatesTheOrderOfEachRound(int count)
    {
        var measurements = Harness.Measure(Variants(count), Options);

        var rounds = measurements[0].Samples.Length;
        var orders = count % 2 == 0 ? count : 2 * count;
        Assert.Equal(0, rounds % orders);
        Assert.True(rounds >= Options.Rounds);
        Assert.All(measurements, measurement => Assert.Equal(rounds, measurement.Positions.Length));

        var order = new int[rounds][];
        for (var round = 0; round < rounds; round++)
        {
            order[round] = new int[count];
            for (var variant = 0; variant < count; variant++)
            {
                order[round][measurements[variant].Positions[round]] = variant;
            }

            Assert.Equal(Enumerable.Range(0, count), order[round].Order());
        }

        for (var variant = 0; variant < count; variant++)
        {
            var positions = measurements[variant].Positions.CountBy(position => position).Select(pair => pair.Value);
            Assert.All(positions, times => Assert.Equal(rounds / count, times));
        }

        var followers = order.SelectMany(round => round.Zip(round.Skip(1))).CountBy(pair => pair).Select(pair => pair.Value).ToList();
        Assert.Equal(count * (count - 1), followers.Count);
        Assert.All(followers, times => Assert.Equal(followers[0], times));
    }

    [Fact]
    public void KeepsEveryRound()
    {
        var measurements = Harness.Measure(Variants(3), Options);

        Assert.All(measurements, measurement => Assert.All(measurement.Samples, sample => Assert.True(sample >= 0)));
        Assert.All(measurements, measurement => Assert.True(measurement.Repetitions >= 1));
        Assert.Equal(["0", "1", "2"], measurements.Select(measurement => measurement.Name));
    }

    [Fact]
    public void ReportsABatchAsOneGroupWithTheFirstRowsCopy()
    {
        var result = Batch.Measure(TwoRows(), Options);

        Assert.Equal("batch", result.Name);
        Assert.Equal(
            [("first", false), ("first A/A", true), ("second", false), ("second A/A", false)],
            result.Measurements.Select(measurement => (measurement.Name, measurement.IsCopy))
        );
    }

    [Fact]
    public void WritesTheRecordedRoundsAndTieringOptionsForTheReporter()
    {
        var path = Path.GetTempFileName();
        try
        {
            var run = Run.Start("batch", Options);
            var result = Batch.Measure(TwoRows(), Options);
            run.Add(result);
            run.Finish(path);

            using var json = System.Text.Json.JsonDocument.Parse(File.ReadAllText(path));
            var root = json.RootElement;
            Assert.Equal(2, root.GetProperty("schema").GetInt32());
            Assert.Equal(Options.TieringPasses, root.GetProperty("options").GetProperty("tieringPasses").GetInt32());
            var copy = root.GetProperty("groups")[0].GetProperty("variants")[1];
            Assert.True(copy.GetProperty("aa").GetBoolean());
            Assert.Equal(result.Measurements[1].Samples, copy.GetProperty("samples").EnumerateArray().Select(value => value.GetDouble()));
            Assert.Equal(result.Measurements[1].Positions, copy.GetProperty("positions").EnumerateArray().Select(value => value.GetInt32()));
        }
        finally
        {
            File.Delete(path);
        }
    }

    [Theory]
    [InlineData(null, "dotnet")]
    [InlineData("", "dotnet")]
    [InlineData("my-build", "my-build")]
    public void RecordsTheBuildOrDotnetWhenItHasNoName(string? build, string name)
    {
        var parts = Run.BuildOf(build).Split('/');

        Assert.Equal(3, parts.Length);
        Assert.Equal(name, parts[0]);
        Assert.Equal(typeof(Run).Module.ModuleVersionId.ToString(), parts[1]);
        Assert.Equal(typeof(TableBuilder).Module.ModuleVersionId.ToString(), parts[2]);
    }

    /// <summary>A batch of two rows, each a variant and its A/A copy, named as the variants of a batch's rows are</summary>
    private static List<Benchmark> TwoRows() => [Row("first"), Row("second")];

    private static Benchmark Row(string name) => new("batch", name, [Spin(name), Spin($"{name} A/A", isCopy: true)], Batch: "batch");

    private static Variant Spin(string name, bool isCopy = false) => new(name, calls => Thread.SpinWait(checked((int)calls)), () => true, isCopy);

    private static Variant[] Variants(int count) =>
        [.. Enumerable.Range(0, count).Select(index => new Variant(index.ToString(System.Globalization.CultureInfo.InvariantCulture), calls => Thread.SpinWait(checked((int)calls)), () => true))];
}
