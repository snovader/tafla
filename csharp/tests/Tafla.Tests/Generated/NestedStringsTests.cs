using System.Buffers;
using System.Runtime.ExceptionServices;
using CsCheck;
using Tafla.Tests.Tables;
using static Tafla.Tests.Generated.EncodedStringsTests;
using static Tafla.Tests.Generated.Values;

namespace Tafla.Tests.Generated;

/// <summary>
/// A generated message's <c>Serialize()</c> encodes its vectors of strings, its own and those of its
/// nested tables and vectors' items, into the thread's <see cref="StringScratch"/> with a
/// <see cref="StringCursor"/>, as it sizes the message, while the most that they take fits there, and
/// counts the first that doesn't and every vector after it. Either way it writes the bytes that
/// <see cref="TableBuilder"/> writes of the same fields, which <c>SerializeInto()</c> writes too,
/// after counting every string, and throws what that throws.
/// </summary>
public class NestedStringsTests
{
    /// <summary>The most room that the cursor's vectors have when the message has no strings of its own</summary>
    private const int MaxRoom = StringScratch.MaxRoom;

    private static readonly string[] Alias = ["alias"];
    private static readonly string[] Label = ["label"];

    private static readonly Gen<ReadOnlyMemory<string>> CodeUnitLists = ArraysOf(CodeUnits, 6);

    private static readonly Gen<AllTypes.EntryFields> Entries = Gen.Select(
        CodeUnits,
        CodeUnitLists,
        (key, aliases) => new AllTypes.EntryFields { Key = key, Aliases = aliases }
    );

    /// <summary>A vector of strings, a nested table of one, and a vector of tables of a string and a vector of strings, of any code units</summary>
    private static readonly Gen<AllTypes.StringVectorsFields> StringVectors = Gen.Select(
        UInt32s,
        CodeUnitLists,
        CodeUnitLists,
        ArraysOf(Entries, 4),
        (id, tags, labels, entries) => new AllTypes.StringVectorsFields
        {
            Id = id,
            Tags = tags,
            Labels = new() { Values = labels },
            Entries = entries,
        }
    );

    /// <summary>
    /// A page of strings of its own, one of them optional, before its own vector of strings, an
    /// optional one, a nested table's, those of tables in vectors' items, and a tree's, whose tables
    /// hold vectors of strings through a table declared after them, and through themselves
    /// </summary>
    private static readonly Gen<Cursor.PageFields> Pages = Gen.Select(
        Gen.Select(CodeUnits, Optional(CodeUnits), CodeUnitLists, OptionalValue(CodeUnitLists)),
        Gen.Select(CodeUnits, CodeUnitLists, (text, lines) => new Cursor.BodyFields { Text = text, Lines = lines }),
        ArraysOf(Shelves(), 4),
        OptionalValue(Trees(depth: 2)),
        (strings, body, shelves, tree) => new Cursor.PageFields
        {
            Title = strings.Item1,
            Subtitle = strings.Item2,
            Tags = strings.Item3,
            Notes = strings.Item4,
            Body = body,
            Shelves = shelves,
            Tree = tree,
        }
    );

    [Fact]
    public void VectorsOfStringsAndTablesOfStringsOfAnyCodeUnitsAreWrittenAsTableBuilderWritesThem() =>
        StringVectors.Check(fields =>
        {
            var expected = StringVectorsTests.Describe(fields).Bytes();

            Assert.Equal(expected, fields.Serialize());
            Assert.Equal(expected, SerializedInto(fields.SerializeInto));
        });

