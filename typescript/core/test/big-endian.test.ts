import { vi } from 'hypotes';
import * as constants from '../source/constants.ts';

vi.doMock('../source/constants.ts', () => ({
    ...constants,
    IS_LITTLE_ENDIAN: false
}));

await import('./big-endian.ts');
