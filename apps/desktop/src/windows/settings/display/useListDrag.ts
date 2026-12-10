import { useCallback, useRef, useState, type DragEvent, type KeyboardEvent } from "react";

export interface ListDragRowProps {
  draggable: true;
  onDragStart: (event: DragEvent) => void;
  onDragOver: (event: DragEvent) => void;
  onDrop: (event: DragEvent) => void;
  onDragEnd: () => void;
  onKeyDown: (event: KeyboardEvent) => void;
}

export interface ListDrag {
  /** Index currently being dragged, or `null`. */
  dragIndex: number | null;
  /** Index the dragged row would land on, or `null`. */
  overIndex: number | null;
  /** Spread onto each row; `index` is that row's position. */
  rowProps: (index: number) => ListDragRowProps;
}

/**
 * Drag-and-drop plus keyboard reordering for a vertical list.
 *
 * Keyboard: `Alt`/`Ctrl` + `ArrowUp` / `ArrowDown` moves the focused row, so
 * the same order is reachable without a pointer.
 */
export function useListDrag(
  count: number,
  onMove: (from: number, to: number) => void,
): ListDrag {
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [overIndex, setOverIndex] = useState<number | null>(null);
  const dragRef = useRef<number | null>(null);

  const commit = useCallback(
    (from: number | null, to: number | null) => {
      if (from === null || to === null || from === to) return;
      if (to < 0 || to >= count) return;
      onMove(from, to);
    },
    [count, onMove],
  );

  const rowProps = useCallback(
    (index: number): ListDragRowProps => ({
      draggable: true,
      onDragStart: (event) => {
        dragRef.current = index;
        setDragIndex(index);
        event.dataTransfer.effectAllowed = "move";
        event.dataTransfer.setData("text/plain", String(index));
      },
      onDragOver: (event) => {
        event.preventDefault();
        event.dataTransfer.dropEffect = "move";
        setOverIndex(index);
      },
      onDrop: (event) => {
        event.preventDefault();
        const raw = event.dataTransfer.getData("text/plain");
        const parsed = Number.parseInt(raw, 10);
        const from = dragRef.current ?? (Number.isFinite(parsed) ? parsed : null);
        commit(from, index);
        dragRef.current = null;
        setDragIndex(null);
        setOverIndex(null);
      },
      onDragEnd: () => {
        dragRef.current = null;
        setDragIndex(null);
        setOverIndex(null);
      },
      onKeyDown: (event) => {
        if (!event.altKey && !event.ctrlKey) return;
        if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
        event.preventDefault();
        const to = event.key === "ArrowUp" ? index - 1 : index + 1;
        commit(index, to);
      },
    }),
    [commit],
  );

  return { dragIndex, overIndex, rowProps };
}