    /// <summary>
    /// <c>SerializeTo()</c> writes the vectors of strings of the message, its nested tables and its
    /// vectors' items straight into the buffer writer's memory, without a scratch, at any depth, as
    /// <c>SerializeInto()</c> writes them
    /// </summary>
    [Fact]
    public void VectorsOfStringsAtAnyDepthAreWrittenIntoABufferWriterAsIntoBytes() =>
        Gen.Select(StringVectors, Pages)
            .Check(sample =>
            {
                var (vectors, page) = sample;

                Assert.Equal(SerializedInto(vectors.SerializeInto), SerializedTo(vectors.SerializeTo));
                Assert.Equal(SerializedInto(page.SerializeInto), SerializedTo(page.SerializeTo));
            });

    /// <summary>A vector of strings in a message of uint16 offsets, whose count and ends are of 2 bytes</summary>
    [Fact]
    public void AVectorOfStringsOfUInt16OffsetsIsWrittenAsTableBuilderWritesIt() =>
        Gen.Select(CodeUnitLists, UInt8s)
            .Check(sample =>
            {
                var (names, count) = sample;
                var fields = new AllTypes.NarrowStringVectorsFields { Names = names, Count = count };
                var expected = StringVectorsTests.Describe(fields).Bytes();

                Assert.Equal(expected, fields.Serialize());
                Assert.Equal(expected, SerializedInto(fields.SerializeInto));
            });

    /// <summary>
    /// Vectors of strings whose room, 3 bytes a code unit, lies around what a scratch has left after
    /// two vectors before them, which are encoded when it fits and counted when it doesn't, and those
    /// whose UTF-8 does, which are counted, though their UTF-8 would fit
    /// </summary>
    [Theory]
    [InlineData('a')]
    [InlineData('é')]
    [InlineData('€')]
    [InlineData('\ud800')]
    public void VectorsOfStringsAroundAScratchsRoomAreWrittenAsWhenTheyAreCounted(char unit)
    {
        var bytes = Utf8Bytes(unit);
        string[] labels = [.. Enumerable.Range(0, 8).Select(index => new string(unit, index))];

        // The tag "first" and its count and end, and the labels' 28 code units, their count and 8 ends,
        // before the aliases: the entry's key is counted
        var before = 2 * sizeof(uint) + 5 + 9 * sizeof(uint) + 28 * bytes;
        foreach (var strings in new[] { 1, 4 })
        {
            var left = MaxRoom - before - (strings + 1) * sizeof(uint);
            foreach (var units in new[] { left / 3, left / bytes, left })
            {
                for (var total = units - 2; total <= units + 2; total++)
                {
                    var tags = Enumerable.Range(0, strings)
                        .Select(index => new string(unit, total / strings + (index < total % strings ? 1 : 0)))
                        .ToArray();
                    var fields = new AllTypes.StringVectorsFields
                    {
                        Id = 1,
                        Tags = new[] { "first" },
                        Labels = new() { Values = labels },
                        Entries = new[] { new AllTypes.EntryFields { Key = "key", Aliases = tags } },
                    };

                    var expected = StringVectorsTests.Describe(fields).Bytes();
                    Assert.Equal(expected, fields.Serialize());
                    Assert.Equal(expected, SerializedInto(fields.SerializeInto));
                }
            }
        }
    }

    /// <summary>
    /// A vector of tables whose vectors of strings take more than a scratch has: those before the first
    /// that doesn't fit are copied from the scratch, and the others are encoded into the table, after
    /// vectors of every length that lead to the first in a different item
    /// </summary>
    [Fact]
    public void TablesWhoseStringsOverflowAScratchAreWrittenAsTableBuilderWritesThem() =>
        Gen.Select(Gen.Int[1, 3_000], Gen.Int[0, 3], Gen.Char['a', 'ɏ'])
            .Sample(sample =>
            {
                var (length, extra, unit) = sample;
                var count = MaxRoom / (3 * length) + extra + 1;
                var entries = Enumerable.Range(0, Math.Min(count, 2_000))
                    .Select(index => new AllTypes.EntryFields
                    {
                        Key = "key",
                        Aliases = index % 5 == 0 ? Alias : new[] { new string(unit, length + index % 3) },
                    })
                    .ToArray();
                var fields = new AllTypes.StringVectorsFields
                {
                    Id = 2,
                    Tags = ReadOnlyMemory<string>.Empty,
                    Labels = new() { Values = Label },
                    Entries = entries,
                };

                Assert.Equal(StringVectorsTests.Describe(fields).Bytes(), fields.Serialize());
            }, iter: 40);

