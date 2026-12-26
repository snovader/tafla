using System.Reflection;

namespace Tafla.Tests;

/// <summary>
/// The text of a <see cref="TableLayout"/> and an <see cref="OffsetType"/>, which the runtime writes
/// without .NET's formatting of enums, and which must stay what a record struct and an enum print
/// </summary>
public class TableLayoutTests
{
    [Theory]
    [InlineData(OffsetType.UInt32, false, null, "TableLayout { Sized = False, Version = , Versioned = False, OffsetType = UInt32, OffsetSize = 4, HeaderSize = 0 }")]
    [InlineData(OffsetType.UInt32, false, 1u, "TableLayout { Sized = False, Version = 1, Versioned = True, OffsetType = UInt32, OffsetSize = 4, HeaderSize = 4 }")]
    [InlineData(OffsetType.UInt32, true, null, "TableLayout { Sized = True, Version = , Versioned = False, OffsetType = UInt32, OffsetSize = 4, HeaderSize = 4 }")]
    [InlineData(OffsetType.UInt32, true, uint.MaxValue, "TableLayout { Sized = True, Version = 4294967295, Versioned = True, OffsetType = UInt32, OffsetSize = 4, HeaderSize = 8 }")]
    [InlineData(OffsetType.UInt16, false, null, "TableLayout { Sized = False, Version = , Versioned = False, OffsetType = UInt16, OffsetSize = 2, HeaderSize = 0 }")]
    [InlineData(OffsetType.UInt16, false, 0u, "TableLayout { Sized = False, Version = 0, Versioned = True, OffsetType = UInt16, OffsetSize = 2, HeaderSize = 2 }")]
    [InlineData(OffsetType.UInt16, true, null, "TableLayout { Sized = True, Version = , Versioned = False, OffsetType = UInt16, OffsetSize = 2, HeaderSize = 2 }")]
    [InlineData(OffsetType.UInt16, true, 1u, "TableLayout { Sized = True, Version = 1, Versioned = True, OffsetType = UInt16, OffsetSize = 2, HeaderSize = 4 }")]
    [InlineData(OffsetType.UInt8, false, null, "TableLayout { Sized = False, Version = , Versioned = False, OffsetType = UInt8, OffsetSize = 1, HeaderSize = 0 }")]
    [InlineData(OffsetType.UInt8, false, 1u, "TableLayout { Sized = False, Version = 1, Versioned = True, OffsetType = UInt8, OffsetSize = 1, HeaderSize = 1 }")]
    [InlineData(OffsetType.UInt8, true, null, "TableLayout { Sized = True, Version = , Versioned = False, OffsetType = UInt8, OffsetSize = 1, HeaderSize = 1 }")]
    [InlineData(OffsetType.UInt8, true, 0u, "TableLayout { Sized = True, Version = 0, Versioned = True, OffsetType = UInt8, OffsetSize = 1, HeaderSize = 2 }")]
    public void PrintsItsPropertiesAsARecordDoes(OffsetType offsetType, bool sized, uint? version, string text)
    {
        var layout = new TableLayout { Sized = sized, Version = version, OffsetType = offsetType };

        Assert.Equal(text, layout.ToString());
    }

    /// <summary>A property added to the layout is printed too, in the order that the properties are declared</summary>
    [Fact]
    public void PrintsEveryPublicProperty()
    {
        var layout = new TableLayout { Sized = true, Version = 1, OffsetType = OffsetType.UInt16 };
        var properties = typeof(TableLayout)
            .GetProperties(BindingFlags.Public | BindingFlags.Instance)
            .Select(property => $"{property.Name} = {property.GetValue(layout)}");

        Assert.Equal($"TableLayout {{ {string.Join(", ", properties)} }}", layout.ToString());
    }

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
