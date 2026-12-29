//! Iced TEA `update()` dispatcher delegating domain mutations to `state/update/*` handlers.

mod inspector;
mod nav;
mod project;
mod settings;
mod source;

use iced::Task;

use super::Cockpit;
use super::types::Message;

impl Cockpit {
    pub(super) fn dispatch(&mut self, msg: Message) -> Task<Message> {
        // Keep validation visible during unrelated work, but never carry it to a new form.
        if matches!(
            msg,
            Message::NewSourceIdChanged(_)
                | Message::NewSourceLocationChanged(_)
                | Message::NewSourceGitRefChanged(_)
                | Message::ToggleNewSourceIsGit
                | Message::AddSource
                | Message::DraftFolderInputChanged(_)
                | Message::PickDraftFolderNative
                | Message::AddDraftFolderFromInput
                | Message::RemoveDraftFolder(_)
                | Message::OpenCreateProject
                | Message::OpenSettings(_)
                | Message::ToggleSettings
                | Message::DismissTop
                | Message::CloseOverlay
        ) {
            self.form_feedback = None;
        }
        match msg {
            Message::CycleFocus(_)
            | Message::SaveShortcut
            | Message::ToggleFiles
            | Message::FileFilter(_)
            | Message::OpenWorkspaceFile(_)
            | Message::BrowseFolder(_)
            | Message::QuickAction(_)
            | Message::RenameProject
            | Message::DraftNameChanged(_) => self.handle_workspace(msg),
            Message::RailMenu
            | Message::Noop
            | Message::WindowResized(..)
            | Message::DismissStatus
            | Message::OpenPluginsCatalog
            | Message::OpenPluginsInstalled
            | Message::OpenInstallPreview
            | Message::Install(..)
            | Message::ReviewProjectScope
            | Message::OpenDiffView
            | Message::NavigateBack
            | Message::NavigateForward
            | Message::SelectProject(..)
            | Message::SetActiveProject(..)
            | Message::QuickAddToProject(..)
            | Message::OpenProjectSub(..)
            | Message::ToggleSidebar
            | Message::ToggleSidebarDefault
            | Message::ToggleRightSidebar
            | Message::ToggleRightSidebarExpanded
            | Message::ToggleSidebarFilter
            | Message::SidebarFilterChanged(..)
            | Message::ToggleProjectExpand(..)
            | Message::ToggleProjectShowMore(..)
            | Message::OpenProjectSidebarItem { .. }
            | Message::TogglePinnedSection
            | Message::ToggleProjectsSection
            | Message::ToggleSourcesSection
            | Message::HoverProject(..)
            | Message::OpenProjectContextMenu(..)
            | Message::OpenWorkspaceMenu
            | Message::TogglePinProject(..)
            | Message::CopyProjectName(..)
            | Message::OpenFileManager(..)
            | Message::PromptDeleteProject(..)
            | Message::ConfirmDeleteProject(..)
            | Message::CloseOverlay
            | Message::DismissTop
            | Message::ToggleSettings
            | Message::FocusSearch
            | Message::OpenSettings(..)
            | Message::OpenCreateProject
            | Message::DraftFolderInputChanged(..)
            | Message::PickDraftFolderNative
            | Message::DraftFolderPicked(..)
            | Message::AddDraftFolderFromInput
            | Message::RemoveDraftFolder(..)
            | Message::ConfirmCreateProject => self.handle_nav_msg(msg),

            Message::SearchChanged(..)
            | Message::ToggleCatalogFilter
            | Message::SetKindFilter(..)
            | Message::SetSourceFilter(..)
            | Message::SetCatalogPlatformFilter(..)
            | Message::ToggleExpandPlugin(..)
            | Message::SaveStandaloneSkill { .. }
            | Message::DetachStandaloneSkill { .. }
            | Message::RemoveStandaloneSkill { .. }
            | Message::SourcePathChanged(..)
            | Message::ReloadSource
            | Message::SourcesReloaded { .. }
            | Message::FetchGitSource(..)
            | Message::GitSourceFetched { .. }
            | Message::ToggleSourceEnabled(..)
            | Message::RemoveSource(..)
            | Message::NewSourceIdChanged(..)
            | Message::NewSourceLocationChanged(..)
            | Message::NewSourceGitRefChanged(..)
            | Message::ToggleNewSourceIsGit
            | Message::AddSource => self.handle_source_msg(msg),

            Message::RequestExit
            | Message::InspectComponent(..)
            | Message::InspectInventory { .. }
            | Message::InspectFilePath(..)
            | Message::RightSearchChanged(..)
            | Message::SubmitRightSearch
            | Message::BackToRightHome
            | Message::PickOpenFileNative
            | Message::OpenFilePicked(..)
            | Message::ToggleEditMode
            | Message::EditorAction(..)
            | Message::SaveInspectedFile
            | Message::OverwriteExternalChange
            | Message::ReloadInspectedFileFromDisk
            | Message::RevertInspectedFile
            | Message::ConfirmPendingSaveAndContinue
            | Message::ConfirmPendingDiscardAndContinue
            | Message::CancelPendingNav
            | Message::OpenContainingFolder(..)
            | Message::CloseInspector
            | Message::CopyComponentId(..) => self.handle_inspector_msg(msg),

            Message::RequestToggleComponent(..)
            | Message::RequestStageGroup(..)
            | Message::ConfirmStageGroup(..)
            | Message::StageRecommendedDependencies
            | Message::DismissDependencyRecommendations
            | Message::ToggleNamespaceCollidingSlugs
            | Message::ApproveTier1(..)
            | Message::ApproveTier2(..)
            | Message::ToggleAccordionSkills
            | Message::ToggleAccordionAgents
            | Message::ToggleAccordionMcp
            | Message::ToggleAccordionHooks
            | Message::ToggleExpandCatalog
            | Message::SetInventoryOriginFilter(..)
            | Message::SetInventoryFolderFilter(..)
            | Message::SetInventoryPlatformFilter(..)
            | Message::SetInventoryKindFilter(..)
            | Message::ToggleInventoryConflictsOnly
            | Message::ResetInventoryFilters
            | Message::ProjectNameChanged(..)
            | Message::PickAddMemberFolderNative
            | Message::MemberFolderPicked(..)
            | Message::MemberInputChanged(..)
            | Message::AddMemberFolder
            | Message::RemoveMemberFolder(..)
            | Message::ScopeGlobChanged(..)
            | Message::SelectPlatform(..)
            | Message::SelectMode(..)
            | Message::ToggleBreakdown(..)
            | Message::ComputeDryRun
            | Message::ApplySync => self.handle_project_msg(msg),

            Message::SettingsSearchChanged(..)
            | Message::SetThemeMode(..)
            | Message::SetDefaultMode(..)
            | Message::ToggleTier1Prompt
            | Message::ToggleIncludeTier3
            | Message::ToggleDefaultMcpGateway
            | Message::ToggleProjectMcpGateway(..)
            | Message::SetConflictPolicyAsk(..)
            | Message::BudgetLimitChanged(..)
            | Message::SetDefaultPlatform(..)
            | Message::ToggleRightSidebarDefault
            | Message::ToggleRightSidebarExpandedDefault
            | Message::ToggleValidateSkillOnSave
            | Message::ToggleAllowSidebarFileEdits
            | Message::ProjectBudgetLimitChanged(..)
            | Message::OpenConfigFolder
            | Message::OpenCacheFolder
            | Message::OpenStandaloneSkillsFolder => self.handle_settings_msg(msg),
        }
    }
}