    /// <summary>
    /// On a thread of its own, which has no scratch yet, a message whose vectors of strings double a
    /// scratch several times keeps the vectors encoded before each doubling
    /// </summary>
    [Fact]
    public void VectorsEncodedBeforeTheScratchIsDoubledAreKept()
    {
        var vectors = new AllTypes.StringVectorsFields
        {
            Id = 3,
            Tags = new[] { new string('b', 700), new string('é', 900) },
            Labels = new() { Values = new[] { new string('c', 2_000) } },
            Entries = new[] { new AllTypes.EntryFields { Key = new string('d', 4_000), Aliases = new[] { new string('€', 3_000) } } },
        };

        Assert.Equal(StringVectorsTests.Describe(vectors).Bytes(), OnAThreadOfItsOwn(() => vectors.Serialize()));
    }

    /// <summary>
    /// A message of strings of its own and of vectors of strings at any depth, whose cursor continues
    /// the scratch after its own strings
    /// </summary>
    [Fact]
    public void AMessageOfItsOwnStringsAndVectorsOfStringsAtAnyDepthIsWrittenAsWhenItIsCounted() =>
        Pages.Check(fields => Assert.Equal(SerializedInto(fields.SerializeInto), fields.Serialize()));

    /// <summary>
    /// On a thread of its own, which has no scratch yet, a cursor that continues the scratch after a
    /// message's own strings doubles it several times, and keeps the vectors that it encoded before
    /// each doubling, while the message's own strings are copied from the scratch that it rented
    /// </summary>
    [Fact]
    public void ACursorKeepsItsVectorsWhenItDoublesTheScratchAfterAMessagesOwnStrings()
    {
        var fields = new Cursor.PageFields
        {
            Title = new string('€', 300),
            Subtitle = new string('a', 200),
            Tags = new[] { new string('b', 700), new string('é', 900) },
            Notes = new[] { "note" },
            Body = new() { Text = "text", Lines = new[] { new string('c', 2_000) } },
            Shelves = new[] { Shelf(new string('€', 3_000)), Shelf("short") },
            Tree = Tree(Tree(new string('d', 4_000)), Tree("leaf")),
        };

        Assert.Equal(SerializedInto(fields.SerializeInto), OnAThreadOfItsOwn(() => fields.Serialize()));
        Assert.Equal(SerializedInto(fields.SerializeInto), fields.Serialize());

        static Cursor.ShelfFields Shelf(string line) =>
            new() { Label = "label", Book = new() { Title = "title", Lines = new[] { line } } };
    }

    /// <summary>
    /// Messages of uint8 offsets, whose vectors' counts and ends are of one byte, with a string of their
    /// own and without, which are written as when they're counted, or are too long for their offset
    /// type, and rejected as when they're counted, though their vectors fit in a scratch
    /// </summary>
    [Fact]
    public void VectorsOfStringsOfUInt8OffsetsAreWrittenOrRejectedAsWhenTheyAreCounted()
    {
        Gen.Select(CodeUnits, ArraysOf(CodeUnits, 12), UInt8s)
            .Check(sample =>
            {
                var (name, tags, id) = sample;
                var tiny = new Cursor.TinyFields { Name = name, Tags = tags };
                var tinyTags = new Cursor.TinyTagsFields { Id = id, Tags = tags };

                WrittenOrRejectedAlike(tiny.SerializeInto, tiny.Serialize);
                WrittenOrRejectedAlike(tinyTags.SerializeInto, tinyTags.Serialize);
            });

        // Two tags of up to 100 code units of 3 bytes, which pass the 255 bytes of uint8 offsets on the way
        var rejected = new int[2];
        for (var units = 0; units <= 100; units++)
        {
            string[] tags = ["€", new string('€', units)];
            var tiny = new Cursor.TinyFields { Name = "name", Tags = tags };
            var tinyTags = new Cursor.TinyTagsFields { Id = 1, Tags = tags };

            rejected[0] += WrittenOrRejectedAlike(tiny.SerializeInto, tiny.Serialize) ? 0 : 1;
            rejected[1] += WrittenOrRejectedAlike(tinyTags.SerializeInto, tinyTags.Serialize) ? 0 : 1;
        }

        Assert.All(rejected, count => Assert.InRange(count, 1, 100));
    }

