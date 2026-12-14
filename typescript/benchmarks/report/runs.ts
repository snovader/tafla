/**
 * The runs that a suite's harness writes as JSON, one a process, which the
 * reporter compares: each group's rounds, as benk's `RecordedGroup`, with
 * what the run was of
 */
import { readFile } from 'node:fs/promises';
import type { RecordedGroup, RecordedVariant } from '@snovader/benk';

/** The schema of a run, which a harness writes and the reporter checks */
export const RUN_SCHEMA = 1;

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
    return (
        run.schema === RUN_SCHEMA &&
        typeof run.suite === 'string' &&
        typeof run.runtime === 'object' &&
        typeof run.options === 'object' &&
        Array.isArray(run.load) &&
        Array.isArray(run.groups)
    );
}
