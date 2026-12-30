import { ApiError } from '../api';

/** What became of one of the files; `other` is no container by its name and was not sent. */
export type Opened = { file: File } & ({ state: 'added' | 'skipped' | 'other' } | { state: 'failed'; error: Error });

/** Refusals another try does not change. */
const FOR_GOOD = ['server_dlc_invalid', 'server_links_noneValid'];

/** Refusals that are about the one file; anything else (limit, service, network) meets the next file too. */
const ABOUT_THE_FILE = [...FOR_GOOD, 'server_dlc_noKey'];

const isOneOf = (keys: string[], error: Error) => error instanceof ApiError && keys.some((key) => error.raw.includes(`"${key}"`));

/** Whether another try can help: not for what was added, or the package arrives twice. */
export const canRetry = (r: Opened) => r.state === 'skipped' || (r.state === 'failed' && !isOneOf(FOR_GOOD, r.error));

/** Sends the files one after the other: the service with the keys counts how many are asked for at once. */
export async function openContainers(files: File[], send: (file: File) => Promise<unknown>): Promise<Opened[]> {
  const results: Opened[] = [];
  for (const file of files) {
    // Anything can be dropped, a film of many gigabytes too: it is not even read.
    if (!/\.dlc$/i.test(file.name)) {
      results.push({ file, state: 'other' });
      continue;
    }
    if (results.some((r) => r.state === 'failed' && !isOneOf(ABOUT_THE_FILE, r.error))) {
      results.push({ file, state: 'skipped' });
      continue;
    }
    try {
      await send(file);
      results.push({ file, state: 'added' });
    } catch (e) {
      results.push({ file, state: 'failed', error: e instanceof Error ? e : new Error(String(e)) });
    }
  }
  return results;
}

/** Sends what another try can help, and leaves the other results as they are. */
export async function retryContainers(before: Opened[], send: (file: File) => Promise<unknown>): Promise<Opened[]> {
  const again = await openContainers(
    before.filter(canRetry).map((r) => r.file),
    send,
  );
  return before.map((r) => again.find((a) => a.file === r.file) ?? r);
}
