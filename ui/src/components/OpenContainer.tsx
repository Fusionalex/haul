import { useMutation } from '@tanstack/react-query';
import { useRef } from 'react';
import { post } from '../api';
import * as m from '../paraglide/messages';
import { type Opened, openContainers } from './containers';

/** What the add form sets for every package of the container. */
type Choices = { password: string; start: boolean; proxy: number | undefined };

/** With a file that did not work: what became of each, so that only the rest is chosen again. */
function Report({ results }: { results: Opened[] }) {
  const line = (r: Opened) => {
    if (r.state === 'failed') return results.length > 1 ? m.collector_dlcFailed({ name: r.name, error: r.error.message }) : r.error.message;
    return r.state === 'added' ? m.collector_dlcAdded({ name: r.name }) : m.collector_dlcSkipped({ name: r.name });
  };
  return (
    <div className="notice" role="alert">
      {results.map((r, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the list never changes, and two files can have the same name
        <div key={i}>{line(r)}</div>
      ))}
    </div>
  );
}

/** Opens DLC containers, JDownloader's encrypted link lists (`dlc.rs`). */
export function OpenContainer({ choices, onAdded }: { choices: Choices; onAdded: () => void }) {
  const picker = useRef<HTMLInputElement>(null);
  const open = useMutation({
    mutationFn: (files: File[]) => openContainers(files, async (file) => post('/links/dlc', { container: await file.text(), fileName: file.name, ...choices })),
    // Otherwise the page stays with its report, and the password for another try.
    onSuccess: (results) => {
      if (results.every((r) => r.state === 'added')) onAdded();
    },
  });
  return (
    <div className="field">
      <div className="toolbar">
        <input
          ref={picker}
          type="file"
          accept=".dlc"
          multiple
          hidden
          onChange={(e) => {
            const files = [...(e.target.files ?? [])];
            // The same file can be chosen again after an error.
            e.target.value = '';
            if (files.length > 0) open.mutate(files);
          }}
        />
        <button type="button" className="btn small" aria-describedby="dlc-help" disabled={open.isPending} onClick={() => picker.current?.click()}>
          {m.collector_dlc()}
        </button>
      </div>
      <span id="dlc-help" className="help">
        {m.collector_dlcHelp()}
      </span>
      {open.data?.some((r) => r.state !== 'added') && <Report results={open.data} />}
    </div>
  );
}
