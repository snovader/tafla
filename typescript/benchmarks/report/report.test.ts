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
