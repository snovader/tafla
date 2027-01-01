import { mock } from 'bun:test';
import * as constants from '../source/constants.ts';

// Bun can't preload hypotes/register. Install its native mock before
// importing the tests, which load tafla from source.
await mock.module('../source/constants.ts', () => ({
    ...constants,
    IS_LITTLE_ENDIAN: false
}));

await import('./big-endian.ts');
