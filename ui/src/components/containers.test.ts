import { describe, expect, it } from 'vitest';
import { ApiError } from '../api';
import { openContainers, retryContainers } from './containers';

const named = (name: string) => new File([name], name);
const files = ['a.dlc', 'b.dlc', 'c.dlc'].map(named);
const refused = (key: string) => new ApiError(400, `\u0002["${key}",{}]\u0003`);

/** Takes every file but `b.dlc`, which is answered with `error`, and writes down what it was sent. */
function server(error: Error) {
  const sent: string[] = [];
  const send = async (file: File) => {
    sent.push(file.name);
    if (file.name === 'b.dlc') throw error;
  };
  return { sent, send };
}

const states = (results: Awaited<ReturnType<typeof openContainers>>) => results.map((r) => `${r.file.name} ${r.state}`);

describe('openContainers', () => {
  it('goes on after a file that is damaged and says which one it was', async () => {
    const error = refused('server_dlc_invalid');
    const { sent, send } = server(error);
    const results = await openContainers(files, send);
    expect(sent).toEqual(['a.dlc', 'b.dlc', 'c.dlc']);
    expect(states(results)).toEqual(['a.dlc added', 'b.dlc failed', 'c.dlc added']);
    expect(results[1]).toMatchObject({ error });
  });

  it.each([refused('server_dlc_limit'), refused('server_dlc_serviceFailed'), new TypeError('network')])(
    'skips the rest when it would fail too: %o',
    async (error) => {
      const { sent, send } = server(error);
      expect(states(await openContainers(files, send))).toEqual(['a.dlc added', 'b.dlc failed', 'c.dlc skipped']);
      expect(sent).toEqual(['a.dlc', 'b.dlc']);
    },
  );

  it('does not send what is no container', async () => {
    const { sent, send } = server(new Error());
    expect(states(await openContainers([named('film.mkv'), named('A.DLC')], send))).toEqual(['film.mkv other', 'A.DLC added']);
    expect(sent).toEqual(['A.DLC']);
  });
});

describe('retryContainers', () => {
  it('sends only what was not added, and keeps the order', async () => {
    const before = await openContainers([named('film.mkv'), ...files], server(refused('server_dlc_limit')).send);
    const { sent, send } = server(refused('server_dlc_noKey'));
    expect(states(await retryContainers(before, send))).toEqual(['film.mkv other', 'a.dlc added', 'b.dlc failed', 'c.dlc added']);
    expect(sent).toEqual(['b.dlc', 'c.dlc']);
  });

  it('leaves a damaged file alone', async () => {
    const before = await openContainers(files, server(refused('server_dlc_invalid')).send);
    const { sent, send } = server(new Error());
    expect(await retryContainers(before, send)).toEqual(before);
    expect(sent).toEqual([]);
  });
});
