import { spawnSync, type SpawnSyncReturns } from 'node:child_process';
import { link, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { rotation } from '@snovader/benk';
import { expect, it } from 'hypotes';
import { readRun, RUN_SCHEMA, type Run } from './runs.ts';
import { reportLines } from './tables.ts';

function run(other: number): Run {
    const orders = rotation(3);
    const rounds = 30;
    const variants = ['base', 'other', 'base A/A'].map((name, i) => ({
        name,
        aa: i === 2,
        repetitions: 100,
        samples: Array.from({ length: rounds }, (_, j) =>
            i === 1 ? (j === 0 ? 800 : other) : 900
        ),
        positions: Array.from({ length: rounds }, (_, j) => orders[j % orders.length].indexOf(i)),
        heapBytes: i === 1 ? other : 0,
        allocations: i === 1 ? 1 : 0
    }));

    return {
        schema: RUN_SCHEMA,
        suite: 'comparison',
        revision: 'abc',
        build: 'release',
        runtime: { name: 'Go', version: '1', platform: 'linux', arch: 'amd64', cpus: 4 },
        options: { rounds, warmupRounds: 1, sampleTime: 1 },
        load: ['start', 'end'],
        groups: [{ name: 'record', variants }]
    };
}

it('reports paired medians and labels their interval when fastest rounds disagree', () => {
    const runs = [run(990)];
    const lines = reportLines(runs).join('\n');
    expect(lines).toContain('990 ns (1.10×)');
    expect(lines).toContain('1.10–1.10');
    expect(lines).toContain('A/A');
    expect(lines).toContain('990 B (1)');
    expect(lines).toContain("Time per call of each variant's median round,");

    const fastest = reportLines(runs, 'fastest').join('\n');
    expect(fastest).toContain('800 ns (0.89×)');
    expect(fastest).toContain("Time per call of each variant's fastest round,");
    expect(fastest).toContain('95% intervals for the median of paired per-round ratios');
});

it('prints both ratios with two processes and aggregates times, ratios and bytes independent of order with three', () => {
    const runs = [run(990), run(1080)];
    expect(reportLines(runs).join('\n')).toContain('1.10×, 1.20×');
    runs.push(run(1170));
    const lines = reportLines(runs);
    expect(lines.join('\n')).toContain('1.10–1.30');
    expect(lines.join('\n')).toContain('(1.20×)');
    expect(reportLines(runs.reverse())).toStrictEqual(lines);
});

it('rejects runs from different builds, runtimes, or timing options', () => {
    const first = run(990);
    for (const change of [
        { revision: 'def' },
        { build: 'debug' },
        { suite: 'strings' },
        { runtime: { ...first.runtime, version: '2' } },
        { options: { ...first.options, sampleTime: 5 } }
    ]) {
        const second = Object.assign(run(990), change);
        expect(() => reportLines([first, second])).toThrow(/Process 2 has different/);
    }
});

it('reads a saved run that it checked', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
    const path = join(dir, 'run.json');
    try {
        const first = run(990);
        await writeFile(path, JSON.stringify(first));
        expect(await readRun(path)).toStrictEqual(first);
    } finally {
        await rm(dir, { recursive: true });
    }
});

