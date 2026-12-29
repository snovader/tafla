import { stripTypeScriptTypes } from 'node:module';
import { compile } from '@tafla/gen';

export const TARGETS = ['typescript', 'javascript'] as const;

/** Both runtime entries, as in a vendored copy of tafla. */
export const RUNTIME = new URL('../../core/source/runtime.ts', import.meta.url)
    .href;

/** Load the generated module against this checkout's runtime. */
export async function generated(
    name: string,
    source: string,
    target: (typeof TARGETS)[number]
): Promise<unknown> {
    const [file] = compile(name, source, target, { runtime: RUNTIME });
    const code =
        target === 'typescript'
            ? stripTypeScriptTypes(file.contents)
            : file.contents;
    return import(`data:text/javascript,${encodeURIComponent(code)}`);
}
