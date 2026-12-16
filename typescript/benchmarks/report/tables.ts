/**
 * The Markdown tables of a suite's runs in one or more processes: each
 * variant's time, its ratio to its group's first variant, the ratio's range
 * over the processes, or its interval in one, and what a call allocates.
 * benk compares the rounds of each process, as it compares its own, and
 * gives each ratio's median and range over the processes.
 */
import { isDeepStrictEqual } from 'node:util';
import {
    formatBytes,
    formatRatio,
    formatTime,
    groupResultOf,
    groupsAcrossProcesses,
    type GroupAcrossProcesses,
    type GroupResult,
    type Lead,
    type VariantAcrossProcesses,
    type VariantResult
} from '@snovader/benk';
import type { Run } from './runs.ts';

/** The column of every group's A/A copy, whatever its first variant */
const AA_COLUMN = Symbol('A/A');
type Column = string | typeof AA_COLUMN;

/** A group's results in every process, and its ratios across them */
interface Compared {
    /** The group's result in each process, in the processes' order */
    processes: GroupResult[];
    across: GroupAcrossProcesses;
    allocations: Array<number | null>;
    bytes: Array<number | null>;
}

/**
 * The lines of a suite's report: what was run, then a table of times and
 * ratios, a table of the ratios' ranges or intervals, a table of bytes, for
 * each run of groups with the same variants, and the notes
 *
 * @throws {Error} If the runs aren't of the same suite and groups, or a
 * group's rounds aren't a group's, as `groupResultOf()` checks them.
 */
export function reportLines(runs: Run[], lead: Lead = 'median'): string[] {
    const compared = compare(runs, lead);

    const lines = describe(runs);
    for (const table of tablesOf(compared, runs.length, lead)) {
        lines.push('', ...table);
    }
    lines.push(...notesOf(compared));

    return lines;
}

function compare(runs: Run[], lead: Lead): Compared[] {
    const [first] = runs;
    for (const [i, run] of runs.entries()) {
        for (const key of [
            'suite',
            'revision',
            'build',
            'runtime',
            'options'
        ] as const) {
            if (!isDeepStrictEqual(run[key], first[key])) {
                throw new Error(
                    `Process ${i + 1} has different ${key} metadata`
                );
            }
        }
    }

    const processes = runs.map(run =>
        run.groups.map(group => groupResultOf({ ...group, lead }))
    );
    const across = groupsAcrossProcesses(processes);

    return across.map((group, i) => ({
        processes: processes.map(groups => groups[i]),
        across: group,
        allocations: group.variants.map((_, j) =>
            medianCount(runs.map(run => run.groups[i].variants[j].allocations))
        ),
        bytes: group.variants.map((_, j) =>
            medianCount(runs.map(run => run.groups[i].variants[j].heapBytes))
        )
    }));
}

function medianCount(values: Array<number | null | undefined>): number | null {
    return values.every(value => value != null) ? median(values) : null;
}

/** The run's runtime, method and load, as the lines before the tables */
function describe(runs: Run[]): string[] {
    const [{ suite, runtime, options, revision, build }] = runs;
    const count =
        runs.length === 1 ? 'one process' : `${runs.length} processes`;

    return [
        `The ${suite} suite in ${runtime.name} ${runtime.version}, ${runtime.platform}/${runtime.arch}, ${runtime.cpus} CPUs, in ${count}.`,
        ...(revision ? [`Revision ${revision}.`] : []),
        ...(build ? [`Build ${build}.`] : []),
        `Each group ran at least ${options.rounds} rounds of ${options.sampleTime} ms per variant, after ${options.warmupRounds} warm-up rounds, in an order that rotates each variant through each position.`,
        '',
        ...runs.map(
            ({ load }, i) =>
                `- Process ${i + 1}: ${load[0]}, and then ${load[1]}`
        )
    ];
}

/** A table's columns, and the groups whose variants it shows */
interface Section {
    columns: Column[];
    groups: Compared[];
}

