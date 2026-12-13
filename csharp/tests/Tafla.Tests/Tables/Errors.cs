using System.Text.Json;

namespace Tafla.Tests.Tables;

/// <summary>
/// A decode error as the conformance suite describes it: its kind and the numbers of that kind, which
/// are 0 where the kind has none
/// </summary>
public sealed record DecodeError(DecodeErrorKind Kind, long Position, long ByteLength, int Available, long End)
{
    /// <summary>The description of an exception, with the numbers that its kind has</summary>
    public static DecodeError Of(DecodeException error) =>
        new(error.Kind, error.Position, error.ByteLength, error.Available, error.End);

    /// <summary>Parses an error of a case's <c>error</c></summary>
    public static DecodeError Parse(JsonElement error)
    {
        var kind = error.GetProperty("kind").GetString() switch
        {
            "out-of-range" => DecodeErrorKind.OutOfRange,
            "invalid-utf8" => DecodeErrorKind.InvalidUtf8,
            "item-ends-before-start" => DecodeErrorKind.ItemEndsBeforeStart,
            var other => throw new InvalidDataException($"{other} isn't a decode error's kind"),
        };

        return new DecodeError(
            kind,
            Number(error, "position"),
            Number(error, "byteLength"),
            (int)Number(error, "available"),
            Number(error, "end")
        );
    }

    private static long Number(JsonElement error, string name) =>
        error.TryGetProperty(name, out var number) ? number.GetInt64() : 0;
}

/// <summary>
/// A build error as the conformance suite describes it: its kind and the numbers of that kind, which
/// are 0 where the kind has none
/// </summary>
public sealed record BuildError(
    BuildErrorKind Kind,
    OffsetType OffsetType,
    uint Version,
    int Fields,
    int FieldsSet,
    int Index,
    long Length,
    int StructSize
)
{
    /// <summary>The description of an exception, with the numbers that its kind has</summary>
    public static BuildError Of(BuildException error) =>
        new(
            error.Kind,
            error.Kind is BuildErrorKind.VersionTooLarge or BuildErrorKind.HeaderTooLong or BuildErrorKind.TooLong
                ? error.OffsetType
                : default,
            error.Version,
            error.Fields,
            error.FieldsSet,
            error.Index,
            error.Length,
            error.StructSize
        );

    /// <summary>Parses a rejection's <c>error</c></summary>
    public static BuildError Parse(JsonElement error)
    {
        var kind = error.GetProperty("kind").GetString() switch
        {
            "version-too-large" => BuildErrorKind.VersionTooLarge,
            "header-too-long" => BuildErrorKind.HeaderTooLong,
            "too-many-fields" => BuildErrorKind.TooManyFields,
            "too-long" => BuildErrorKind.TooLong,
            "incomplete" => BuildErrorKind.Incomplete,
            "not-whole-structs" => BuildErrorKind.NotWholeStructs,
            var other => throw new InvalidDataException($"{other} isn't a build error's kind"),
        };
        var offsetType = error.TryGetProperty("offsetType", out var name) ? Suite.ParseOffsetType(name) : default;

        return new BuildError(
            kind,
            offsetType,
            (uint)Number(error, "version"),
            (int)Number(error, "fields"),
            (int)Number(error, "set"),
            (int)Number(error, "index"),
            Number(error, "length"),
            (int)Number(error, "size")
        );
    }

    private static long Number(JsonElement error, string name) =>
        error.TryGetProperty(name, out var number) ? number.GetInt64() : 0;
}
