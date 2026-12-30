import type {
    DocumentInput,
    DocumentOutput,
    ListInput,
    RecordInput,
    SampleInput,
    SeriesListInput
} from '../workloads.ts';

export interface Workload<I, O> {
    serialize(input: I): Uint8Array;
    /** Reads every field, with columns as typed arrays */
    deserialize(bytes: Uint8Array): O;
}

export interface DocumentWorkload extends Workload<
    DocumentInput,
    DocumentOutput
> {
    /** Sums column `a` through the codec's own per-element accessor */
    sumA(bytes: Uint8Array): number;
    /**
     * Writes into bytes kept between calls, where the library can: the
     * start of `bytes`, which are long enough, or a buffer of its own that
     * it reuses, which leaves `bytes` alone. Returns the bytes that hold it.
     */
    serializeInto?: (input: DocumentInput, bytes: Uint8Array) => Uint8Array;
}

export interface SeriesWorkload extends Workload<
    SeriesListInput,
    SeriesListInput
> {
    /**
     * Reads the array of the last series alone, as the typed array that the
     * codec's getter returns, and sums its values
     */
    sumLast(bytes: Uint8Array): number;
    /** Reads the array of every series so, and sums the values of them all */
    sumEvery(bytes: Uint8Array): number;
}

/** One library's encoding of the workloads */
export interface Codec {
    name: string;
    record: Workload<RecordInput, RecordInput>;
    document: DocumentWorkload;
    list: Workload<ListInput, ListInput>;
    /**
     * The list in tables of narrower offsets than tafla's default, uint8
     * offsets in items of a table of uint16 offsets, which only the code
     * that tafla-gen generates from a schema writes
     */
    narrowList?: Workload<ListInput, ListInput>;
    /**
     * A vector of tables that each hold an array of float64s and a uint8,
     * whose items follow one another without padding, so that most of the
     * arrays lie unaligned and are read as copies. Like the vector with
     * narrow offsets, only tafla-gen's code writes it.
     */
    seriesList?: SeriesWorkload;
    /**
     * The same series in a vector that the schema declares `(aligned)`, whose
     * items are padded to 8, so that every array is read in place
     */
    alignedSeriesList?: SeriesWorkload;
    /** The list's items as an array of structs, in the library's encoding */
    structs: Workload<ListInput, ListInput>;
    sample: Workload<SampleInput, SampleInput>;
}