/**
 * The tables of the groups, one for each first variant, which every ratio of
 * a table compares with, so that a suite's groups of other variants, as of
 * reading items by hand, get tables of their own. A table's columns are
 * every variant of its groups, in the order that they first come, and a
 * group that lacks one leaves its cell empty.
 */
function tablesOf(
    compared: Compared[],
    processes: number,
    lead: Lead
): string[][] {
    const sections = new Map<string, Section>();
    for (const group of compared) {
        const reference = group.across.variants[0].name;
        const section = sections.get(reference) ?? { columns: [], groups: [] };
        for (const variant of group.across.variants) {
            const column = columnOf(variant);
            if (!section.columns.includes(column)) {
                section.columns.push(column);
            }
        }
        section.groups.push(group);
        sections.set(reference, section);
    }

    const tables: string[][] = [];
    for (const section of sections.values()) {
        tables.push(
            timesTable(section, processes, lead),
            spreadTable(section, processes)
        );
        if (
            section.groups.some(group =>
                group.bytes.some(value => value != null)
            )
        ) {
            tables.push(bytesTable(section));
        }
    }
    return tables;
}

/** A group's cells in a table's columns, from the cells of its variants */
function cellsIn(
    columns: Column[],
    group: Compared,
    cells: string[],
    from = 0
): string[] {
    const byColumn = new Map(
        group.across.variants.map((variant, i) => [columnOf(variant), cells[i]])
    );

    return columns.slice(from).map(column => byColumn.get(column) ?? '');
}

function columnOf({ name, role }: { name: string; role: string }): Column {
    return role === 'aa' ? AA_COLUMN : name;
}

/** Choose the control's label from all columns, even in tables that omit the reference. */
function labels(columns: Column[]): string[] {
    let control = 'A/A';
    for (let i = 1; columns.includes(control); i++) {
        control = i === 1 ? 'A/A (control)' : `A/A (control ${i})`;
    }

    return columns.map(column => (column === AA_COLUMN ? control : column));
}

/**
 * Each variant's time by the report's lead, which every group shares, the
 * median of the processes', and its ratio to the first variant's: the
 * median of the processes' ratios, or both ratios in process order with two
 */
function timesTable(
    { columns, groups }: Section,
    processes: number,
    lead: Lead
): string[] {
    const names = labels(columns);
    const ratio =
        processes >= 3
            ? `the median of the ${processes} processes' ratios`
            : processes === 2
              ? 'both ratios in process order'
              : "the process's";

    return [
        `Time per call of each variant's ${lead} round, the median over the processes, and its ratio to ${possessive(names[0])}, ${ratio}:`,
        '',
        ...markdown(
            ['Benchmark', ...names],
            groups.map(group => [
                group.across.name,
                ...cellsIn(
                    columns,
                    group,
                    group.across.variants.map((variant, i) =>
                        timeCell(group, i, variant)
                    )
                )
            ])
        )
    ];
}

function timeCell(
    group: Compared,
    index: number,
    variant: VariantAcrossProcesses
): string {
    const times = group.processes.map(process =>
        leadTime(process.variants[index], group.across.lead)
    );
    const time = formatTime(median(times));

    if (index === 0) {
        return time;
    }
    const ratios =
        variant.ratios.length <= 2
            ? variant.ratios.map(ratioText).join(', ')
            : ratioText(variant.median);
    return `${time} (${ratios})`;
}

function leadTime({ summary }: VariantResult, lead: Lead): number {
    return lead === 'fastest' ? summary.fastest : summary.median;
}

/**
 * Each ratio's range over the processes, or the interval for the median paired ratio
 */
function spreadTable(
    { columns, groups }: Section,
    processes: number
): string[] {
    const heading =
        processes === 1
            ? '95% intervals for the median of paired per-round ratios, even when comparing fastest rounds:'
            : `The range of each ratio over the ${processes} processes:`;

    return [
        heading,
        '',
        ...markdown(
            ['Benchmark', ...labels(columns).slice(1)],
            groups.map(group => [
                group.across.name,
                ...cellsIn(
                    columns,
                    group,
                    group.across.variants.map(variant =>
                        spreadCell(variant, processes)
                    ),
                    1
                )
            ])
        )
    ];
}

