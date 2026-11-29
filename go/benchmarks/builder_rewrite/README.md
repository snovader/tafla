# The builder rewrite's harness

Times main's `TableBuilder`, #216's and this branch's in the same processes,
interleaved with the comparison's harness, on the comparison's rows and on
shapes that it doesn't time: those of #216's reviews, and those of Rust's
#378. It's for the stacked PR's description, and is to be dropped before
merging.

`setup.sh` copies each runtime into a package of its own under
`builders/`, in a copy of `go/` in the output directory, and generates the
rows of `templates/` into it, so that every builder compiles alike:

- **main** and **main A/A**: main's runtime, at 630f0016, in two packages.
- **#216**: #216's, at 89e75d4f, which later commits changed only in
  comments.
- **buffer** and **buffer A/A**: this branch's, in two packages. The A/A
  twins are copies of their own, so that their difference shows code
  placement as well as noise.
- **buffer, copying builders**: this branch's before it kept nested
  builders' tables, at 0800a51b, which copies each into its parent when
  it's set.
- **buffer, 104-byte builder**: this branch's first builder that kept
  nested builders' tables, at cc464841, with their list and length within
  the builder, which made it 104 bytes rather than 80.
- **buffer, growing fourfold**: this branch's at 3e4ece0d, before it took
  the hybrid of Java's growth: new bytes start with room for 256 bytes, or
  64 a field, and grow fourfold below 64 KiB and twofold above. The growth
  variants below patch that growth, so they run from a checkout of
  3e4ece0d.
- **builders from one slice**: this branch's, on the rows of vectors of
  nested builders, with every builder in one slice of zero builders, which
  `Reset()` starts, rather than allocated by `NewTableBuilder()`, in
  `templates/slice_rows.go.tmpl`.
- **keeps from 0 B**, **64 B**, **256 B** and **1 KiB**: this branch's,
  keeping nested builders' tables from those lengths rather than 128 bytes.
- **keeps half-full buffers**, at 3a4cf775: keeping a nested builder's
  table only when its buffer has no more room past it than the table's
  length, which the branch does from the next commit on.
- **grows for fields left**: this branch's, with the growth of Java's #383:
  new bytes start with room for 128 bytes, and a field that doesn't fit
  makes room for the fields left in its table, each as long and padded, up
  to twice what the buffer needs or 64 KiB, growing it by at least half.
- **grows for fields left, twofold above 64 KiB**: as Java's, but growing
  the buffer twofold rather than by half once it holds 64 KiB, as this
  branch's grows.
- **buffer, bytes.Clone**: this branch's, copying each table out of the
  buffer, as Rust's `to_bytes()` does.
- **buffer, reused**: this branch's, with one builder that writes every root
  table into the bytes of the one before it, through `Reset()`.
- **co-allocated**: this branch's, with `NewTableBuilder()` allocating the
  builder with its first 256 bytes, in `templates/coalloc_api.go.tmpl`.
- **declared alignment**: the rows that nest tables in place, each through
  `SetTableFuncAligned()` with its fields' alignment.
- **begin/end**: the rows that nest tables in place, through the begin and
  end calls of `templates/beginend_api.go.tmpl` rather than functions, which
  keep the builder on its caller's stack.

Before timing, each builder's call must write main's bytes twice in a row.
Each builder's row is a loop of its own; every round runs each builder once,
in alternating order, after a garbage collection.

```sh
sh go/benchmarks/builder_rewrite/setup.sh <output directory>
<output directory>/builder-timing -check
<output directory>/builder-timing -rotate 3 > run-3.txt
```

Run it under the benchmark lock, in several processes, each with `-rotate`
set to another number, which rotates the builders' order, and compare the
medians over the processes of each builder's fastest round. Each row prints
`ROW`, its name, the builder, the fastest and median round's nanoseconds per
call, and the bytes and allocations per call, separated by tabs.
