/** Times only reading an existing StringVector, including lists with few payload bytes. */
import { deepStrictEqual } from 'node:assert/strict';
import { bench, type Group } from '@snovader/benk';
import { StringVector, TableBuilder, TableReader } from 'tafla';

function readEach(view: StringVector): string[] {
    const strings = new Array<string>(view.length());
    for (let i = 0; i < strings.length; i++) {
        strings[i] = view.get(i);
    }

    return strings;
}

function group(name: string, strings: string[]): Group {
    const builder = new TableBuilder(1);
    builder.setStringVector(strings);
    const reader = new TableReader(builder.bytes());
    const view = new StringVector(reader, reader.rootOffset(0));

    deepStrictEqual(view.toArray(), strings);
    deepStrictEqual(readEach(view), strings);

    return {
        name: `${name} × ${strings.length}`,
        variants: [
            { name: 'toArray', run: () => view.toArray() },
            { name: 'get', run: () => readEach(view) }
        ]
    };
}

function groups(length: number): Group[] {
    const ascii = Array.from({ length }, (_, i) => String(i).padStart(16, 'x'));

    return [
        group('empty', new Array<string>(length).fill('')),
        group(
            'sparse',
            Array.from({ length }, (_, i) => (i % 512 === 511 ? 'x' : ''))
        ),
        group(
            'pairs',
            ascii.map((s, i) => (i % 4 < 2 ? s : `é${s.slice(1)}`))
        ),
        group('ASCII', ascii),
        group(
            'mixed',
            ascii.map((s, i) => (i % 10 === 9 ? `é${s.slice(1)}` : s))
        ),
        group(
            'non-ASCII',
            ascii.map(s => `東${s.slice(1)}`)
        )
    ];
}

const tail = new Array<string>(1000).fill('a'.repeat(16));
await bench([
    ...[2048, 4096, 8192, 16_384].flatMap(groups),
    group('ASCII tail', ['a', 'b', '東京', 'é', ...tail])
]);
