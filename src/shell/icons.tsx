import {
  ArrowClockwiseIcon,
  ArrowSquareOutIcon,
  CaretRightIcon,
  FolderPlusIcon,
  FolderSimpleDashedIcon,
  FolderSimpleIcon,
  FoldersIcon,
  GitBranchIcon,
  MagnifyingGlassIcon,
  MinusIcon,
  CheckIcon as PhosphorCheckIcon,
  EyeIcon as PhosphorEyeIcon,
  FileIcon as PhosphorFileIcon,
  type Icon as PhosphorIcon,
  PlusIcon as PhosphorPlusIcon,
  TableIcon as PhosphorTableIcon,
  SquareIcon,
  TerminalWindowIcon,
  XIcon,
} from "@phosphor-icons/react";

// Every icon is Phosphor (7.7): regular weight at 14 px in currentColor, hidden from screen
// readers (the button or row around it carries the name). Exceptions (docs/ui-reference.md):
// chevrons 10 px bold, plus/check beside text 12 px, the dialogs' close cross 15 px bold, window
// buttons light, the empty state's 28 px icon. File tree files and folders use @react-symbols/icons;
// an agent's state is Hive's own drawing, its cell (`StateCell.tsx`, 33.20).

/** Props of a decorative icon at the app's size: `<CopyIcon {...ICON} />`. */
export const ICON = { size: 14, "aria-hidden": true } as const;

const icon = (Shape: PhosphorIcon) => () => <Shape {...ICON} />;

export const MinimizeIcon = () => <MinusIcon size={14} weight="light" aria-hidden="true" />;

export const MaximizeIcon = () => <SquareIcon size={12} weight="light" aria-hidden="true" />;

export const WindowCloseIcon = () => <XIcon size={14} weight="light" aria-hidden="true" />;

export const CloseIcon = () => <XIcon size={14} weight="bold" aria-hidden="true" />;

export const PlusIcon = ({ size = 12 }: { size?: number }) => (
  <PhosphorPlusIcon size={size} aria-hidden="true" />
);

export const CheckIcon = () => <PhosphorCheckIcon size={12} aria-hidden="true" />;

export const ChevronIcon = ({ open }: { open: boolean }) => (
  <CaretRightIcon
    size={10}
    weight="bold"
    aria-hidden="true"
    style={{ transform: open ? "rotate(90deg)" : undefined }}
  />
);

export const FolderIcon = icon(FolderSimpleIcon);

/** A group (14.1): a folder of projects. */
export const GroupIcon = icon(FoldersIcon);
/** A folder project (23.1): a folder in no repository. */
export const PlainFolderIcon = icon(FolderSimpleDashedIcon);

export const FileIcon = icon(PhosphorFileIcon);

/** The empty state's large "add folder" icon. */
/** The folder browser's "New folder" (23.2). */
export const NewFolderIcon = icon(FolderPlusIcon);
export const AddFolderIcon = () => <FolderPlusIcon size={28} weight="light" aria-hidden="true" />;

export const BranchIcon = icon(GitBranchIcon);

// Not in the prototype: the sidebar's "Refresh worktrees" button (worktrees are not watched yet).
export const RefreshIcon = icon(ArrowClockwiseIcon);

export const TerminalIcon = icon(TerminalWindowIcon);

/** A box with an arrow out of it: open elsewhere. */
export const ExternalIcon = icon(ArrowSquareOutIcon);

export const EyeIcon = icon(PhosphorEyeIcon);

/** A Diff row's seen mark (28.20): the eye, filled once the file is seen. */
export const SeenIcon = ({ seen }: { seen: boolean }) => (
  <PhosphorEyeIcon {...ICON} weight={seen ? "fill" : "regular"} />
);

export const TableIcon = icon(PhosphorTableIcon);

export const SearchIcon = icon(MagnifyingGlassIcon);
