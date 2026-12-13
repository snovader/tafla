using System.Text.Json;

namespace Tafla.Tests.Tables;

/// <summary>
/// A read of bytes that aren't a table's, with a reader of <see cref="Layout"/>, by the getter of the
/// type that <see cref="Read"/> names, or <c>field-offset</c>, at <see cref="Position"/>. It returns
/// <see cref="Value"/>, as a description holds values, or fails with <see cref="Error"/>.
/// <see cref="Index"/> is the item of a vector, the string of a vector of strings or the field of a
/// field offset, and <see cref="Size"/> the size of a struct or of each struct of an array.
/// </summary>
public sealed record ReadCase(
    string Name,
    byte[] Bytes,
    Layout Layout,
    string Read,
    int Position,
    int? Index,
    int? Size,
    JsonElement? Value,
    DecodeError? Error
)
{
    public override string ToString() => Name;

    public static ReadCase Parse(JsonElement read) =>
        new(
            read.GetProperty("name").GetString()!,
            [.. read.GetProperty("bytes").EnumerateArray().Select(value => value.GetByte())],
            Suite.ParseLayout(read.GetProperty("layout")),
            read.GetProperty("read").GetString()!,
            read.GetProperty("position").GetInt32(),
            read.TryGetProperty("index", out var index) ? index.GetInt32() : null,
            read.TryGetProperty("size", out var size) ? size.GetInt32() : null,
            read.TryGetProperty("value", out var value) ? value.Clone() : null,
            read.TryGetProperty("error", out var error) ? DecodeError.Parse(error) : null
        );
}

/// <summary>
/// A table that a builder can't write, which fails at the step <see cref="Fails"/> with
/// <see cref="Error"/>, and the largest table like it that a builder writes,
/// <see cref="Neighbour"/>, which succeeds at that step, and is <see cref="NeighbourLength"/> bytes
/// when it's finished.
/// </summary>
public sealed record Rejection(
    string Name,
    RejectionTable Table,
    BuildStep Fails,
    BuildError Error,
    RejectionTable Neighbour,
    long? NeighbourLength
)
{
    public override string ToString() => Name;

    public static Rejection Parse(JsonElement rejection)
    {
        // Every rejection has a neighbour
        var described = rejection.GetProperty("neighbour");
        var neighbour = RejectionTable.Parse(described.GetProperty("table"));
        long? length = described.TryGetProperty("length", out var bytes) ? bytes.GetInt64() : null;

        return new Rejection(
            rejection.GetProperty("name").GetString()!,
            RejectionTable.Parse(rejection.GetProperty("table")),
            BuildStep.Parse(rejection.GetProperty("fails")),
            BuildError.Parse(rejection.GetProperty("error")),
            neighbour,
            length
        );
    }
}

public enum BuildStepKind
{
    Constructor,
    Field,
    Finish,
}

/// <summary>The step of building a table that fails: creating the builder, setting a field or finishing</summary>
public readonly record struct BuildStep(BuildStepKind At, int Field)
{
    public static BuildStep Parse(JsonElement step) =>
        step.GetProperty("at").GetString() switch
        {
            "constructor" => new BuildStep(BuildStepKind.Constructor, 0),
            "field" => new BuildStep(BuildStepKind.Field, step.GetProperty("field").GetInt32()),
            "finish" => new BuildStep(BuildStepKind.Finish, 0),
            var other => throw new InvalidDataException($"{other} isn't a step of building"),
        };
}

/// <summary>
/// A table of a rejection, built with a builder of <see cref="Count"/> fields, or as many as
/// <see cref="Fields"/> without one
/// </summary>
public sealed record RejectionTable(Layout Layout, uint Version, int? Count, IReadOnlyList<RejectionField> Fields)
{
    public static RejectionTable Parse(JsonElement table) =>
        new(
            Suite.ParseLayout(table.GetProperty("layout")),
            table.TryGetProperty("version", out var version) ? version.GetUInt32() : 0,
            table.TryGetProperty("count", out var count) ? count.GetInt32() : null,
            [.. table.GetProperty("fields").EnumerateArray().Select(RejectionField.Parse)]
        );

