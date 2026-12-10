//! Glassbox permission levels → per-request decisions.

use crate::types::{PermissionLevel, ToolKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Policy {
    Allow,
    Deny,
    Ask,
}

/// What to do with a permission request for `tool` at `level`.
pub(crate) fn decide(level: PermissionLevel, tool: ToolKind) -> Policy {
    use ToolKind::*;
    let read_only = matches!(tool, Read | Search | Think);
    match level {
        PermissionLevel::FullAccess => Policy::Allow,
        PermissionLevel::AutoEdit => match tool {
            Read | Search | Think | Edit | Fetch => Policy::Allow,
            Delete | Move | Execute | Other => Policy::Ask,
        },
        PermissionLevel::Ask => {
            if read_only {
                Policy::Allow
            } else {
                Policy::Ask
            }
        }
        PermissionLevel::Explain => {
            if read_only || tool == Fetch {
                Policy::Allow
            } else {
                Policy::Deny
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explain_is_read_only() {
        assert_eq!(
            decide(PermissionLevel::Explain, ToolKind::Read),
            Policy::Allow
        );
        assert_eq!(
            decide(PermissionLevel::Explain, ToolKind::Edit),
            Policy::Deny
        );
        assert_eq!(
            decide(PermissionLevel::Explain, ToolKind::Execute),
            Policy::Deny
        );
    }

    #[test]
    fn auto_edit_asks_for_commands_only() {
        assert_eq!(
            decide(PermissionLevel::AutoEdit, ToolKind::Edit),
            Policy::Allow
        );
        assert_eq!(
            decide(PermissionLevel::AutoEdit, ToolKind::Execute),
            Policy::Ask
        );
        assert_eq!(decide(PermissionLevel::Ask, ToolKind::Edit), Policy::Ask);
        assert_eq!(
            decide(PermissionLevel::FullAccess, ToolKind::Delete),
            Policy::Allow
        );
    }
}
