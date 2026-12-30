import { describe, expect, it } from 'vitest';
import { ApiError } from '../api';
import { openContainers } from './containers';

const files = ['a.dlc', 'b.dlc', 'c.dlc'].map((name) => new File([name], name));
const refused = (key: string) => new ApiError(400, `\u0002["${key}",{}]\u0003`);

/** Opens the three files; the second one is answered with `error`. */
async function open(error: Error) {
  const sent: string[] = [];
  const results = await openContainers(files, async (file) => {
    sent.push(file.name);
    if (file.name === 'b.dlc') throw error;
  });
  return { sent, results };
}

describe('openContainers', () => {
  it('goes on after a file that is damaged and says which one it was', async () => {
    const error = refused('server_dlc_invalid');
    const { sent, results } = await open(error);
    expect(sent).toEqual(['a.dlc', 'b.dlc', 'c.dlc']);
    expect(results).toEqual([
      { name: 'a.dlc', state: 'added' },
      { name: 'b.dlc', state: 'failed', error },
      { name: 'c.dlc', state: 'added' },
    ]);
  });

  it.each([refused('server_dlc_limit'), refused('server_dlc_serviceFailed'), new TypeError('network')])(
    'skips the rest when it would fail too: %o',
    async (error) => {
      const { sent, results } = await open(error);
      expect(sent).toEqual(['a.dlc', 'b.dlc']);
      expect(results).toEqual([
        { name: 'a.dlc', state: 'added' },
        { name: 'b.dlc', state: 'failed', error },
        { name: 'c.dlc', state: 'skipped' },
      ]);
    },
  );
});
