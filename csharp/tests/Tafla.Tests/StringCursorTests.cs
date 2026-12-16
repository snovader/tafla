namespace Tafla.Tests;

/// <summary>
/// A <see cref="StringCursor"/> whose writer's vectors aren't those that its sizer added, in the same
/// order, writes a wrong table, or throws, but reads and writes only within its scratch and the table.
/// Tables whose writer follows the sizer are tested through the code that tafla-gen generates, in
/// <c>Generated/NestedStringsTests</c>.
/// </summary>
public class StringCursorTests
{
    private static readonly string[] A = ["a"];
    private static readonly string[] X = ["x"];
    private static readonly string[] YZ = ["y", "z"];

    /// <summary>
    /// Two vectors of the same lengths, written in the other order: each is copied from where the
    /// other was encoded
    /// </summary>
    [Fact]
    public void VectorsWrittenInAnotherOrderThanAddedAreCopiedFromWhereTheOthersWereEncoded()
    {
        string[] first = ["ab", "c"];
        string[] second = ["de", "f"];

        var strings = StringCursor.Lazy();
        var sizer = new TableSizer(2);
        strings.AddStringVector(ref sizer, first);
        strings.AddStringVector(ref sizer, second);

        var writer = sizer.CreateWriter();
        strings.Rewind();
        strings.SetStringVector(ref writer, 0, second);
        strings.SetStringVector(ref writer, 1, first);
        strings.Return();

        var expected = new TableBuilder(2);
        expected.SetStringVector(first);
        expected.SetStringVector(second);
        Assert.Equal(expected.ToArray(), writer.Bytes);
    }

    /// <summary>
    /// A vector of more strings than the one that the cursor encoded at the end of its scratch, whose
    /// last end would lie past the scratch
    /// </summary>
    [Fact]
    public void AVectorWhoseEndsWouldLiePastTheScratchThrowsArgumentOutOfRangeException()
    {
        // A scratch of MaxRoom bytes, continued 4 bytes before its end, where an empty vector's count fits
        var scratch = StringScratch.Rent(StringScratch.MaxRoom);
        var strings = new StringCursor(scratch, StringScratch.MaxRoom - sizeof(uint));
        var sizer = new TableSizer(1);
        strings.AddStringVector(ref sizer, Array.Empty<string>());

        var writer = sizer.CreateWriter();
        strings.Rewind();
        try
        {
            strings.SetStringVector(ref writer, 0, A);
            Assert.Fail("The vector's end was read past the scratch");
        }
        catch (ArgumentOutOfRangeException)
        {
        }
        finally
        {
            strings.Return();
        }
    }

    /// <summary>
    /// A vector of more strings than the one that the cursor encoded, whose count and ends at its
    /// position give a length past the table: its first string and the next vector's count
    /// </summary>
    [Fact]
    public void AVectorWhoseLengthWouldEndPastTheTableThrowsBuildException()
    {
        var strings = StringCursor.Lazy();
        var sizer = new TableSizer(2);
        strings.AddStringVector(ref sizer, X);
        strings.AddStringVector(ref sizer, YZ);

        var writer = sizer.CreateWriter();
        strings.Rewind();
        try
        {
            // Its last end is read from the bytes of "x" and the next vector's count, 2: 0x278 bytes
            strings.SetStringVector(ref writer, 0, YZ);
            Assert.Fail("The vector was written past the table");
        }
        catch (BuildException error)
        {
            Assert.Equal(BuildErrorKind.NotAsSized, error.Kind);
        }
        finally
        {
            strings.Return();
        }
    }
}
