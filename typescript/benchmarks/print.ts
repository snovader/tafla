/**
 * The output of the benchmark scripts' own lines, beside benk's tables
 */
import { parseOptions } from '@snovader/benk';

/**
 * Prints a line where benk prints its tables: to stdout, or to stderr when
 * `--json -` writes the results there
 */
export function printer(args: string[]): (line: string) => void {
    const { json } = parseOptions(args);

    return json === '-'
        ? line => console.error(line)
        : line => console.log(line);
}
