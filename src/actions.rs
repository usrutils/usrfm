// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Everything that can have a shortcut. The keys are in `keymap.rs`.

use gpui::{Action, actions};

actions!(
    usrfm,
    [
        GoBack,
        GoForward,
        GoUp,
        GoToMyPc,
        EditAddress,
        StartSearch,
        Refresh,
        Open,
        OpenTerminal,
        NewWindow,
        NewTab,
        CloseTab,
        ReopenTab,
        NextTab,
        PreviousTab,
        ShowMenu,
        CopyPath,
        CopyRelativePath,
        ShowProperties,
        SendWormhole,
        ReceiveWormhole,
        CopyFiles,
        CutFiles,
        PasteFiles,
        RenameFile,
        MoveToTrash,
        NewFolder,
        Undo,
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        SelectFirst,
        SelectLast,
        ExtendUp,
        ExtendDown,
        ExtendLeft,
        ExtendRight,
        ExtendFirst,
        ExtendLast,
        SelectAll,
        SelectNone,
        ShowDetails,
        ShowList,
        ShowGrid,
        ShowGallery,
        QuickLook,
        TogglePreviewPane,
        ToggleHidden,
        OpenSettings,
        SaveSettings
    ]
);

pub struct Command {
    /// Name in the settings file.
    pub id: &'static str,
    /// Name in the interface.
    pub name: &'static str,
    pub group: &'static str,
    pub action: fn() -> Box<dyn Action>,
}

macro_rules! commands {
    ($($group:literal { $($action:ident $id:literal $name:literal),+ $(,)? })+) => {
        pub const COMMANDS: &[Command] = &[$($(Command {
            id: $id,
            name: $name,
            group: $group,
            action: || Box::new($action),
        }),+),+];
    };
}

commands! {
    "Go to" {
        GoBack "back" "Back",
        GoForward "forward" "Forward",
        GoUp "up" "Parent folder",
        GoToMyPc "my-pc" "My PC",
        EditAddress "address" "Edit address",
        StartSearch "search" "Search",
        Refresh "refresh" "Refresh",
    }
    "Tabs" {
        NewTab "new-tab" "New tab",
        CloseTab "close-tab" "Close tab",
        ReopenTab "reopen-tab" "Reopen closed tab",
        NextTab "next-tab" "Next tab",
        PreviousTab "previous-tab" "Previous tab",
    }
    "Files" {
        Open "open" "Open",
        OpenTerminal "terminal" "Open in terminal",
        NewWindow "new-window" "New window",
        QuickLook "preview" "Preview",
        ShowMenu "menu" "Open the menu",
        CopyPath "copy-path" "Copy absolute path",
        CopyRelativePath "copy-relative-path" "Copy relative path",
        ShowProperties "properties" "Properties",
        SendWormhole "wormhole-send" "Send with Wormhole",
        ReceiveWormhole "wormhole-receive" "Receive with Wormhole",
        CopyFiles "copy" "Copy",
        CutFiles "cut" "Cut",
        PasteFiles "paste" "Paste",
        RenameFile "rename" "Rename",
        MoveToTrash "trash" "Move to trash",
        NewFolder "new-folder" "New folder",
        Undo "undo" "Undo",
    }
    "Select" {
        SelectUp "select-up" "Select up",
        SelectDown "select-down" "Select down",
        SelectLeft "select-left" "Select left",
        SelectRight "select-right" "Select right",
        SelectFirst "select-first" "Select first",
        SelectLast "select-last" "Select last",
        ExtendUp "extend-up" "Extend selection up",
        ExtendDown "extend-down" "Extend selection down",
        ExtendLeft "extend-left" "Extend selection left",
        ExtendRight "extend-right" "Extend selection right",
        ExtendFirst "extend-first" "Extend selection to first",
        ExtendLast "extend-last" "Extend selection to last",
        SelectAll "select-all" "Select all",
        SelectNone "select-none" "Select nothing",
    }
    "View" {
        ShowDetails "view-details" "Details",
        ShowList "view-list" "List",
        ShowGrid "view-grid" "Grid",
        ShowGallery "view-gallery" "Gallery",
        TogglePreviewPane "preview-pane" "Show preview pane",
        ToggleHidden "hidden" "Show hidden files",
    }
    "Settings" {
        OpenSettings "settings" "Open settings",
        SaveSettings "save-settings" "Save settings",
    }
}
