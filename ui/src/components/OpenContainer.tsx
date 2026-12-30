import { useMutation } from '@tanstack/react-query';
import { type ReactNode, useRef } from 'react';
import { post } from '../api';
import * as m from '../paraglide/messages';
import { canRetry, type Opened, openContainers, retryContainers } from './containers';
import { useFileDrop } from './file-drop';

/** What the add form sets for every package of the container. */
type Choices = { password: string; start: boolean; proxy: number | undefined };

/** With a file that did not work: what became of each, and the rest once more. */
function Report({ results, onRetry }: { results: Opened[]; onRetry: () => void }) {
  const line = (r: Opened) => {
    const { name } = r.file;
    if (r.state === 'other') return m.collector_dlcOther({ name });
    if (r.state === 'failed') return results.length > 1 ? m.collector_dlcFailed({ name, error: r.error.message }) : r.error.message;
    return r.state === 'added' ? m.collector_dlcAdded({ name }) : m.collector_dlcSkipped({ name });
  };
  return (
    <div className="notice" role="alert">
      {results.map((r, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the order never changes, and two files can have the same name
        <div key={i}>{line(r)}</div>
      ))}
      {results.some(canRetry) && (
        <button type="button" className="btn small dlc-retry" onClick={onRetry}>
          {results.length > 1 ? m.collector_dlcRetryRest() : m.collector_dlcRetry()}
        </button>
      )}
    </div>
  );
}

/** Opens DLC containers, JDownloader's encrypted link lists (`dlc.rs`). */
export function useContainers(choices: Choices, onAdded: () => void) {
  return useMutation({
    mutationFn: (what: { files: File[] } | { before: Opened[] }) => {
      const send = async (file: File) => post('/links/dlc', { container: await file.text(), fileName: file.name, ...choices });
      return 'before' in what ? retryContainers(what.before, send) : openContainers(what.files, send);
    },
    // Otherwise the page stays with its report, and the password for another try.
    onSuccess: (results) => {
      if (results.every((r) => r.state === 'added')) onAdded();
    },
  });
}

type Containers = ReturnType<typeof useContainers>;

/** A field containers can be dropped on. */
export function ContainerDrop({ containers, children }: { containers: Containers; children: ReactNode }) {
  const zone = useRef<HTMLDivElement>(null);
  const over = useFileDrop(zone, (files) => {
    if (!containers.isPending) containers.mutate({ files });
  });
  return (
    <div ref={zone} className="drop-zone">
      {children}
      {over && (
        <div className="drop-hint" aria-hidden="true">
          {m.collector_dlcDrop()}
        </div>
      )}
    </div>
  );
}

export function OpenContainer({ containers }: { containers: Containers }) {
  const picker = useRef<HTMLInputElement>(null);
  const { data, isPending, mutate } = containers;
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
            if (files.length > 0) mutate({ files });
          }}
        />
        <button type="button" className="btn small" aria-describedby="dlc-help" disabled={isPending} onClick={() => picker.current?.click()}>
          {m.collector_dlc()}
        </button>
      </div>
      <span id="dlc-help" className="help">
        {m.collector_dlcHelp()}
      </span>
      {data?.some((r) => r.state !== 'added') && <Report results={data} onRetry={() => mutate({ before: data })} />}
    </div>
  );
}
