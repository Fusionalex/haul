import { useMutation } from '@tanstack/react-query';
import { useRef } from 'react';
import { post } from '../api';
import * as m from '../paraglide/messages';

/** What the add form sets for every package of the container. */
type Choices = { password: string; start: boolean; proxy: number | undefined };

/** Opens DLC containers, JDownloader's encrypted link lists (`dlc.rs`). */
export function OpenContainer({ choices, onAdded }: { choices: Choices; onAdded: () => void }) {
  const picker = useRef<HTMLInputElement>(null);
  const open = useMutation({
    mutationFn: async (files: File[]) => {
      // One after the other: the service with the keys counts how many are asked for at once.
      for (const file of files) await post('/links/dlc', { container: await file.text(), fileName: file.name, ...choices });
    },
    onSuccess: onAdded,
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
      {open.error && (
        <div className="notice" role="alert">
          {open.error.message}
        </div>
      )}
    </div>
  );
}
