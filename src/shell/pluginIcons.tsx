import {
  ArrowClockwiseIcon,
  BellIcon,
  BugIcon,
  ChartBarIcon,
  CheckIcon,
  CircleIcon,
  ClockIcon,
  CloudIcon,
  CodeIcon,
  CpuIcon,
  CubeIcon,
  DatabaseIcon,
  EyeIcon,
  FileIcon,
  FolderIcon,
  GearIcon,
  GitBranchIcon,
  GlobeIcon,
  HardDrivesIcon,
  HeartIcon,
  InfoIcon,
  LightningIcon,
  ListIcon,
  LockIcon,
  PackageIcon,
  type Icon as PhosphorIcon,
  PlayIcon,
  PulseIcon,
  RocketIcon,
  StackIcon,
  StarIcon,
  StopIcon,
  TagIcon,
  TerminalWindowIcon,
  UserIcon,
  WarningIcon,
  XCircleIcon,
} from "@phosphor-icons/react";
import { ICON } from "./icons";

/**
 * Hive's icons a plugin names (31.2h, `hive::plugins::view::ICONS`, `pluginNames.json`): never an
 * image or SVG of the plugin's own, each a Phosphor icon at the app's size.
 */
export const PLUGIN_ICONS: Record<string, PhosphorIcon> = {
  bell: BellIcon,
  box: PackageIcon,
  branch: GitBranchIcon,
  bug: BugIcon,
  chart: ChartBarIcon,
  check: CheckIcon,
  circle: CircleIcon,
  clock: ClockIcon,
  cloud: CloudIcon,
  code: CodeIcon,
  cpu: CpuIcon,
  cube: CubeIcon,
  database: DatabaseIcon,
  eye: EyeIcon,
  file: FileIcon,
  folder: FolderIcon,
  gear: GearIcon,
  globe: GlobeIcon,
  heart: HeartIcon,
  info: InfoIcon,
  lightning: LightningIcon,
  list: ListIcon,
  lock: LockIcon,
  play: PlayIcon,
  pulse: PulseIcon,
  refresh: ArrowClockwiseIcon,
  rocket: RocketIcon,
  server: HardDrivesIcon,
  stack: StackIcon,
  star: StarIcon,
  stop: StopIcon,
  tag: TagIcon,
  terminal: TerminalWindowIcon,
  user: UserIcon,
  warning: WarningIcon,
  "x-circle": XCircleIcon,
};

/** The icon `name` of Hive's set, hidden from screen readers; nothing for a name it lacks. */
export function PluginIcon({ name }: { name: string | null }) {
  // Its own names only: never `constructor` or `__proto__` of the object.
  const Shape = name && Object.hasOwn(PLUGIN_ICONS, name) ? PLUGIN_ICONS[name] : undefined;
  return Shape ? <Shape {...ICON} /> : null;
}

/** The theme colours a plugin names for a state (31.2h), as CSS: `state.working` → `--state-working`. */
export const stateColor = (state: string | null): string | undefined =>
  state ? `var(--${state.replace(".", "-")})` : undefined;
