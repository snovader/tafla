import { spawnSync, type SpawnSyncReturns } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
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

    const fastest = reportLines(runs, 'fastest').join('\n');
    expect(fastest).toContain('800 ns (0.89×)');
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

it('checks metadata and the recorded groups when reading saved runs', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tafla-report-'));
    const path = join(dir, 'run.json');
    try {
        const first = run(990);
        await writeFile(path, JSON.stringify(first));
        expect(await readRun(path)).toStrictEqual(first);
        const invalid = run(990);
        invalid.groups[0].variants[0].positions.fill(0);
        for (const change of [
            invalid,
            { runtime: null },
            { load: [] },
            { options: {} },
            { groups: [] },
            { schema: 0 }
        ]) {
            await writeFile(path, JSON.stringify(Object.assign(run(990), change)));
            await expect(readRun(path)).rejects.toThrow(/schema/);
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

function launch(out: string, command: string[], build?: string): SpawnSyncReturns<string> {
    return spawnSync(
        process.execPath,
        [join(import.meta.dirname, 'main.ts'), '--processes', '2', '--out', out, '--', ...command],
        { encoding: 'utf8', env: { ...process.env, TAFLA_BUILD: build } }
    );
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
            const script = `#!/usr/bin/env node
const fs = require('node:fs');
const run = ${JSON.stringify(run(990))};
run.build = process.env.TAFLA_BUILD;
fs.writeFileSync(process.argv[3], JSON.stringify(run));
fs.appendFileSync(__filename, '// rebuilt\\n');
`;
            await writeFile(executable, script, { mode: 0o755 });
            const changed = launch(join(dir, 'automatic'), [executable]);
            expect(changed.status).toBe(1);
            expect(changed.stderr).toContain('executable changed');
            expect(changed.stdout).toBe('');

            const explicit = launch(join(dir, 'explicit'), [executable], 'my-build');
            expect(explicit.status).toBe(0);
            expect(explicit.stdout).toContain('Build my-build.');
        } finally {
            await rm(dir, { recursive: true });
        }
    }
);
