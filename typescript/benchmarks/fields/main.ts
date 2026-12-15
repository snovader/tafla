import { bench } from '@snovader/benk';
import { fieldGroups } from './groups.ts';

await bench(fieldGroups());
