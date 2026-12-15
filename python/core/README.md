# tafla

Binary tables of scalars, strings and typed arrays, in tafla's format.
`TableBuilder` writes a table at its exact size, copying typed arrays in bulk,
and `TableReader` reads fields back by offset, with arrays as views of the
bytes. Every read checks that it stays within the bytes it was given.
`TableWriter` writes a table whose fields are known as it's written, as the
code that tafla-gen generates writes its tables, without recording them first
as `TableBuilder` does.

```pycon
>>> from array import array
>>> from tafla import TableReader, TableBuilder, TableLayout

>>> LAYOUT = TableLayout(sized=True, version=1)  # shared by writers and readers
>>> series = TableBuilder(2)
>>> series.set_uint32_array(array("I", [0, 86400]))  # copied as bytes
>>> series.set_float32_array([21.75, 18.5])  # a list is converted first

>>> builder = TableBuilder(3, LAYOUT)
>>> builder.set_float64(59.3293)
>>> builder.set_string("Europe/Stockholm")
>>> builder.set_table(series)  # written straight into the table
>>> data = builder.bytes()

>>> reader = TableReader(data, LAYOUT)
>>> reader.get_version()
1
>>> reader.get_string(reader.root_offset(1))
'Europe/Stockholm'
>>> table = reader.root_offset(2)
>>> reader.get_float32_array(reader.field_offset(table, 1)).tolist()
[21.75, 18.5]
```

The package's docstring, `help(tafla)`, has a longer example, with structs,
a vector of tables recorded in place and a vector of strings, and describes
the format and how each value converts to its field's type. The tests run both examples as
doctests.

The classes that the code that tafla-gen generates calls are native, written
in Rust, in the wheels for common platforms, which take about half the time
of the pure-Python ones. On other platforms, pip installs the pure-Python
wheel, which works the same way, with the same API. For the calls that
generated code makes, the two write the same bytes, read the same values and
raise the same exceptions, though their messages may differ. Setting
`TAFLA_PUREPYTHON=1` uses the pure-Python classes anywhere, and
`tafla.IMPLEMENTATION` says which are in use: `"native"` or `"python"`. The
docstring's Implementations section describes that contract and the few
ways in which they differ.

The native wheels are for CPython 3.14 and later, with or without the GIL,
on Linux x86_64 and aarch64 with glibc or musl, macOS x86_64 and arm64, and
Windows x64. Anywhere else, such as on Windows arm64, Linux on another
architecture, 32-bit systems, PyPy or GraalPy, pip installs the pure-Python
wheel without a word, so check `tafla.IMPLEMENTATION` where speed matters.
Native classes that are installed but fail to import warn with
`RuntimeWarning` before the pure-Python ones are used.

pip builds the source distribution only when told to, as with
`--no-binary`, and it needs Rust to build the native module. Without Rust,
build the pure-Python wheel from the same sources with uv_build, as the
[development README](https://github.com/snovader/tafla/tree/main/python#development)
shows.
[SPEC.md](https://github.com/snovader/tafla/blob/main/SPEC.md) specifies the
format, which tafla's TypeScript, Java and Rust runtimes read and write too.
