using System.Buffers;

namespace Tafla.Tests;

/// <summary>The examples of README.md, which document how a format writes and reads a table.</summary>
public class ExampleTests
{
    // A format's header, shared by its writer and its readers
    private static readonly TableLayout Layout = new() { Sized = true, Version = FormatVersion };

    private const uint FormatVersion = 1;

    [Fact]
    public void WritesAndReadsATableAsTheReadmeShows()
    {
        var series = new TableBuilder(2);
        series.SetUInt32Array([0, 86_400]); // copied when it's set
        series.SetFloat32Array([21.75f, 18.5f]);

        var builder = new TableBuilder(3, Layout);
        builder.SetFloat64(59.3293);
        builder.SetString("Europe/Stockholm");
        builder.SetTable(series); // copied into the table, aligned for its arrays
        byte[] bytes = builder.ToArray();

        var reader = new TableReader(bytes, Layout);
        if (reader.GetVersion() != FormatVersion)
        {
            throw DecodeException.UnsupportedVersion(reader.GetVersion(), FormatVersion);
        }

        double latitude = reader.GetFloat64(reader.RootOffset(0));
        string timeZone = reader.GetString(reader.RootOffset(1)); // a new string
        int table = reader.RootOffset(2);
        ReadOnlySpan<float> values = reader.GetFloat32Array(reader.FieldOffset(table, 1)); // in place

        Assert.Equal(59.3293, latitude);
        Assert.Equal("Europe/Stockholm", timeZone);
        Assert.Equal([21.75f, 18.5f], values.ToArray());
        Assert.Equal((uint)bytes.Length, reader.GetSize());
        Assert.Equal(bytes, Written());
    }

    [Fact]
    public void RecordsNestedTablesInPlaceAsTheReadmeShows()
    {
        var builder = new TableBuilder(3, Layout);
        builder.SetFloat64(59.3293);
        builder.SetString("Europe/Stockholm");
        builder.SetTable(2, static series =>
        {
            series.SetUInt32Array([0, 86_400]);
            series.SetFloat32Array([21.75f, 18.5f]);
        });
        byte[] bytes = builder.ToArray();

        (uint Time, float Value)[] readings = [(0, 21.75f), (86_400, 18.5f)];

        var list = new TableBuilder(1);
        list.SetVector(readings.Length, 2, readings, static (item, index, readings) =>
        {
            item.SetUInt32(readings[index].Time);
            item.SetFloat32(readings[index].Value);
        });

        // The bytes of the first example, whose series is a builder of its own
        Assert.Equal(Written(), bytes);

        var vector = new TableReader(list.ToArray()).GetVector(4);
        var read = new List<(uint, float)>();
        foreach (var item in vector.Items())
        {
            var reader = new TableReader(item);
            read.Add((reader.GetUInt32(reader.RootOffset(0)), reader.GetFloat32(reader.RootOffset(1))));
        }

        Assert.Equal(readings, read);
    }

    [Fact]
    public void EncodesATablesStringsOnceAsTheReadmeShows()
    {
        string timeZone = "Europe/Stockholm";
        string city = "Stockholm";

        var room = StringScratch.Room(timeZone, OffsetType.UInt32) + StringScratch.Room(city, OffsetType.UInt32);
        var strings = StringScratch.Rent(room); // at most StringScratch.MaxRoom
        var end = strings.Encode(0, timeZone, OffsetType.UInt32);
        end = strings.Encode(end, city, OffsetType.UInt32);

        var sizer = new TableSizer(3, Layout);
        sizer.AddFloat64();
        sizer.AddEncodedStrings(end);

        var writer = sizer.CreateWriter();
        writer.SetFloat64(0, 59.3293);
        writer.SetEncodedStrings(1, count: 2, strings.Encoded(0, end));
        strings.Return();
        byte[] encoded = writer.Bytes; // the bytes of SetString() for each string

        var builder = new TableBuilder(3, Layout);
        builder.SetFloat64(59.3293);
        builder.SetString(timeZone);
        builder.SetString(city);

        Assert.Equal(builder.ToArray(), encoded);
        Assert.Equal(city, new TableReader(encoded, Layout).GetString(new TableReader(encoded, Layout).RootOffset(2)));
    }