function spreadCell(
    variant: VariantAcrossProcesses,
    processes: number
): string {
    if (variant.role === 'reference') {
        return '';
    }

    const spread = processes === 1 ? variant.intervals[0] : variant.range;
    return spread == null
        ? '–'
        : `${formatRatio(spread[0])}–${formatRatio(spread[1])}`;
}

/** What a call allocates, median across processes */
function bytesTable({ columns, groups }: Section): string[] {
    const rows = groups.map(group => [
        group.across.name,
        ...cellsIn(
            columns,
            group,
            group.bytes.map((count, i) => {
                if (count == null) {
                    return '–';
                }

                const allocations = group.allocations[i];
                const bytes = formatBytes(count);
                return allocations == null
                    ? bytes
                    : `${bytes} (${trimmed(allocations)})`;
            })
        )
    ]);
    const withAllocations = groups.some(group =>
        group.allocations.some(count => count != null)
    );

    return [
        withAllocations
            ? 'Median bytes allocated per call, and the allocations that ask for them:'
            : 'Median bytes allocated per call:',
        '',
        ...markdown(['Benchmark', ...labels(columns)], rows)
    ];
}

/**
 * The notes on what a ratio leaves out: a variant whose rounds fell into two
 * modes or depended on its position within a process
 */
function notesOf(compared: Compared[]): string[] {
    const notes = compared.flatMap(({ processes }) =>
        processes.flatMap((process, p) =>
            process.variants.flatMap(variant =>
                variantNotes(process, variant, p)
            )
        )
    );

    return notes.length === 0
        ? []
        : ['', 'Notes:', '', ...notes.map(note => `- ${note}`)];
}

function variantNotes(
    group: GroupResult,
    { name, summary, positionEffect }: VariantResult,
    process: number
): string[] {
    const where = `${group.name}, ${name}, process ${process + 1}`;
    const notes: string[] = [];

    if (summary.modes != null) {
        const { fast, slow } = summary.modes;
        notes.push(
            `${where}: its rounds fell into two modes, ${fast.rounds} around ${formatTime(fast.median)} and ${slow.rounds} around ${formatTime(slow.median)}`
        );
    }
    if (positionEffect != null) {
        notes.push(
            `${where}: its rounds at position ${positionEffect.position + 1} took ${formatTime(positionEffect.median)}, and ${formatTime(positionEffect.others)} at the others`
        );
    }

    return notes;
}

/** A Markdown table, with its columns but the first aligned right */
function markdown(header: string[], rows: string[][]): string[] {
    const widths = header.map((cell, i) =>
        Math.max(cell.length, ...rows.map(row => (row[i] ?? '').length))
    );
    const line = (cells: string[]): string =>
        `| ${widths.map((width, i) => (i === 0 ? (cells[i] ?? '').padEnd(width) : (cells[i] ?? '').padStart(width))).join(' | ')} |`;
    const rule = `| ${widths.map((width, i) => (i === 0 ? '-'.repeat(width) : `${'-'.repeat(width - 1)}:`)).join(' | ')} |`;

    return [line(header), rule, ...rows.map(line)];
}

function ratioText(ratio: number | null): string {
    return ratio == null ? '–' : `${formatRatio(ratio)}×`;
}

function median(values: number[]): number {
    const sorted = values.toSorted((a, b) => a - b);
    const middle = sorted.length >> 1;

    return sorted.length % 2 === 1
        ? sorted[middle]
        : (sorted[middle - 1] + sorted[middle]) / 2;
}

/** A count to two decimals, without trailing zeros: 1, 1.5 or 0.25 */
function trimmed(value: number): string {
    return String(Number(value.toFixed(2)));
}

/** A variant's name in the possessive: tafla's, or builders' */
function possessive(name: string): string {
    return name.endsWith('s') ? `${name}'` : `${name}'s`;
}