    private static readonly Gen<Cursor.NoteFields> Notes = Gen.Select(
        CodeUnits,
        ArraysOf(CodeUnits, 3),
        (text, words) => new Cursor.NoteFields { Text = text, Words = words }
    );

    private static readonly Gen<Cursor.SectionFields> Sections = Gen.Select(
        CodeUnits,
        Notes,
        CodeUnitLists,
        ArraysOf(Notes, 3),
        Optional(CodeUnits),
        (heading, note, lines, notes, footer) => new Cursor.SectionFields
        {
            Heading = heading,
            Note = note,
            Lines = lines,
            Notes = notes,
            Footer = footer,
        }
    );

    /// <summary>
    /// A report of uint32 offsets, whose sections have uint16 offsets and their notes uint8 offsets,
    /// as a field's table and as vectors' items, each with a string and a vector of strings of its own
    /// </summary>
    private static readonly Gen<Cursor.ReportFields> Reports = Gen.Select(
        CodeUnits,
        Sections,
        ArraysOf(Sections, 3),
        CodeUnitLists,
        (title, section, sections, tags) => new Cursor.ReportFields
        {
            Title = title,
            Section = section,
            Sections = sections,
            Tags = tags,
        }
    );

    private static readonly Layout Uint16 = Layout.Headerless(OffsetType.UInt16);
    private static readonly Layout Uint8 = Layout.Headerless(OffsetType.UInt8);

    private static Table Describe(Cursor.ReportFields report) =>
        new(
            GeneratedDescriptions.DefaultLayout,
            GeneratedDescriptions.Of(report.Title),
            new TableField(Describe(report.Section), null),
            new VectorField(new Seq<Nested>(report.Sections.ToArray().Select(Describe))),
            GeneratedDescriptions.Of(report.Tags.Span)
        );

    private static Nested Describe(Cursor.SectionFields section) =>
        new(
            Source.Builder,
            new Table(
                Uint16,
                GeneratedDescriptions.Of(section.Heading),
                new TableField(Describe(section.Note), null),
                GeneratedDescriptions.Of(section.Lines.Span),
                new VectorField(new Seq<Nested>(section.Notes.ToArray().Select(Describe))),
                section.Footer is null ? new Absent() : GeneratedDescriptions.Of(section.Footer)
            )
        );

    private static Nested Describe(Cursor.NoteFields note) =>
        new(Source.Builder, new Table(Uint8, GeneratedDescriptions.Of(note.Text), GeneratedDescriptions.Of(note.Words.Span)));

    /// <summary>The report that the generated reader reads, the items of its vectors through their enumerators</summary>
    private static Table ReadReport(ReadOnlySpan<byte> bytes)
    {
        var report = new Cursor.Report(bytes);
        var sections = new List<Nested>();
        foreach (var section in report.Sections)
        {
            sections.Add(Read(section));
        }

        return new Table(
            GeneratedDescriptions.DefaultLayout,
            GeneratedDescriptions.Of(report.Title),
            new TableField(Read(report.Section), null),
            new VectorField(sections),
            GeneratedDescriptions.Of(report.Tags)
        );
    }

