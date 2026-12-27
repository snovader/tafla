namespace Tafla.Tests;

/// <summary>
/// The names of the offset types, and the error of a value that isn't one, which the runtime writes
/// without .NET's formatting of enums
/// </summary>
public class TableLayoutTests
{
    [Theory]
    [InlineData(OffsetType.UInt8, "uint8")]
    [InlineData(OffsetType.UInt16, "uint16")]
    [InlineData(OffsetType.UInt32, "uint32")]
    [InlineData((OffsetType)3, "3")]
    [InlineData((OffsetType)255, "255")]
    public void NamesAnOffsetTypeAsTheSpecificationDoesAndAnotherValueByItsNumber(OffsetType offsetType, string name) =>
        Assert.Equal(name, offsetType.Name);

    [Fact]
    public void RejectsAnotherValueByItsNumber()
    {
        var exception = Assert.Throws<ArgumentOutOfRangeException>(() => new TableLayout { OffsetType = (OffsetType)3 });

        Assert.Equal((byte)3, exception.ActualValue);
        Assert.StartsWith("Not an offset type", exception.Message, StringComparison.Ordinal);
        Assert.EndsWith("Actual value was 3.", exception.Message, StringComparison.Ordinal);
    }
}
