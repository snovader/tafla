// The operations that tafla-gen uses for layouts, version queries,
// aligned vectors, scratch storage and writes whose sizes follow from the
// schema. They can change with the generator. See the generated examples
// for their contracts.
export { messageLayout } from './layout.ts';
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
    getVectorItemReader,
    newTableReader,
    readVersion
} from './table-reader.ts';
export {
    addStringRun,
    addTableBytes,
    endTableWithOffsetType,
    finishTable,
    forwardWriter,
    newTableBytes,
    newTableSizer,
    reserveStringRun,
    reserveStructArray,
    reserveTableBytes,
    reserveTableVector,
    setItemEndAligned,
    setVectorAligned,
    stringScratchWriter,
    withStringScratch
} from './table-writer.ts';
export { arrayRoom, stringVectorRoom } from './table-room.ts';
export {
    copyScratchStrings,
    encodeScratchString,
    encodeScratchUtf8,
    holdsScratchStrings,
    takeStringScratch
} from './string-scratch.ts';