    private static Nested Read(Cursor.Section section)
    {
        var notes = new List<Nested>();
        foreach (var note in section.Notes)
        {
            notes.Add(Read(note));
        }

        return new Nested(
            Source.Builder,
            new Table(
                Uint16,
                GeneratedDescriptions.Of(section.Heading),
                new TableField(Read(section.Note), null),
                GeneratedDescriptions.Of(section.Lines),
                new VectorField(notes),
                section.Footer is { } footer ? GeneratedDescriptions.Of(footer) : new Absent()
            )
        );
    }

    private static Nested Read(Cursor.Note note) =>
        new(Source.Builder, new Table(Uint8, GeneratedDescriptions.Of(note.Text), GeneratedDescriptions.Of(note.Words)));

    /// <summary>
    /// Tables of narrower offset types than their parents, three levels deep, hold their strings and
    /// their vectors of strings with counts and ends of their own offset type, whether the vectors
    /// are encoded into the scratch as the message is sized, counted, or written straight into a
    /// buffer writer's memory. The bytes are <see cref="TableBuilder"/>'s, and what the generated reader
    /// reads of them builds them again. A note
    /// that's too long for its uint8 offsets is rejected by each as by the builder.
    /// </summary>
    [Fact]
    public void TablesOfNarrowerOffsetTypesWriteTheirStringsAndVectorsOfStringsAsTableBuilderWritesThem() =>
        Reports.Check(fields =>
        {
            var described = Describe(fields);
            byte[] expected;
            try
            {
                expected = described.Bytes();
            }
            catch (BuildException error)
            {
                var rejected = AssertThrowsAlike<BuildException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
                Assert.Equal((error.Kind, error.OffsetType, error.Length), (rejected.Kind, rejected.OffsetType, rejected.Length));
                AssertThrowsAlike<BuildException>(() => fields.Serialize(), () => SerializedTo(fields.SerializeTo));
                return;
            }

            Assert.Equal(expected, fields.Serialize());
            Assert.Equal(expected, SerializedInto(fields.SerializeInto));
            Assert.Equal(expected, SerializedTo(fields.SerializeTo));

            // A lone surrogate reads back as U+FFFD, which is what it was written as
            Assert.Equal(expected, ReadReport(expected).Bytes());
        });

    /// <summary>
    /// A note's two offsets, its text's count, and its words' count and one end take 5 bytes, so
    /// words of 250 bytes make it 255 bytes, the most that its uint8 offsets address, in a section
    /// and a report that are longer. A byte more is rejected for the note's offset type, however
    /// the report is written: with its vectors of strings encoded on a thread whose scratch is new,
    /// counted, and into a buffer writer.
    /// </summary>
    [Theory]
    [InlineData('a', 250, 255)]
    [InlineData('a', 251, 256)]
    [InlineData('\u00e9', 125, 255)]
    [InlineData('\u20ac', 84, 257)]
    public void ANoteOfStringsIsLimitedByItsOwnOffsetTypeInWiderTables(char unit, int units, int length)
    {
        var note = new Cursor.NoteFields { Text = "", Words = new[] { new string(unit, units) } };
        var small = new Cursor.NoteFields { Text = "text", Words = new[] { "word" } };
        var section = new Cursor.SectionFields { Heading = "heading", Note = note, Lines = new[] { "line" }, Notes = new[] { small, note } };
        var fields = new Cursor.ReportFields { Title = "title", Section = section, Sections = new[] { section }, Tags = new[] { "tag" } };
        var described = Describe(fields);

        if (length <= byte.MaxValue)
        {
            var expected = described.Bytes();
            Assert.Equal(expected, OnAThreadOfItsOwn(() => fields.Serialize()));
            Assert.Equal(expected, fields.Serialize());
            Assert.Equal(expected, SerializedInto(fields.SerializeInto));
            Assert.Equal(expected, SerializedTo(fields.SerializeTo));
            Assert.Equal(described, ReadReport(expected));
            return;
        }

        var error = Assert.Throws<BuildException>(() => described.Bytes());
        Assert.Equal((BuildErrorKind.TooLong, OffsetType.UInt8, (long)length), (error.Kind, error.OffsetType, error.Length));
        foreach (var write in new Action[]
        {
            () => OnAThreadOfItsOwn(() => fields.Serialize()),
            () => fields.Serialize(),
            () => SerializedInto(fields.SerializeInto),
            () => SerializedTo(fields.SerializeTo),
        })
        {
            var rejected = Assert.Throws<BuildException>(write);
            Assert.Equal((error.Kind, error.OffsetType, error.Length), (rejected.Kind, rejected.OffsetType, rejected.Length));
        }
    }