/** A change to a saved run, and the reason that its error gives */
const INVALID_RUNS: Array<[reason: string, change: (run: Run) => unknown]> = [
    ['its schema is 0', run => Object.assign(run, { schema: 0 })],
    ["its suite isn't a string", run => Object.assign(run, { suite: 1 })],
    ["its revision isn't a string", run => Object.assign(run, { revision: null })],
    ["its build isn't a string", run => Object.assign(run, { build: undefined })],
    ["its runtime isn't an object", run => Object.assign(run, { runtime: null })],
    ["its runtime.version isn't a string", run => Object.assign(run.runtime, { version: 1 })],
    ["its runtime.cpus isn't a positive integer", run => Object.assign(run.runtime, { cpus: 0 })],
    ["its options.rounds isn't a positive integer", run => Object.assign(run, { options: {} })],
    [
        "its options.warmupRounds isn't an integer of 0 or more",
        run => Object.assign(run.options, { warmupRounds: -1 })
    ],
    [
        "its options.sampleTime isn't a positive number",
        run => Object.assign(run.options, { sampleTime: 0 })
    ],
    [
        "its options.tieringPasses isn't an integer of 0 or more, or missing",
        run => Object.assign(run.options, { tieringPasses: 0.5 })
    ],
    [
        "its options.serverGC isn't a boolean, or missing",
        run => Object.assign(run.options, { serverGC: 1 })
    ],
    ["its load isn't two strings", run => Object.assign(run, { load: [] })],
    ['it has no groups', run => Object.assign(run, { groups: [] })],
    ["its groups[0].name isn't a string", run => Object.assign(run.groups[0], { name: 1 })],
    ['group "record" has no variants', run => Object.assign(run.groups[0], { variants: [] })],
    [
        'group "record" has no A/A copy',
        run => Object.assign(run.groups[0].variants[2], { aa: false })
    ],
    [
        'the samples of variant "other" of group "record" isn\'t an array',
        run => Object.assign(run.groups[0].variants[1], { samples: {} })
    ],
    [
        'the heapBytes of variant "other" of group "record" isn\'t a number or null',
        run => Object.assign(run.groups[0].variants[1], { heapBytes: '990' })
    ],
    [
        'group "record" has 30 rounds, fewer than its options.rounds, 36',
        run => Object.assign(run.options, { rounds: 36 })
    ],
    [
        'group "record" has 2 rounds, fewer than its 3 variants',
        run => {
            run.options.rounds = 2;
            for (const variant of run.groups[0].variants) {
                variant.samples.length = 2;
                variant.positions.length = 2;
            }
        }
    ],
    [
        'variant "other" of group "record" has 29 samples and 30 positions, for the first variant\'s 30 rounds',
        run => run.groups[0].variants[1].samples.pop()
    ],
    [
        'group "record" has 27 rounds, which aren\'t whole rotations of its 6 orders',
        run => {
            run.options.rounds = 27;
            for (const variant of run.groups[0].variants) {
                variant.samples.length = 27;
                variant.positions.length = 27;
            }
        }
    ],
    [
        'variant "base" of group "record" is at position 0 in round 1, where benk\'s rotation() puts it at 2',
        run => run.groups[0].variants[0].positions.fill(0)
    ]
];

it('says why a saved run is not a run of the schema', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
    const path = join(dir, 'run.json');
    try {
        const expectReason = async (reason: string): Promise<void> => {
            await expect(readRun(path)).rejects.toThrow(
                new Error(
                    `Expected ${path} to be a run of a benchmark suite, of schema ${RUN_SCHEMA}, but ${reason}`
                )
            );
        };

        await writeFile(path, '1');
        await expectReason("it isn't an object");
        for (const [reason, change] of INVALID_RUNS) {
            const invalid = run(990);
            change(invalid);
            await writeFile(path, JSON.stringify(invalid));
            await expectReason(reason);
        }
    } finally {
        await rm(dir, { recursive: true });
    }
});

it('shows a variant named A/A alongside the reference copy in every table', () => {
    const first = run(990);
    first.groups[0].variants[1].name = 'A/A';
    const lines = reportLines([first]);

    const headers = lines.filter(line => line.startsWith('| Benchmark'));
    expect(headers).toHaveLength(3);
    expect(headers[0].split('|').map(cell => cell.trim())).toStrictEqual([
        '',
        'Benchmark',
        'base',
        'A/A',
        'A/A (control)',
        ''
    ]);
    for (const header of headers) {
        expect(header.split('|').map(cell => cell.trim())).toEqual(
            expect.arrayContaining(['A/A', 'A/A (control)'])
        );
    }
    const [times, intervals, bytes] = lines.filter(line => line.startsWith('| record'));
    expect(times).toContain('990 ns (1.10×)');
    expect(times).toContain('900 ns (1.00×)');
    expect(intervals).toContain('1.10–1.10');
    expect(intervals).toContain('1.00–1.00');
    expect(bytes).toContain('990 B (1)');
});

it('counts separate run files once each and rejects a repeated file even under another name', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
    try {
        const first = join(dir, 'first.json');
        const second = join(dir, 'second.json');
        const alias = join(dir, 'alias.json');
        await writeFile(first, JSON.stringify(run(990)));
        await writeFile(second, JSON.stringify(run(1080)));
        await link(first, alias);

        const replay = (...paths: string[]): SpawnSyncReturns<string> =>
            spawnSync(process.execPath, [join(import.meta.dirname, 'main.ts'), ...paths], {
                cwd: dir,
                encoding: 'utf8'
            });

        const distinct = replay(first, second);
        expect(distinct.status, distinct.stderr).toBe(0);
        expect(distinct.stdout).toContain('1.10×, 1.20×');

        for (const repeated of [first, './first.json', alias]) {
            const result = replay(first, second, repeated);
            expect(result.status).toBe(1);
            expect(result.stderr).toContain(
                `Same run file supplied twice: ${first} and ${repeated}`
            );
            expect(result.stdout).toBe('');
        }
    } finally {
        await rm(dir, { recursive: true });
    }
});

