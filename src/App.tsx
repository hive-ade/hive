import { useEffect } from "react";
import { useShownViews } from "./pluginViews";
import { AddProjectDialog } from "./shell/AddProjectDialog";
import { AgentMenu } from "./shell/AgentMenu";
import { ArchiveDialog, ArchivesDialog, RestoreArchiveDialog } from "./shell/ArchiveDialogs";
import { CloseAppDialog, confirmClose } from "./shell/CloseAppDialog";
import { OutputDialog } from "./shell/CommandOutput";
import { ConfirmDialog } from "./shell/ConfirmDialog";
import { ConflictsDialog } from "./shell/Conflicts";
import { ConnectionBlock } from "./shell/ConnectionBlock";
import { FileMenu, FileNameDialog } from "./shell/FileMenu";
import { HostSaid } from "./shell/Hosts";
import { LineMenu, LinePopover } from "./shell/LineAuthor";
import { NewPullDialog } from "./shell/NewPullDialog";
import { NewWorktreeDialog } from "./shell/NewWorktreeDialog";
import { NoteDialog } from "./shell/NoteDialog";
import { Palette } from "./shell/Palette";
import { PluginInstallDialog } from "./shell/PluginInstallDialog";
import { PushDialog } from "./shell/PushDialog";
import { ResourcesDialog } from "./shell/ResourcesDialog";
import { RestoreDialog } from "./shell/RestoreDialog";
import { BringBackDialog, DiscardReviewDialog, ReviewWorktreeDialog } from "./shell/ReviewDialogs";
import { RightPanel } from "./shell/RightPanel";
import { RunWorkflowDialog } from "./shell/RunWorkflowDialog";
import { SessionMenu } from "./shell/SessionsView";
import { SettingsDialog } from "./shell/SettingsDialog";
import { Sidebar } from "./shell/Sidebar";
import { SilenceDialog } from "./shell/SilenceDialog";
import { SpaceDialog } from "./shell/SpaceDialog";
import { StatusBar } from "./shell/StatusBar";
import { TerminalArea } from "./shell/TerminalArea";
import { TimelineDialog } from "./shell/TimelineDialog";
import { TitleBar } from "./shell/TitleBar";
import { Toasts } from "./shell/Toasts";
import { TranslocatedDialog } from "./shell/TranslocatedDialog";
import { TurnHistory } from "./shell/TurnHistory";
import { UninstallDialog } from "./shell/UninstallDialog";
import { UpdateWaitingDialog } from "./shell/UpdateSlot";
import { UsageDialog } from "./shell/UsageDialog";
import {
  ProjectMenu,
  RemoveMergedDialog,
  RemoveWorktreeDialog,
  RenameWorktreeDialog,
  WorktreeMenu,
} from "./shell/WorktreeMenu";
import { WorktreePicker } from "./shell/WorktreePicker";
import { installShortcuts } from "./shortcuts";
import { useHive } from "./store";
import { guardClose } from "./window";

export function App() {
  const sidebarShown = useHive((s) => s.sidebarShown);
  const status = useHive((s) => s.connection.status);
  const modal = useHive((s) => s.modal);
  // A question asked from a dialog keeps that dialog open underneath, edits and all.
  const under = useHive((s) => (s.modal === "confirm" ? s.question?.back : s.modal));
  const hasProjects = useHive((s) => Object.keys(s.projects ?? {}).length > 0);
  const focused = useHive((s) => s.focused);
  // Nothing works without the service: the workspace is inert under the block (#29).
  // The title bar stays usable, so the window can still be closed.
  useEffect(installShortcuts, []);
  // The plugin views and status items shown, told to the service (31.2h).
  useShownViews();
  useEffect(() => guardClose(confirmClose), []);
  // The endless animations rest while Hive is not focused (D19.8, src/styles.css).
  useEffect(() => {
    document.documentElement.toggleAttribute("data-focused", focused);
  }, [focused]);
  // The first run on Windows with WSL asks where the service runs before any starts (12.5.4).
  const asking = useHive((s) => s.appMode?.mode === null);
  const blocked = status === "version_mismatch" || status === "disconnected" || asking;
  const inSettings = modal === "settings" && !blocked;
  return (
    <div className="app">
      <TitleBar />
      <div className="workspace">
        <main className="main" inert={blocked}>
          {sidebarShown && <Sidebar />}
          <TerminalArea />
          <RightPanel />
        </main>
        {modal === "add-project" && !blocked && <AddProjectDialog />}
        {modal === "new-worktree" && !blocked && hasProjects && <NewWorktreeDialog />}
        {modal === "worktree-picker" && !blocked && <WorktreePicker />}
        {modal === "remove-worktree" && !blocked && <RemoveWorktreeDialog />}
        {modal === "rename-worktree" && !blocked && <RenameWorktreeDialog />}
        {modal === "note" && !blocked && <NoteDialog />}
        {modal === "turn-history" && !blocked && <TurnHistory />}
        {modal === "restore" && !blocked && <RestoreDialog />}
        {modal === "archive-worktree" && !blocked && <ArchiveDialog />}
        {modal === "archives" && !blocked && <ArchivesDialog />}
        {modal === "restore-archive" && !blocked && <RestoreArchiveDialog />}
        {modal === "usage" && !blocked && <UsageDialog />}
        {modal === "timeline" && !blocked && <TimelineDialog />}
        {modal === "command-output" && !blocked && <OutputDialog />}
        {under === "resources" && !blocked && <ResourcesDialog />}
        {modal === "review-worktree" && !blocked && <ReviewWorktreeDialog />}
        {modal === "bring-back" && !blocked && <BringBackDialog />}
        {modal === "discard-review" && !blocked && <DiscardReviewDialog />}
        {under === "new-space" && !blocked && <SpaceDialog editing={false} />}
        {under === "edit-space" && !blocked && <SpaceDialog editing />}
        {modal === "silence-space" && !blocked && <SilenceDialog />}
        {inSettings && <SettingsDialog />}
        {modal === "remove-merged" && !blocked && <RemoveMergedDialog />}
        {modal === "palette" && !blocked && <Palette />}
        {modal === "themes" && !blocked && <Palette list="themes" />}
        {modal === "agents" && !blocked && <Palette list="agents" />}
        {modal === "file-name" && !blocked && <FileNameDialog />}
        {modal === "confirm" && !blocked && <ConfirmDialog />}
        {modal === "new-pull" && !blocked && <NewPullDialog />}
        {modal === "push" && !blocked && <PushDialog />}
        {modal === "run-workflow" && !blocked && <RunWorkflowDialog />}
        {modal === "conflicts" && !blocked && <ConflictsDialog />}
        {modal === "close-app" && <CloseAppDialog />}
        {modal === "update-app" && <CloseAppDialog updating />}
        {modal === "update-waiting" && <UpdateWaitingDialog />}
        {modal === "translocated" && <TranslocatedDialog />}
        {modal === "uninstall" && <UninstallDialog />}
        {modal === "plugin-install" && !blocked && <PluginInstallDialog />}
        {!blocked && <WorktreeMenu />}
        {!blocked && <ProjectMenu />}
        {!blocked && <AgentMenu />}
        {!blocked && <SessionMenu />}
        {!blocked && <FileMenu />}
        {!blocked && <LineMenu />}
        {!blocked && <LinePopover />}
        <ConnectionBlock />
      </div>
      {/* Settings shows them itself, where their buttons work (36.1). */}
      {!inSettings && <Toasts />}
      <HostSaid />
      <StatusBar />
    </div>
  );
}
