import { type RefObject, useEffect, useRef, useState } from 'react';

/** Files dropped on the zone; true while some are held over it. Dragged text still lands in the fields. */
export function useFileDrop(zone: RefObject<HTMLElement | null>, onFiles: (files: File[]) => void) {
  const [over, setOver] = useState(false);
  const dropped = useRef(onFiles);
  dropped.current = onFiles;
  useEffect(() => {
    const listening = new AbortController();
    const { signal } = listening;
    const inside = (target: EventTarget | null) => target instanceof Node && (zone.current?.contains(target) ?? false);
    // On the whole window: next to the zone the browser would leave the page and show the file.
    const hold = (e: DragEvent) => {
      if (!e.dataTransfer?.types.includes('Files')) return;
      e.preventDefault();
      const here = inside(e.target);
      e.dataTransfer.dropEffect = here ? 'copy' : 'none';
      setOver(here);
    };
    const leave = (e: DragEvent) => {
      if (!inside(e.relatedTarget)) setOver(false);
    };
    const drop = (e: DragEvent) => {
      if (!e.dataTransfer?.types.includes('Files')) return;
      e.preventDefault();
      setOver(false);
      const files = [...e.dataTransfer.files];
      if (inside(e.target) && files.length > 0) dropped.current(files);
    };
    window.addEventListener('dragover', hold, { signal });
    window.addEventListener('dragleave', leave, { signal });
    window.addEventListener('drop', drop, { signal });
    return () => listening.abort();
  }, [zone]);
  return over;
}
