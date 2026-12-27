// Writes and reads a table with the package, compiled just in time by dotnet run and ahead of time
// by dotnet publish, as scripts/test-package.sh runs it. The script then checks that tafla links none
// of .NET's formatting of enums into it, so this does nothing that links it without tafla, such as
// opening a file, awaiting in Main or formatting an enum.

using System.Buffers;
using System.Buffers.Binary;
using System.Runtime;
using Tafla;

// uint32, the default, which only the run knows, so that Native AOT also compiles what the runtime
// does with a value that isn't an offset type
var offsetType = (OffsetType)args.Length;
var layout = new TableLayout { Sized = true, OffsetType = offsetType };

var series = new TableBuilder(2);
series.SetString("installed");
series.SetFloat32Array([21.75f, 18.5f]);

var builder = new TableBuilder(1, layout);
builder.SetTable(series);
byte[] bytes = builder.ToArray();

var reader = new TableReader(bytes, layout);
int table = reader.RootOffset(0);
string name = reader.GetString(reader.FieldOffset(table, 0));
float[] values = reader.GetFloat32Array(reader.FieldOffset(table, 1)).ToArray();

if (name != "installed" || values is not [21.75f, 18.5f])
{
    Console.Error.WriteLine($"Read back \"{name}\" and [{string.Join(", ", values)}]");
    return 1;
}

// Bytes cut short fail with the package's decode error
try
{
    var truncated = new TableReader(bytes.AsSpan(0, bytes.Length - 1), layout);
    truncated.GetFloat32Array(truncated.FieldOffset(truncated.RootOffset(0), 1));
    Console.Error.WriteLine("Read an array past the end of the bytes");
    return 1;
}
catch (DecodeException exception) when (exception.Kind == DecodeErrorKind.OutOfRange)
{
}

// A table written into a buffer writer's memory, as tafla-gen's code writes a message: the header,
// which Finish() writes, a field's offset, and the field, a string
var buffer = new ArrayBufferWriter<byte>();
var streamed = BufferWriterTable.Get(buffer, 8 + StringScratch.Room(name, offsetType));
BinaryPrimitives.WriteInt32LittleEndian(streamed.Bytes[4..], 8);
streamed.Finish(1, layout, streamed.Encode(8, name, offsetType));

var streamedReader = new TableReader(buffer.WrittenSpan, layout);
if (streamedReader.GetString(streamedReader.RootOffset(0)) != name)
{
    Console.Error.WriteLine("Read back another string from the buffer writer");
    return 1;
}

// Native AOT compiles no method at run time
string compiled = JitInfo.GetCompiledMethodCount() > 0 ? "just in time" : "ahead of time";
Console.WriteLine($"Tafla wrote and read a table, compiled {compiled}");
return 0;