    /// <summary>
    /// A message that's too long for its offset type, which throws once its cursor has rented the
    /// thread's scratch and encoded a vector there, and doesn't return it, leaves the next messages
    /// on the thread their strings, on a thread of its own and on this one
    /// </summary>
    [Fact]
    public void AMessageRejectedAfterRentingTheScratchLeavesTheNextMessagesTheirStrings()
    {
        string[] tags = [.. Enumerable.Range(0, 40).Select(index => new string('€', 1 + index % 3))];
        var tooLong = new Cursor.TinyFields { Name = "name", Tags = tags };
        var tooLongTags = new Cursor.TinyTagsFields { Id = 1, Tags = tags };
        var tiny = new Cursor.TinyFields { Name = "name", Tags = new[] { "a", "€" } };
        var tinyTags = new Cursor.TinyTagsFields { Id = 2, Tags = new[] { "b", "é" } };
        var page = new Cursor.PageFields
        {
            Title = "title",
            Tags = new[] { "tag" },
            Body = new() { Text = "text", Lines = new[] { "line" } },
            Shelves = ReadOnlyMemory<Cursor.ShelfFields>.Empty,
        };
        byte[][] expected = [SerializedInto(tiny.SerializeInto), SerializedInto(tinyTags.SerializeInto), SerializedInto(page.SerializeInto)];

        Assert.Equal(expected, OnAThreadOfItsOwn(WriteAfterRejected));
        Assert.Equal(expected, WriteAfterRejected());

        byte[][] WriteAfterRejected()
        {
            Assert.Throws<BuildException>(() => tooLong.Serialize());
            var first = tiny.Serialize();
            Assert.Throws<BuildException>(() => tooLongTags.Serialize());
            var second = tinyTags.Serialize();
            Assert.Throws<BuildException>(() => tooLong.Serialize());
            return [first, second, page.Serialize()];
        }
    }

    /// <summary>
    /// Names of the most code units of 3 bytes that a table of uint16 offsets holds, 21,842 in one name
    /// and 21,840 in three, and one more, which make it too long, as when they're counted, though their
    /// room fits in a scratch and they're encoded there, and names of 30,000, which are counted
    /// </summary>
    [Theory]
    [InlineData(1, 21_842, false)]
    [InlineData(1, 21_843, true)]
    [InlineData(3, 21_840, false)]
    [InlineData(3, 21_841, true)]
    [InlineData(2, 30_000, true)]
    public void AVectorTooLongForUInt16OffsetsIsRejectedAsWhenItIsCounted(int strings, int units, bool tooLong)
    {
        var names = Enumerable.Range(0, strings)
            .Select(index => new string('€', units / strings + (index < units % strings ? 1 : 0)))
            .ToArray();
        var fields = new AllTypes.NarrowStringVectorsFields { Names = names, Count = 1 };
        if (!tooLong)
        {
            Assert.Equal(SerializedInto(fields.SerializeInto), fields.Serialize());
            return;
        }

        var error = AssertThrowsAlike<BuildException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
        Assert.Equal((BuildErrorKind.TooLong, OffsetType.UInt16), (error.Kind, error.OffsetType));
    }