    /// <summary>
    /// Builds the table up to <paramref name="step"/>, and returns the bytes when
    /// <paramref name="finish"/> or the step finishes the table. A table of fewer fields than a field
    /// step's index sets them all. With <paramref name="finish"/>, a step that succeeds is followed by
    /// the rest.
    /// </summary>
    /// <exception cref="BuildException">The builder rejects the table at the step, or after it.</exception>
    /// <exception cref="InvalidOperationException">
    /// The builder rejects the table before the step, so that an earlier step's error can't pass for
    /// the step's.
    /// </exception>
    public byte[]? BuildTo(BuildStep step, bool finish)
    {
        // The items that vectors repeat, built once, before the builder, as their parents' are
        var repeated = Fields.Select(field => field is RepeatedVector vector ? vector.Item.Nested() : (NestedTable?)null).ToArray();

        var builder = step.At == BuildStepKind.Constructor ? Builder() : BeforeStep(step, Builder);
        if (step.At == BuildStepKind.Constructor && !finish)
        {
            return null;
        }

        var before = step.At == BuildStepKind.Field ? Math.Min(step.Field, Fields.Count) : Fields.Count;
        for (var index = 0; index < before; index++)
        {
            var field = Fields[index];
            var item = repeated[index];
            if (step.At == BuildStepKind.Constructor)
            {
                field.SetOn(builder, item);
            }
            else
            {
                BeforeStep(step, () =>
                {
                    field.SetOn(builder, item);
                    return builder;
                });
            }
        }

        if (step.At == BuildStepKind.Field)
        {
            if (before < Fields.Count)
            {
                Fields[before].SetOn(builder, repeated[before]);
            }

            if (!finish)
            {
                return null;
            }

            for (var index = before + 1; index < Fields.Count; index++)
            {
                Fields[index].SetOn(builder, repeated[index]);
            }
        }

        return builder.ToArray();
    }

    private static T BeforeStep<T>(BuildStep step, Func<T> build)
    {
        try
        {
            return build();
        }
        catch (BuildException exception)
        {
            throw new InvalidOperationException($"The builder rejected the table before {step}", exception);
        }
    }

    /// <summary>Sets every field, for a parent to nest the builder</summary>
    public TableBuilder Built()
    {
        var builder = Builder();
        foreach (var field in Fields)
        {
            if (field is RepeatedVector)
            {
                throw new InvalidDataException("Only a root field repeats an item");
            }

            field.SetOn(builder, null);
        }

        return builder;
    }

    private TableBuilder Builder() => new(Count ?? Fields.Count, Layout.ToTableLayout(Version));
}

/// <summary>A nested table of a rejection, from its builder or its bytes</summary>
public sealed record RejectionItem(Source From, RejectionTable Table)
{
    public static RejectionItem Parse(JsonElement item) =>
        new(Suite.ParseSource(item.GetProperty("from")), RejectionTable.Parse(item.GetProperty("table")));

    public NestedTable Nested() => From == Source.Builder ? Table.Built() : (NestedTable)Table.Built().ToArray();
}

