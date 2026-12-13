using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using Tafla.Benchmarks.Codecs;

namespace Tafla.Benchmarks;

/// <summary>
/// The strings suite's benchmarks: for each of the <see cref="StringShapes"/>, every codec's write of
/// its 16 strings and its read of every one, tafla's first and again as an A/A pair, and tafla-gen's
/// writes into bytes that the thread keeps and into a buffer writer's memory beside its write into new
/// bytes. tafla and tafla-gen write a
/// table of 16 string fields, and the others an array or a repeated string.
/// </summary>
internal static class StringTables
{
    /// <summary>The report's table of the strings</summary>
    public const string Group = "strings";

    /// <summary>Every codec of the strings, in the order of the report's columns</summary>
    public static readonly IStringsCodec[] Codecs =
    [
        default(TaflaCodec),
        default(TaflaGenCodec),
        default(FlatBuffersCodec),
        default(ProtobufCodec),
        default(MessagePackCodec),
        default(MemoryPackCodec),
    ];

    public static List<Benchmark> All()
    {
        var all = new List<Benchmark>();
        foreach (var shape in StringShapes.All)
        {
            all.AddRange(Benchmarks(shape));
        }

        return all;
    }

    /// <summary>Prints the length of each shape's strings in UTF-8, and each codec's encoded size of them.</summary>
    public static void PrintSizes()
    {
        Console.WriteLine("Encoded size of 16 strings (bytes)");

        var header = string.Concat(Codecs.Select(codec => $"{codec.Name,12}"));
        Console.WriteLine($"  {"shape",-28}{"each",6}{header}");
        foreach (var shape in StringShapes.All)
        {
            var each = Encoding.UTF8.GetByteCount(shape.Strings[0]);
            var sizes = string.Concat(Codecs.Select(codec => $"{codec.SerializeStrings(shape.Strings).Length,12}"));
            Console.WriteLine(string.Create(CultureInfo.InvariantCulture, $"  {shape.Name,-28}{each,6}{sizes}"));
        }
    }

    private static Benchmark[] Benchmarks(StringShape shape)
    {
        var strings = shape.Strings;

        Variant[] serialize =
        [
            .. Loops.WithCopy(new SerializeStrings<TaflaCodec>(strings)),
            Loops.Of<SerializeStrings<TaflaGenCodec>, Original>(new(strings)),
            Loops.Of<SerializeStrings<FlatBuffersCodec>, Original>(new(strings)),
            Loops.Of<SerializeStrings<ProtobufCodec>, Original>(new(strings)),
            Loops.Of<SerializeStrings<MessagePackCodec>, Original>(new(strings)),
            Loops.Of<SerializeStrings<MemoryPackCodec>, Original>(new(strings)),
        ];

        Variant[] deserialize =
        [
            .. Loops.WithCopy(Read<TaflaCodec>(strings)),
            Loops.Of<DeserializeStrings<TaflaGenCodec>, Original>(Read<TaflaGenCodec>(strings)),
            Loops.Of<DeserializeStrings<FlatBuffersCodec>, Original>(Read<FlatBuffersCodec>(strings)),
            Loops.Of<DeserializeStrings<ProtobufCodec>, Original>(Read<ProtobufCodec>(strings)),
            Loops.Of<DeserializeStrings<MessagePackCodec>, Original>(Read<MessagePackCodec>(strings)),
            Loops.Of<DeserializeStrings<MemoryPackCodec>, Original>(Read<MemoryPackCodec>(strings)),
        ];

        Variant[] borrowed =
        [
            .. Loops.WithCopy(new SerializeStrings<TaflaGenCodec>(strings)),
            Loops.Of<SerializeStringsBorrowed<TaflaGenCodec>, Original>(new(strings, default(TaflaGenCodec).SerializeStrings(strings))),
            Loops.Of<SerializeStringsTo<TaflaGenCodec>, Original>(new(strings, new(), default(TaflaGenCodec).SerializeStrings(strings))),
        ];

        return
        [
            new(Group, $"16 × {shape.Name}: serialize", serialize),
            new(Group, $"16 × {shape.Name}: deserialize", deserialize),
            new(Comparison.Borrowed, $"16 × {shape.Name}: borrowed", borrowed),
        ];
    }

    /// <summary>The read of the bytes that the codec writes of <paramref name="strings"/></summary>
    private static DeserializeStrings<TCodec> Read<TCodec>(string[] strings)
        where TCodec : struct, IStringsCodec => new(default(TCodec).SerializeStrings(strings), strings);
}
