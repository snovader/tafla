// The entry `tafla/generated`: what the code that tafla-gen generates for
// nested tables of another offset type than their parent's, and for aligned
// vectors of tables, calls, besides the classes and functions of `tafla`
// itself. Hand-written code can call
// them as that code does, and the generator's golden files show how.
export {
    fieldOffset8,
    fieldOffset16,
    fieldOffset32,
    getTableReader,
    getVectorItemBounds,
    getVectorItemBounds8,
    getVectorItemBounds16,
    getVectorItemBounds32,
    getVectorItemEnd,
    getVectorItemReader
} from './table-reader.ts';
export {
    endTableWithOffsetType,
    setItemEndAligned,
    setVectorAligned
} from './table-writer.ts';