/// <summary>
/// A field of a rejection: a valid case's field, or one that describes its large value rather than
/// holding it, or holds what no valid case's field holds
/// </summary>
public abstract record RejectionField
{
    public static RejectionField Parse(JsonElement field)
    {
        var type = field.GetProperty("type").GetString()!;
        switch (type)
        {
            case "struct[]" when field.TryGetProperty("bytes", out var bytes):
                return new RawStructArray(
                    [.. bytes.EnumerateArray().Select(value => value.GetByte())],
                    field.GetProperty("size").GetInt32(),
                    field.GetProperty("alignment").GetInt32()
                );

            case "table":
                int? alignment = field.TryGetProperty("alignment", out var given) ? given.GetInt32() : null;
                return new NestedRejection(RejectionItem.Parse(field), alignment);

            case "vector" when field.GetProperty("items") is { ValueKind: JsonValueKind.Object } fill:
                return new RepeatedVector(RejectionItem.Parse(fill.GetProperty("fill")), fill.GetProperty("length").GetInt32());

            case "vector":
                return new RejectionVector([.. field.GetProperty("items").EnumerateArray().Select(RejectionItem.Parse)]);

            case "string[]":
                return new Described(new StringVectorField(new Seq<string>(field.GetProperty("value").EnumerateArray().Select(FilledString))));

            default:
                if (field.TryGetProperty("value", out var value) && value.ValueKind == JsonValueKind.Object)
                {
                    var elementType = Scalars.Named(type[..^2]) ?? throw new InvalidDataException($"{type} isn't an array to fill");
                    var element = Suite.ParseScalar(elementType, value.GetProperty("fill"));
                    return new FilledArray(elementType, element.Bits, value.GetProperty("length").GetInt32());
                }

                return new Described(Suite.ParseField(field));
        }
    }

    /// <summary>Sets the field, nesting <paramref name="repeated"/> for a vector of copies of an item</summary>
    public abstract void SetOn(TableBuilder builder, NestedTable? repeated);

    /// <summary>A string, or as many copies of a one-character string as a fill's length</summary>
    private static string FilledString(JsonElement value) =>
        value.ValueKind == JsonValueKind.String
            ? value.GetString()!
            : string.Concat(Enumerable.Repeat(value.GetProperty("fill").GetString()!, value.GetProperty("length").GetInt32()));
}

/// <summary>A valid case's field</summary>
public sealed record Described(Field Field) : RejectionField
{
    public override void SetOn(TableBuilder builder, NestedTable? repeated) => Build.Set(builder, Field);
}

/// <summary>An array of <see cref="Length"/> copies of an element of <see cref="Bits"/></summary>
public sealed record FilledArray(ScalarType Type, ulong Bits, int Length) : RejectionField
{
    public override void SetOn(TableBuilder builder, NestedTable? repeated) =>
        Scalars.SetArray(new BuilderTarget(builder), Type, Enumerable.Repeat(Bits, Length));
}

/// <summary>An array of structs as their bytes, with a size and an alignment that may be what no struct has</summary>
public sealed record RawStructArray(byte[] Bytes, int Size, int Alignment) : RejectionField
{
    public override void SetOn(TableBuilder builder, NestedTable? repeated) => builder.SetStructArray(Bytes, Size, Alignment);
}

/// <summary>A nested table, aligned to <see cref="Alignment"/> when it's given</summary>
public sealed record NestedRejection(RejectionItem Item, int? Alignment) : RejectionField
{
    public override void SetOn(TableBuilder builder, NestedTable? repeated)
    {
        if (Item.From == Source.Bytes)
        {
            builder.SetTable(Item.Table.Built().ToArray(), Alignment ?? TableBuilder.DefaultTableAlignment);
        }
        else if (Alignment is { } alignment)
        {
            builder.SetTable(Item.Table.Built(), alignment);
        }
        else
        {
            builder.SetTable(Item.Table.Built());
        }
    }
}

/// <summary>A vector of tables</summary>
public sealed record RejectionVector(IReadOnlyList<RejectionItem> Items) : RejectionField
{
    public override void SetOn(TableBuilder builder, NestedTable? repeated)
    {
        NestedTable[] items = [.. Items.Select(item => item.Nested())];
        builder.SetVector(items);
    }
}

/// <summary>A vector of <see cref="Count"/> copies of one item, which is built once</summary>
public sealed record RepeatedVector(RejectionItem Item, int Count) : RejectionField
{
    public override void SetOn(TableBuilder builder, NestedTable? repeated)
    {
        NestedTable[] items = [.. Enumerable.Repeat(repeated ?? throw new InvalidOperationException("No repeated item"), Count)];
        builder.SetVector(items);
    }
}