    [Fact]
    public void ANullStringThrowsArgumentNullExceptionAsWhenItIsCounted()
    {
        AllTypes.StringVectorsFields[] messages =
        [
            Vectors(tags: ["a", null!], labels: [], key: "key"),
            Vectors(tags: [], labels: [null!], key: "key"),
            Vectors(tags: [], labels: [], key: null!),
        ];

        foreach (var fields in messages)
        {
            AssertThrowsAlike<ArgumentNullException>(() => SerializedInto(fields.SerializeInto), () => fields.Serialize());
            Assert.Equal(StringVectorsTests.Describe(Vectors(["a"], [], "key")).Bytes(), Vectors(["a"], [], "key").Serialize());
        }

        static AllTypes.StringVectorsFields Vectors(string[] tags, string[] labels, string key) => new()
        {
            Id = 4,
            Tags = tags,
            Labels = new() { Values = labels },
            Entries = new[] { new AllTypes.EntryFields { Key = key, Aliases = ReadOnlyMemory<string>.Empty } },
        };
    }

    /// <summary>
    /// A message whose tags' memory writes another message each time its span is taken, as the sizer
    /// adds them and as the writer writes them, between the strings that the cursor encodes and those
    /// that it copies: each message holds its own strings
    /// </summary>
    [Fact]
    public void AMessageWrittenWhileAnotherIsBeingWrittenLeavesItsStrings() =>
        Gen.Select(StringVectors, StringVectors)
            .Check(sample =>
            {
                var (outer, inner) = sample;
                var innerWrites = new List<byte[]>();
                var tags = outer.Tags.ToArray();
                var writing = new WritingMemory<string>(tags, () => innerWrites.Add(inner.Serialize()));

                var expected = StringVectorsTests.Describe(outer).Bytes();
                Assert.Equal(expected, (outer with { Tags = writing.Memory }).Serialize());

                var innerExpected = StringVectorsTests.Describe(inner).Bytes();
                Assert.NotEmpty(innerWrites);
                Assert.All(innerWrites, written => Assert.Equal(innerExpected, written));
                Assert.Equal(innerExpected, inner.Serialize());
            });

    /// <summary>Each thread encodes its strings into a scratch of its own</summary>
    [Fact]
    public void MessagesWrittenOnTwoThreadsAtOnceHoldTheirOwnStrings()
    {
        const int Rounds = 5_000;
        AllTypes.StringVectorsFields[] fields =
        [
            new()
            {
                Id = 1,
                Tags = new[] { new string('a', 40), new string('€', 90) },
                Labels = new() { Values = new[] { "one" } },
                Entries = new[] { new AllTypes.EntryFields { Key = new string('é', 70), Aliases = new[] { "x" } } },
            },
            new()
            {
                Id = 2,
                Tags = new[] { new string('b', 30) },
                Labels = new() { Values = new[] { new string('c', 300), "two" } },
                Entries = new[] { new AllTypes.EntryFields { Key = "key", Aliases = new[] { new string('d', 50), "y" } } },
            },
        ];
        var expected = fields.Select(value => StringVectorsTests.Describe(value).Bytes()).ToArray();

        AssertConcurrentWrites(fields, expected, Rounds, static value => value.Serialize());
    }

    /// <summary>
    /// Returns what <paramref name="write"/> returns on a new thread, which has no scratch yet, and
    /// throws what it throws there
    /// </summary>
    private static T OnAThreadOfItsOwn<T>(Func<T> write)
    {
        T? written = default;
        ExceptionDispatchInfo? error = null;
        var thread = new Thread(() =>
        {
            try
            {
                written = write();
            }
            catch (Exception exception)
            {
                error = ExceptionDispatchInfo.Capture(exception);
            }
        });
        thread.Start();
        thread.Join();

        error?.Throw();
        return written!;
    }

