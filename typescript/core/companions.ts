import type * as portableEncoding from './source/encoding.isomorphic.ts';
import type * as nodeEncoding from './source/encoding.node.ts';
import type * as portableScratch from './source/string-scratch.isomorphic.ts';
import type * as nodeScratch from './source/string-scratch.node.ts';

// Each platform chooses its own numeric limits. All other exports must
// agree, including the arguments and results of the functions.
type Contract<T> = {
    [K in keyof T]: T[K] extends number ? number : T[K];
};

type Pair<Portable extends Contract<Node>, Node extends Contract<Portable>> = [
    Portable,
    Node
];

export type Encoding = Pair<typeof portableEncoding, typeof nodeEncoding>;

export type StringScratch = Pair<typeof portableScratch, typeof nodeScratch>;