    [Fact]
    public void StartsANestedTableWithAnOffsetTypeOfItsOwnAsTheReadmeShows()
    {
        var city = new TableSizer(1, new TableLayout { OffsetType = OffsetType.UInt8 });
        city.AddString("Stockholm");

        var sizer = new TableSizer(2, Layout);
        sizer.AddFloat64();
        sizer.AddTable(1);
        sizer.AddTableBytes(1, city.GetByteLength()); // throws past 255 bytes

        var writer = sizer.CreateWriter();
        writer.SetFloat64(0, 59.3293);
        writer.SetTable(1, 1);
        var parent = writer.StartTable(1, OffsetType.UInt8);
        writer.SetString(0, "Stockholm");
        writer.EndTable(parent);
        byte[] written = writer.Bytes;

        var nested = new TableBuilder(1, new TableLayout { OffsetType = OffsetType.UInt8 });
        nested.SetString("Stockholm");
        var builder = new TableBuilder(2, Layout);
        builder.SetFloat64(59.3293);
        builder.SetTable(nested);

        Assert.Equal(builder.ToArray(), written);

        var reader = new TableReader(written, Layout);
        var table = new TableReader(written.AsSpan(reader.RootOffset(1)), new TableLayout { OffsetType = OffsetType.UInt8 });
        Assert.Equal("Stockholm", table.GetString(table.RootOffset(0)));
    }

    [Fact]
    public void WritesATableIntoABufferWriterAsTheReadmeShows()
    {
        string timeZone = "Europe/Stockholm";
        string city = "Stockholm";
        var bufferWriter = new ArrayBufferWriter<byte>();

        var room =
            8
            + 3 * sizeof(uint)
            + sizeof(double)
            + StringScratch.Room(timeZone, OffsetType.UInt32)
            + StringScratch.Room(city, OffsetType.UInt32);
        var table = BufferWriterTable.Get(bufferWriter, room); // at most BufferWriterTable.MaxRoom
        var writer = table.CreateWriter(3, Layout);
        writer.SetFloat64(0, 59.3293);
        writer.SetString(1, timeZone);
        writer.SetString(2, city);
        int length = table.Finish(writer, 3, Layout); // the buffer writer advanced past the table

        var builder = new TableBuilder(3, Layout);
        builder.SetFloat64(59.3293);
        builder.SetString(timeZone);
        builder.SetString(city);

        Assert.Equal(builder.ToArray(), bufferWriter.WrittenSpan.ToArray());
        Assert.Equal(bufferWriter.WrittenCount, length);
    }

    /// <summary>Writes the example's table with a sizer and a writer, as the README shows.</summary>
    private static byte[] Written()
    {
        var sizer = new TableSizer(3, Layout);
        sizer.AddFloat64();
        sizer.AddString("Europe/Stockholm");
        sizer.AddTable(4); // aligned for its arrays of 4-byte elements
        var nested = sizer.StartTable(2);
        sizer.AddUInt32Array(2);
        sizer.AddFloat32Array(2);
        sizer.EndTable(nested);

        var writer = sizer.CreateWriter();
        writer.SetFloat64(0, 59.3293);
        writer.SetString(1, "Europe/Stockholm");
        writer.SetTable(2, 4);
        var series = writer.StartTable(2);
        writer.SetUInt32Array(0, [0, 86_400]);
        writer.SetFloat32Array(1, [21.75f, 18.5f]);
        writer.EndTable(series);
        byte[] written = writer.Bytes; // the builder's bytes, of the table's length

        return written;
    }
}