    /// <summary>Returns what <paramref name="serializeTo"/> writes into a new buffer writer, which it advanced by its length</summary>
    private static byte[] SerializedTo(Func<IBufferWriter<byte>, int> serializeTo)
    {
        var bufferWriter = new ArrayBufferWriter<byte>();
        var length = serializeTo(bufferWriter);
        Assert.Equal(length, bufferWriter.WrittenCount);

        return bufferWriter.WrittenSpan.ToArray();
    }

    /// <summary>
    /// Checks that <paramref name="serialize"/> writes what <paramref name="serializeInto"/> writes,
    /// or throws the <see cref="BuildException"/> that it throws, and returns whether they wrote it
    /// </summary>
    private static bool WrittenOrRejectedAlike(Func<byte[], int> serializeInto, Func<byte[]> serialize)
    {
        byte[] expected;
        try
        {
            expected = SerializedInto(serializeInto);
        }
        catch (BuildException)
        {
            AssertThrowsAlike<BuildException>(() => SerializedInto(serializeInto), () => serialize());
            return false;
        }

        Assert.Equal(expected, serialize());
        return true;
    }

    /// <summary>Shelves of a book whose optional lines are null as often as not</summary>
    private static Gen<Cursor.ShelfFields> Shelves() =>
        Gen.Select(
            CodeUnits,
            CodeUnits,
            OptionalValue(CodeUnitLists),
            (label, title, lines) => new Cursor.ShelfFields { Label = label, Book = new() { Title = title, Lines = lines } }
        );

    /// <summary>Trees of up to <paramref name="depth"/> levels of children below their root</summary>
    private static Gen<Cursor.TreeFields> Trees(int depth) =>
        depth == 0
            ? CodeUnitLists.Select(words => new Cursor.TreeFields
            {
                Children = ReadOnlyMemory<Cursor.TreeFields>.Empty,
                Leaf = new() { Words = words },
            })
            : Gen.Select(
                ArraysOf(Trees(depth - 1), 3),
                CodeUnitLists,
                (children, words) => new Cursor.TreeFields { Children = children, Leaf = new() { Words = words } }
            );

    /// <summary>A tree of one word in its leaf, and of <paramref name="children"/></summary>
    private static Cursor.TreeFields Tree(string word, params Cursor.TreeFields[] children) =>
        new() { Children = children, Leaf = new() { Words = new[] { word } } };

    /// <summary>A tree of an empty leaf, and of <paramref name="children"/></summary>
    private static Cursor.TreeFields Tree(params Cursor.TreeFields[] children) =>
        new() { Children = children, Leaf = new() { Words = ReadOnlyMemory<string>.Empty } };

    /// <summary>A string of <paramref name="values"/>, or null as often as not</summary>
    private static Gen<string?> Optional(Gen<string> values) =>
        Gen.Select(Gen.Bool, values, (present, value) => present ? value : null);

    /// <summary>A value of <paramref name="values"/>, or null as often as not</summary>
    private static Gen<T?> OptionalValue<T>(Gen<T> values)
        where T : struct => Gen.Select(Gen.Bool, values, (present, value) => present ? value : (T?)null);

    /// <summary>The bytes of <paramref name="unit"/>'s UTF-8, of U+FFFD for a lone surrogate</summary>
    private static int Utf8Bytes(char unit) => unit < 0x80 ? 1 : unit < 0x800 ? 2 : 3;

    /// <summary>Memory of <paramref name="values"/> that calls <paramref name="write"/> each time its span is taken</summary>
    private sealed class WritingMemory<T>(T[] values, Action write) : MemoryManager<T>
    {
        public override Memory<T> Memory => CreateMemory(values.Length);

        public override Span<T> GetSpan()
        {
            write();
            return values;
        }

        public override MemoryHandle Pin(int elementIndex = 0) => throw new NotSupportedException();

        public override void Unpin() { }

        protected override void Dispose(bool disposing) { }
    }
}
