import GeneratedInlining
import Testing

@Test func writesFixedItemsInsideAnInlinedTable() throws {
    let group = GroupFields(label: "a", entries: [EntryFields(value: 0), EntryFields(value: .max)])
    let empty = GroupFields(label: "b", entries: [])
    let fields = GroupsFields(groups: [empty, group], one: group)

    let bytes = try fields.serialize()
    #expect(bytes == (try build(fields, layout: Groups.layout, version: nil)))

    try withSpan(of: bytes, atByteOffset: 1) { bytes throws in
        let message = Groups(bytes)
        #expect(try message.groups[0].entries.isEmpty)
        #expect(try message.groups[1].entries[1].value == .max)
        #expect(try message.one.entries[0].value == 0)
    }
}
