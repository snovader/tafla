/**
 * Reports a benchmark suite of any language as Markdown tables, from its
 * runs' JSON, as the README's Reporting section describes:
 *
 *   yarn bench:report [--processes n] [--out dir] -- <command> [arguments...]
 *   yarn bench:report <run.json>...
 *
 * The first form runs the command n times, 5 by default, one process after
 * another, each with `--json <path>` added to its arguments, and reports
 * their runs. The command's own output goes to stderr, and the tables to
 * stdout. The second form reports runs that were written before.
 */
import { spawnSync } from 'node:child_process';
import { mkdir, mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { readRun, type Run } from './runs.ts';
import { reportLines } from './tables.ts';

const DEFAULT_PROCESSES = 5;

const args = process.argv.slice(2);
const separator = args.indexOf('--');
const { values, positionals } = parseArgs({
    args: separator === -1 ? args : args.slice(0, separator),
    allowPositionals: true,
    options: {
        processes: { type: 'string' },
        out: { type: 'string' }
    }
});

const paths =
    separator === -1
        ? positionals
        : await runProcesses(args.slice(separator + 1), values);
if (paths.length === 0) {
    throw new Error(
        'Expected run files to report, or a command to run after --'
    );
}

const runs: Run[] = [];
for (const path of paths) {
    runs.push(await readRun(path));
}
console.log(reportLines(runs).join('\n'));

/**
 * Runs the command in processes, one after another, and returns the paths of
 * their runs' JSON
 *
 * @throws {Error} If a process fails.
 */
async function runProcesses(
    command: string[],
    options: { processes?: string; out?: string }
): Promise<string[]> {
    const count = Number(options.processes ?? DEFAULT_PROCESSES);
    if (!Number.isInteger(count) || count < 1) {
        throw new RangeError(
            `Expected --processes to be a positive integer, got ${options.processes}`
        );
    }
    const [executable, ...commandArgs] = command;
    if (executable == null) {
        throw new Error('Expected a command after --');
    }

    const out =
        options.out == null
            ? await mkdtemp(join(tmpdir(), 'tafla-runs-'))
            : resolve(options.out);
    await mkdir(out, { recursive: true });

    const paths: string[] = [];
    for (let i = 1; i <= count; i++) {
        const path = join(out, `process-${i}.json`);
        console.error(`Process ${i} of ${count}, writing ${path}`);

        const { status, error } = spawnSync(
            executable,
            [...commandArgs, '--json', path],
            { stdio: ['ignore', process.stderr, process.stderr] }
        );
        if (error != null || status !== 0) {
            throw new Error(
                `Expected process ${i} to succeed, got ${error?.message ?? `exit status ${status}`}`
            );
        }
        paths.push(path);
    }

    return paths;
}
