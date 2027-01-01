/**
 * Reports a benchmark suite of any language as Markdown tables, from its
 * runs' JSON, as the README's Reporting section describes:
 *
 *   yarn bench:report [--lead median|fastest] [--processes n] [--out dir] -- <command> [arguments...]
 *   yarn bench:report <run.json>...
 *
 * The first form runs the command n times, 5 by default, one process after
 * another, each with `--json <path>` added to its arguments, and reports
 * their runs. The command's own output goes to stderr, and the tables to
 * stdout. The second form reports runs that were written before.
 */
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, mkdtemp, readdir, stat, writeFile } from 'node:fs/promises';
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
        lead: { type: 'string', default: 'median' },
        processes: { type: 'string' },
        out: { type: 'string' }
    }
});

const { lead } = values;
if (lead !== 'median' && lead !== 'fastest') {
    throw new Error('Expected --lead median or fastest');
}

const paths =
    separator === -1
        ? positionals
        : await runProcesses(args.slice(separator + 1), values);
if (paths.length === 0) {
    throw new Error(
        'Expected run files to report, or a command to run after --'
    );
}

if (separator === -1 && paths.length > 1) {
    await checkDistinctFiles(paths);
}

const runs: Run[] = [];
for (const path of paths) {
    runs.push(await readRun(path));
}
console.log(reportLines(runs, lead).join('\n'));

/** Each file represents one process, even through relative paths or links. */
async function checkDistinctFiles(paths: string[]): Promise<void> {
    const seen = new Map<string, string>();
    for (const path of paths) {
        const { dev, ino } = await stat(path, { bigint: true });
        const identity = `${dev}:${ino}`;
        const first = seen.get(identity);
        if (first != null) {
            throw new Error(
                `Same run file supplied twice: ${first} and ${path}`
            );
        }
        seen.set(identity, path);
    }
}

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

    const out = await outputDirectory(options.out);
    const env = {
        ...process.env,
        TAFLA_REVISION: process.env.TAFLA_REVISION ?? checkout(),
        TAFLA_BUILD: process.env.TAFLA_BUILD ?? (await fingerprint(executable))
    };
    const paths: string[] = [];
    for (let i = 1; i <= count; i++) {
        if (
            i > 1 &&
            process.env.TAFLA_BUILD == null &&
            (await fingerprint(executable)) !== env.TAFLA_BUILD
        ) {
            throw new Error(
                `The executable changed before process ${i}: ${executable}`
            );
        }

        const path = join(out, `process-${i}.json`);
        // Reserve the name exclusively even if two reporters start together.
        await writeFile(path, '', { flag: 'wx' });
        console.error(`Process ${i} of ${count}, writing ${path}`);

        const { status, error } = spawnSync(
            executable,
            [...commandArgs, '--json', path],
            { env, stdio: ['ignore', process.stderr, process.stderr] }
        );
        if (error != null || status !== 0) {
            throw new Error(
                `Expected process ${i} to succeed, got ${error?.message ?? `exit status ${status}`}`
            );
        }
        if ((await stat(path)).size === 0) {
            throw new Error(
                `Expected process ${i} to write its run to ${path}`
            );
        }
        paths.push(path);
    }

    return paths;
}

/** Keep a later replay of *.json from including runs of an earlier invocation. */
async function outputDirectory(directory?: string): Promise<string> {
    if (directory == null) {
        return mkdtemp(join(tmpdir(), 'tafla-runs-'));
    }

    const out = resolve(directory);
    await mkdir(out, { recursive: true });
    if ((await readdir(out)).some(name => name.endsWith('.json'))) {
        throw new Error(`The output directory ${out} already contains JSON`);
    }
    return out;
}

/**
 * The checkout at launch, with `-dirty` where tracked files have changes
 * that it hasn't committed. A binary built elsewhere can supply its own
 * revision.
 */
function checkout(): string {
    const head = spawnSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' });
    if (head.status !== 0) {
        return '';
    }

    const status = spawnSync(
        'git',
        ['status', '--porcelain', '--untracked-files=no'],
        { encoding: 'utf8' }
    );
    // A checkout whose status git can't give can't be shown to be clean.
    const dirty = status.status !== 0 || status.stdout !== '';
    return `${head.stdout.trim()}${dirty ? '-dirty' : ''}`;
}

/** Identify the executable when given its path. A wrapper can supply TAFLA_BUILD. */
async function fingerprint(executable: string): Promise<string> {
    if (!executable.includes('/') && !executable.includes('\\')) {
        return '';
    }
    const hash = createHash('sha256');
    for await (const chunk of createReadStream(executable)) {
        hash.update(chunk as Uint8Array);
    }
    return hash.digest('hex');
}
