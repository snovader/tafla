/**
 * The runs that a suite's harness writes as JSON, one a process, which the
 * reporter compares: each group's rounds, as benk's `RecordedGroup`, with
 * what the run was of
 */
import { readFile } from 'node:fs/promises';
import {
    rotation,
    type RecordedGroup,
    type RecordedVariant
} from '@snovader/benk';

/** The schema of a run, which a harness writes and the reporter checks */
export const RUN_SCHEMA = 2;

/** A variant's rounds, with the allocations that a call makes, where counted */
export interface RunVariant extends RecordedVariant {
    /** The allocations that a call makes, beside its bytes, or null */
    allocations?: number | null;
}

export interface RunGroup extends RecordedGroup {
    variants: RunVariant[];
}

/** A process's run of a suite, as a harness writes it */
export interface Run {
    schema: typeof RUN_SCHEMA;
    /** Empty where the harness ran without build information. */
    revision: string;
    build: string;
    /** The suite's name, such as `comparison` */
    suite: string;
    runtime: {
        /** The language's runtime, such as `Go` */
        name: string;
        version: string;
        platform: string;
        arch: string;
        cpus: number;
    };
    options: {
        /** The timed rounds that the run asked for, at least */
        rounds: number;
        warmupRounds: number;
        /** The time of one variant's round, in milliseconds */
        sampleTime: number;
        tieringPasses?: number;
        serverGC?: boolean;
    };
    /** The machine's load before the first group and after the last */
    load: [start: string, end: string];
    groups: RunGroup[];
}

/**
 * Reads a run from its JSON file. benk's `groupResultOf()` checks each
 * group's rounds, and this the rest.
 *
 * @throws {Error} If the file isn't a run of this schema.
 */
export async function readRun(path: string): Promise<Run> {
    const run: unknown = JSON.parse(await readFile(path, 'utf8'));

    if (!isRun(run)) {
        throw new Error(
            `Expected ${path} to be a run of a benchmark suite, of schema ${RUN_SCHEMA}`
        );
    }

    return run;
}

function isRun(value: unknown): value is Run {
    if (typeof value !== 'object' || value == null) {
        return false;
    }

    const run = value as Partial<Run>;
    const { runtime, options, load, groups } = run;

    return (
        run.schema === RUN_SCHEMA &&
        typeof run.suite === 'string' &&
        typeof run.revision === 'string' &&
        typeof run.build === 'string' &&
        runtime != null &&
        typeof runtime.name === 'string' &&
        typeof runtime.version === 'string' &&
        typeof runtime.platform === 'string' &&
        typeof runtime.arch === 'string' &&
        Number.isSafeInteger(runtime.cpus) &&
        runtime.cpus > 0 &&
        options != null &&
        Number.isSafeInteger(options.rounds) &&
        options.rounds > 0 &&
        Number.isSafeInteger(options.warmupRounds) &&
        options.warmupRounds >= 0 &&
        Number.isFinite(options.sampleTime) &&
        options.sampleTime > 0 &&
        (options.tieringPasses === undefined ||
            (Number.isSafeInteger(options.tieringPasses) &&
                options.tieringPasses >= 0)) &&
        (options.serverGC === undefined ||
            typeof options.serverGC === 'boolean') &&
        Array.isArray(load) &&
        load.length === 2 &&
        load.every(line => typeof line === 'string') &&
        Array.isArray(groups) &&
        groups.length > 0 &&
        groups.every(group => validGroup(group, options.rounds))
    );
}

function validGroup(group: RunGroup, minimum: number): boolean {
    return (
        group != null &&
        typeof group.name === 'string' &&
        Array.isArray(group.variants) &&
        group.variants.some(variant => variant?.aa) &&
        group.variants.every(
            variant =>
                variant != null &&
                typeof variant.name === 'string' &&
                typeof variant.aa === 'boolean' &&
                Array.isArray(variant.samples) &&
                Array.isArray(variant.positions) &&
                (variant.heapBytes == null ||
                    Number.isFinite(variant.heapBytes)) &&
                (variant.allocations == null ||
                    Number.isFinite(variant.allocations))
        ) &&
        hasWholeRotations(group, minimum)
    );
}

/** Check the order before treating samples with the same index as a round. */
function hasWholeRotations({ variants }: RunGroup, minimum: number): boolean {
    const rounds = variants[0].samples.length;
    if (
        rounds < minimum ||
        rounds < variants.length ||
        variants.some(
            variant =>
                variant.positions.length !== rounds ||
                variant.samples.length !== rounds
        )
    ) {
        return false;
    }
    const orders = rotation(variants.length);
    return (
        rounds % orders.length === 0 &&
        variants.every((variant, i) =>
            variant.positions.every(
                (position, round) =>
                    orders[round % orders.length][position] === i
            )
        )
    );
}
