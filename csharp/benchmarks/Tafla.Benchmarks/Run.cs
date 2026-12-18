using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime;
using System.Runtime.InteropServices;
using System.Text.Json;

namespace Tafla.Benchmarks;

/// <summary>
/// A group's measurements: a benchmark's, or a batch's, and each variant's, the first the one that the
/// others are compared with.
/// </summary>
internal sealed record Result(string Name, Measurement[] Measurements)
{
    /// <summary>Returns a line of each variant's fastest round, to follow the run on stderr.</summary>
    public string Summary() =>
        $"{Name}: "
        + string.Join(", ", Measurements.Select(measurement => $"{measurement.Name} {measurement.Fastest:G4} ns"));
}

/// <summary>
/// A process's run of a suite, as <c>--json</c> writes it for the shared reporter of
/// <c>typescript/benchmarks/report</c>, whose README describes its fields. Its groups are benk's
/// <c>RecordedGroup</c>s.
/// </summary>
internal sealed record Run(
    int Schema,
    string Revision,
    string Build,
    string Suite,
    RunRuntime Runtime,
    RunOptions Options,
    string[] Load,
    List<RunGroup> Groups
)
{
    /// <summary>The schema of a run, which the reporter checks</summary>
    private const int RunSchema = 2;

    private static readonly JsonSerializerOptions JsonOptions = new() { PropertyNamingPolicy = JsonNamingPolicy.CamelCase };

    /// <summary>Starts a run of a suite, with the machine's load now.</summary>
    public static Run Start(string suite, HarnessOptions options) =>
        new(
            RunSchema,
            Environment.GetEnvironmentVariable("TAFLA_REVISION") ?? "",
            BuildOf(Environment.GetEnvironmentVariable("TAFLA_BUILD")),
            suite,
            new RunRuntime(
                ".NET",
                Environment.Version.ToString(),
                RuntimeInformation.OSDescription,
                RuntimeInformation.ProcessArchitecture.ToString().ToLowerInvariant(),
                Environment.ProcessorCount
            ),
            new RunOptions(options.Rounds, options.WarmupRounds, options.SampleTime.TotalMilliseconds, options.TieringPasses, GCSettings.IsServerGC),
            [Machine.Uptime(), ""],
            []
        );

    /// <summary>
    /// Returns the build that a run records: the one that <c>TAFLA_BUILD</c> names, or <c>dotnet</c>,
    /// also for the empty name that the reporter gives <c>dotnet</c>, which it can't fingerprint, and
    /// the IDs of the benchmarks' and the runtime's assemblies, since the executable can be the same
    /// app host for different assemblies.
    /// </summary>
    internal static string BuildOf(string? build) =>
        $"{(string.IsNullOrEmpty(build) ? "dotnet" : build)}/{typeof(Run).Module.ModuleVersionId}/{typeof(Tafla.TableBuilder).Module.ModuleVersionId}";

    /// <summary>Records a group's measurements.</summary>
    public void Add(Result result) =>
        Groups.Add(
            new RunGroup(
                result.Name,
                [
                    .. result.Measurements.Select(measurement => new RunVariant(
                        measurement.Name,
                        measurement.IsCopy,
                        measurement.Repetitions,
                        measurement.Samples,
                        measurement.Positions,
                        measurement.Bytes
                    )),
                ]
            )
        );

    /// <summary>Records the machine's load at the end, and writes the run as JSON to the path.</summary>
    public void Finish(string? path)
    {
        Load[1] = Machine.Uptime();
        if (path is not null)
        {
            File.WriteAllText(path, JsonSerializer.Serialize(this, JsonOptions));
        }
    }
}

internal sealed record RunRuntime(string Name, string Version, string Platform, string Arch, int Cpus);

/// <summary>A run's options, its sample time in milliseconds, as benk's</summary>
internal sealed record RunOptions(int Rounds, int WarmupRounds, double SampleTime, int TieringPasses, bool ServerGC);

internal sealed record RunGroup(string Name, RunVariant[] Variants);

internal sealed record RunVariant(string Name, bool Aa, long Repetitions, double[] Samples, int[] Positions, double HeapBytes);