function launch(
    out: string,
    command: string[],
    { build, cwd }: { build?: string; cwd?: string } = {}
): SpawnSyncReturns<string> {
    const env: NodeJS.ProcessEnv = { ...process.env, TAFLA_BUILD: build };
    delete env.TAFLA_REVISION;

    return spawnSync(
        process.execPath,
        [join(import.meta.dirname, 'main.ts'), '--processes', '2', '--out', out, '--', ...command],
        { cwd, encoding: 'utf8', env }
    );
}

/** A suite that writes a run with the build and revision that it's given, and then runs the code */
async function writeSuite(path: string, code = ''): Promise<void> {
    const script = `#!/usr/bin/env node
const fs = require('node:fs');
const run = ${JSON.stringify(run(990))};
run.build = process.env.TAFLA_BUILD;
run.revision = process.env.TAFLA_REVISION;
fs.writeFileSync(process.argv[3], JSON.stringify(run));
${code}
`;
    await writeFile(path, script, { mode: 0o755 });
}

it('refuses to reuse saved runs, including leftovers from a longer run', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
    try {
        const previous = run(990);
        const path = join(dir, 'process-3.json');
        await writeFile(path, JSON.stringify(previous));

        const result = launch(dir, [process.execPath, '-e', '', '--']);
        expect(result.status).toBe(1);
        expect(result.stderr).toContain('already contains JSON');
        expect(result.stdout).toBe('');
        expect(await readRun(path)).toStrictEqual(previous);
    } finally {
        await rm(dir, { recursive: true });
    }
});

it('stops when a command succeeds without writing its run', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
    try {
        const result = launch(dir, [process.execPath, '-e', '', '--']);
        expect(result.status).toBe(1);
        expect(result.stderr).toContain('process 1 to write');
        expect(result.stdout).toBe('');
    } finally {
        await rm(dir, { recursive: true });
    }
});

// Executable scripts with a shebang need a Unix host.
it.skipIf(process.platform === 'win32')(
    'detects an executable replaced between processes unless the build is explicit',
    async () => {
        const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
        try {
            const executable = join(dir, 'suite.cjs');
            await writeSuite(executable, "fs.appendFileSync(__filename, '// rebuilt\\n');");
            const changed = launch(join(dir, 'automatic'), [executable]);
            expect(changed.status).toBe(1);
            expect(changed.stderr).toContain('executable changed');
            expect(changed.stdout).toBe('');

            const explicit = launch(join(dir, 'explicit'), [executable], { build: 'my-build' });
            expect(explicit.status).toBe(0);
            expect(explicit.stdout).toContain('Build my-build.');
        } finally {
            await rm(dir, { recursive: true });
        }
    }
);

function git(cwd: string, ...args: string[]): string {
    const result = spawnSync(
        'git',
        [
            '-c',
            'user.name=tafla',
            '-c',
            'user.email=tafla@example.com',
            '-c',
            'commit.gpgsign=false',
            '-c',
            'core.hooksPath=/dev/null',
            ...args
        ],
        { cwd, encoding: 'utf8' }
    );
    expect(result.status, result.stderr).toBe(0);
    return result.stdout.trim();
}

it.skipIf(process.platform === 'win32')(
    'records the checkout, marked dirty where tracked files changed',
    async () => {
        const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
        try {
            const executable = join(dir, 'suite.cjs');
            await writeSuite(executable);
            const repository = join(dir, 'repository');
            await mkdir(repository);
            git(repository, 'init', '--quiet');
            await writeFile(join(repository, 'tracked.txt'), 'committed');
            git(repository, 'add', 'tracked.txt');
            git(repository, 'commit', '--quiet', '--no-verify', '--message', 'Commit');
            const head = git(repository, 'rev-parse', 'HEAD');

            await writeFile(join(repository, 'untracked.txt'), 'new');
            const clean = launch(join(dir, 'clean'), [executable], { cwd: repository });
            expect(clean.status, clean.stderr).toBe(0);
            expect(clean.stdout).toContain(`Revision ${head}.`);

            await writeFile(join(repository, 'tracked.txt'), 'changed');
            const dirty = launch(join(dir, 'dirty'), [executable], { cwd: repository });
            expect(dirty.status, dirty.stderr).toBe(0);
            expect(dirty.stdout).toContain(`Revision ${head}-dirty.`);
        } finally {
            await rm(dir, { recursive: true });
        }
    }
);
