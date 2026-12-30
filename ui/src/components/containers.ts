import { ApiError } from '../api';

/** What became of one of the chosen files. */
export type Opened = { name: string } & ({ state: 'added' | 'skipped' } | { state: 'failed'; error: Error });

/** Refusals that are about the one file; anything else (limit, service, network) meets the next file too. */
const ABOUT_THE_FILE = ['server_dlc_invalid', 'server_dlc_noKey', 'server_links_noneValid'];

const concernsAll = (error: Error) => !(error instanceof ApiError && ABOUT_THE_FILE.some((key) => error.raw.includes(`"${key}"`)));

/** Sends the files one after the other: the service with the keys counts how many are asked for at once. */
export async function openContainers(files: File[], send: (file: File) => Promise<unknown>): Promise<Opened[]> {
  const results: Opened[] = [];
  for (const file of files) {
    const { name } = file;
    if (results.some((r) => r.state === 'failed' && concernsAll(r.error))) {
      results.push({ name, state: 'skipped' });
      continue;
    }
    try {
      await send(file);
      results.push({ name, state: 'added' });
    } catch (e) {
      results.push({ name, state: 'failed', error: e instanceof Error ? e : new Error(String(e)) });
    }
  }
  return results;
}
