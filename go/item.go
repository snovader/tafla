package tafla

// Item is a table that a [TableBuilder] records in place, as one of its
// fields with [TableBuilder.SetTableFunc] or as each item of a vector with
// [TableBuilder.SetVectorFunc], which give it to the function that sets its
// fields. Its setters are the builder's own, which it embeds, and record each
// field straight among the builder's fields, so the table needs no builder of
// its own. The fields are set in order, and counted against the table's own
// number of fields and its own length, as a builder of it would count them.
// It has no [TableBuilder.Bytes], and isn't a [NestedTable], so the function
// can't write the table or nest it.
//
// An Item is valid only while that function runs, and the builder itself
// mustn't be used within it.
type Item struct {
	*tableFields
}
