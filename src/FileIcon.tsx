import type { DocKind } from "./api";
import { KIND_NAMES } from "./text";

function FileIcon({ kind }: { kind: DocKind }) {
  return (
    <svg className={`file ${kind}`} width="16" height="20" viewBox="0 0 16 20" role="img" aria-label={KIND_NAMES[kind]}>
      <path d="M2.5 0H10l6 6v11.5a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 0 17.5v-15A2.5 2.5 0 0 1 2.5 0Z" />
      <path className="fold" d="M10 0l6 6h-4.5A1.5 1.5 0 0 1 10 4.500Z" />
    </svg>
  );
}

export default FileIcon;
