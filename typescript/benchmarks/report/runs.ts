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
 * @throws {Error} If the file isn't a run of this schema, saying why.
 */
export async function readRun(path: string): Promise<Run> {
    const run: unknown = JSON.parse(await readFile(path, 'utf8'));
    checkRun(run, path);

    return run;
}

function checkRun(value: unknown, path: string): asserts value is Run {
    const problem = runProblem(value);
    if (problem != null) {
        throw new Error(
            `Expected ${path} to be a run of a benchmark suite, of schema ${RUN_SCHEMA}, but ${problem}`
        );
    }
}

/** What keeps the value from being a run, or undefined if it is one */
function runProblem(value: unknown): string | undefined {
    if (!isObject(value)) {
        return "it isn't an object";
    }

    const run = value as Partial<Run>;
    if (run.schema !== RUN_SCHEMA) {
        return `its schema is ${JSON.stringify(run.schema)}`;
    }

    const problem = metadataProblem(run);
    if (problem != null) {
        return problem;
    }

    const { options, groups } = run as Run;
    if (!Array.isArray(groups) || groups.length === 0) {
        return 'it has no groups';
    }
    for (const [i, group] of groups.entries()) {
        const problem = groupProblem(group, i, options.rounds);
        if (problem != null) {
            return problem;
        }
    }

    return undefined;
}

/** The first field of a run's metadata that isn't of its type */
function metadataProblem(run: Partial<Run>): string | undefined {
    const { runtime, options, load } = run;
    const checks: Array<[field: string, valid: boolean, expected: string]> = [
        ['suite', typeof run.suite === 'string', 'a string'],
        ['revision', typeof run.revision === 'string', 'a string'],
        ['build', typeof run.build === 'string', 'a string'],
        ['runtime', isObject(runtime), 'an object'],
        ['runtime.name', typeof runtime?.name === 'string', 'a string'],
        ['runtime.version', typeof runtime?.version === 'string', 'a string'],
        ['runtime.platform', typeof runtime?.platform === 'string', 'a string'],
        ['runtime.arch', typeof runtime?.arch === 'string', 'a string'],
        ['runtime.cpus', isCount(runtime?.cpus, 1), 'a positive integer'],
        ['options', isObject(options), 'an object'],
        ['options.rounds', isCount(options?.rounds, 1), 'a positive integer'],
        [
            'options.warmupRounds',
            isCount(options?.warmupRounds, 0),
            'an integer of 0 or more'
        ],
        [
            'options.sampleTime',
            isPositive(options?.sampleTime),
            'a positive number'
        ],
        [
            'options.tieringPasses',
            options?.tieringPasses === undefined ||
                isCount(options.tieringPasses, 0),
            'an integer of 0 or more, or missing'
        ],
        [
            'options.serverGC',
            options?.serverGC === undefined ||
                typeof options.serverGC === 'boolean',
            'a boolean, or missing'
        ],
        [
            'load',
            Array.isArray(load) &&
                load.length === 2 &&
                load.every(line => typeof line === 'string'),
            'two strings'
        ]
    ];

    const failed = checks.find(([, valid]) => !valid);
    return failed && `its ${failed[0]} isn't ${failed[2]}`;
}

/** What keeps the group from being a group of whole rotations */
function groupProblem(
    group: RunGroup,
    index: number,
    minimum: number
): string | undefined {
    if (!isObject(group)) {
        return `its groups[${index}] isn't an object`;
    }
    if (typeof group.name !== 'string') {
        return `its groups[${index}].name isn't a string`;
    }
    const of = `group "${group.name}"`;
    if (!Array.isArray(group.variants) || group.variants.length === 0) {
        return `${of} has no variants`;
    }

    for (const [i, variant] of group.variants.entries()) {
        const problem = variantProblem(variant, i, of);
        if (problem != null) {
            return problem;
        }
    }
    if (!group.variants.some(variant => variant.aa)) {
        return `${of} has no A/A copy`;
    }

    return rotationProblem(group, minimum);
}

/** The first field of a variant that isn't of its type */
function variantProblem(
    variant: RunVariant,
    index: number,
    group: string
): string | undefined {
    if (!isObject(variant)) {
        return `variant ${index} of ${group} isn't an object`;
    }
    if (typeof variant.name !== 'string') {
        return `the name of variant ${index} of ${group} isn't a string`;
    }

    const checks: Array<[field: string, valid: boolean, expected: string]> = [
        ['aa', typeof variant.aa === 'boolean', 'a boolean'],
        ['samples', Array.isArray(variant.samples), 'an array'],
        ['positions', Array.isArray(variant.positions), 'an array'],
        [
            'heapBytes',
            variant.heapBytes == null || Number.isFinite(variant.heapBytes),
            'a number or null'
        ],
        [
            'allocations',
            variant.allocations == null || Number.isFinite(variant.allocations),
            'a number or null'
        ]
    ];

    const failed = checks.find(([, valid]) => !valid);
    return (
        failed &&
        `the ${failed[0]} of variant "${variant.name}" of ${group} isn't ${failed[2]}`
    );
}

/**
 * Check the order before treating samples with the same index as a round:
 * every variant has the first's rounds, at least the run's, in whole
 * rotations, at the positions that benk's `rotation()` gives it.
 */
function rotationProblem(
    { name, variants }: RunGroup,
    minimum: number
): string | undefined {
    const of = `group "${name}"`;
    const rounds = variants[0].samples.length;
    if (rounds < minimum) {
        return `${of} has ${rounds} rounds, fewer than its options.rounds, ${minimum}`;
    }
    // A rotation needs at least one round per variant. Check this before
    // allocating the square of orders for a group with too few samples.
    if (rounds < variants.length) {
        return `${of} has ${rounds} rounds, fewer than its ${variants.length} variants`;
    }
    const unequal = variants.find(
        variant =>
            variant.samples.length !== rounds ||
            variant.positions.length !== rounds
    );
    if (unequal != null) {
        return `variant "${unequal.name}" of ${of} has ${unequal.samples.length} samples and ${unequal.positions.length} positions, for the first variant's ${rounds} rounds`;
    }

    const orders = rotation(variants.length);
    if (rounds % orders.length !== 0) {
        return `${of} has ${rounds} rounds, which aren't whole rotations of its ${orders.length} orders`;
    }
    for (const [i, variant] of variants.entries()) {
        const round = variant.positions.findIndex(
            (position, round) => orders[round % orders.length][position] !== i
        );
        if (round !== -1) {
            const expected = orders[round % orders.length].indexOf(i);
            return `variant "${variant.name}" of ${of} is at position ${variant.positions[round]} in round ${round}, where benk's rotation() puts it at ${expected}`;
        }
    }

    return undefined;
}

function isObject(value: unknown): value is object {
    return typeof value === 'object' && value != null;
}

/** Whether the value is an integer of the least or more */
function isCount(value: unknown, least: number): boolean {
    return Number.isSafeInteger(value) && (value as number) >= least;
}

function isPositive(value: unknown): boolean {
    return Number.isFinite(value) && (value as number) > 0;
}
