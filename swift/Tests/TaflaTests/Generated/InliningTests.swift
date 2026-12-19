import GeneratedInlining
import Testing

@Test func writesFixedItemsInsideAnInlinedTable() throws {
    let entries = [EntryFields(value: 0), EntryFields(value: .max)]
    let empty = GroupFields(label: "a", entries: [], extra: nil)
    let group = GroupFields(label: "b", entries: entries, extra: [])
    let one = GroupFields(label: "c", entries: entries, extra: [EntryFields(value: 42)])
    let fields = GroupsFields(groups: [empty, group], one: one)

    let bytes = try fields.serialize()
    #expect(bytes == (try build(fields, layout: Groups.layout, version: nil)))

    try withSpan(of: bytes, atByteOffset: 1) { bytes throws in
        let message = Groups(bytes)
        #expect(try message.groups[0].entries.isEmpty)
        #expect(try message.groups[0].extra?.count == nil)
        #expect(try message.groups[1].entries[1].value == .max)
        #expect(try message.groups[1].extra?.count == 0)
        #expect(try message.one.entries[0].value == 0)
        #expect(try message.one.extra?[0].value == 42)
    }
}
